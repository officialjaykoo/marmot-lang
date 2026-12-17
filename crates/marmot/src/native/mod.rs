//! Native backend: Marmot IR → Cranelift → object file, linked with the runtime (`crates/marmot-rt`).
//!
//! The TS backend is the reference: a native program prints the same text and exits with the
//! same code. What is not covered yet is refused with its location.
//!
//! Values are 64-bit words: `int` and `boolean` as integers, `float` as its bits, everything
//! else as a pointer to a reference-counted heap value (see the runtime). Records are blocks
//! `[rc, tag | n << 8, heap-field mask, shape, fields...]` with fields in code-point order of
//! their names; `shape` hashes the names, so a union value tells its variant. `Option` and
//! `Result` are the unions of records they are in TS.
//!
//! Memory (08 chapter 5): Perceus-style reference counting. Every local owns one reference. A use
//! passes ownership when it is the last mention of the variable in its statement (evaluated
//! last), the variable is dead afterwards and the use is not under `?:`/`&&`/`||`; other uses
//! `dup`. A variable is dropped as soon as it is dead. Field reads, loop elements and lambda
//! parameters borrow. Containers given away for the last time are changed in place when no one
//! else holds them (reuse).

mod borrow;
mod frames;
mod func;
mod live;

use std::collections::{BTreeMap, VecDeque};
use std::rc::Rc;

use cranelift_codegen::ir::condcodes::IntCC;
use cranelift_codegen::ir::types::I64;
use cranelift_codegen::ir::{AbiParam, InstBuilder, Signature};
use cranelift_codegen::settings::{self, Configurable};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use cranelift_module::{default_libcall_names, DataDescription, DataId, FuncId, Linkage, Module as _};
use cranelift_object::{ObjectBuilder, ObjectModule};

use crate::diag::{LineIndex, Span};
use crate::ir::{local_name, Cap, CollKind, Expr, FnDef, Item, Ty};
use crate::program::Program;
use crate::std as stdlib;

/// A value's native type. Type parameters are substituted; recursive aliases stay `Ref`.
#[derive(Clone, Debug, PartialEq)]
pub enum NTy {
    Int,
    Bool,
    Float,
    Str,
    Dec,
    Cap(Cap),
    /// Fields sorted by name.
    Rec(Rc<Vec<(String, NTy)>>),
    /// Variants: records or strings.
    Union(Rc<Vec<NTy>>),
    Arr(Rc<NTy>),
    Map(Rc<NTy>, Rc<NTy>),
    /// A named alias met again inside itself (`Json`), with its type arguments.
    Ref(String, Vec<Ty>),
    /// A function value of this many parameters: a closure block `[#code, captured…]` (a record
    /// whose first field is the address of its trampoline, see `Gen::trampoline`).
    Fn(usize),
    /// A typed array (the runtime's `TaObj`, see `func/arrays.rs`).
    Typed(crate::ir::TaKind),
    /// A bit set (the runtime's `BitObj`: pointer and length where an array keeps them).
    BitSet,
    /// `VecDeque`, `BinaryHeap` or `BTreeMap` (the runtime's `CollObj`); `Never` arguments are `Int`.
    Coll(crate::ir::CollKind, Rc<NTy>, Rc<NTy>),
    /// `T | null` / `Option<T>` of a heap value `T` that is not itself optional, in the nullable
    /// layout: the value itself, or the one immortal `marmot_none_rec` record when missing (no
    /// `{ kind, value }` record per present value). Other optional values stay the union of records.
    Opt(Rc<NTy>),
}

impl NTy {
    pub fn heap(&self) -> bool {
        !matches!(self, NTy::Int | NTy::Bool | NTy::Float | NTy::Cap(_))
    }
}

/// A piece of a `json.decode` description (see `Gen::check_desc`).
pub enum LitDesc {
    Str,
    Lit(String),
    Union(Vec<LitDesc>),
    Desc(String),
}

impl LitDesc {
    fn render(&self) -> String {
        match self {
            LitDesc::Str => "s".into(),
            LitDesc::Lit(x) => format!("l{}:{x}", x.len()),
            LitDesc::Desc(d) => d.clone(),
            // Any string at all makes the literals beside it pointless.
            LitDesc::Union(vs)
                if vs.iter().any(|v| matches!(v, LitDesc::Str))
                    && vs.iter().all(|v| matches!(v, LitDesc::Str | LitDesc::Lit(_))) =>
            {
                "s".into()
            }
            LitDesc::Union(vs) => {
                let mut out = format!("u{}:", vs.len());
                for v in vs {
                    out.push_str(&v.render());
                }
                out
            }
        }
    }
}

fn alias_key(n: &str, args: &[Ty]) -> String {
    format!("{n}<{}>", args.iter().map(|a| a.show()).collect::<Vec<_>>().join(","))
}

/// FNV-1a of the sorted field names joined by NUL; the runtime computes the same.
pub fn shape<S: AsRef<str>>(names: &[S]) -> i64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for (i, n) in names.iter().enumerate() {
        if i > 0 {
            h = h.wrapping_mul(0x100_0000_01b3);
        }
        for b in n.as_ref().bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x100_0000_01b3);
        }
    }
    (h & 0x7fff_ffff_ffff_ffff) as i64
}

fn rec(fields: Vec<(&str, NTy)>) -> NTy {
    let mut fs: Vec<(String, NTy)> = fields.into_iter().map(|(n, t)| (n.to_string(), t)).collect();
    fs.sort_by(|a, b| a.0.cmp(&b.0));
    NTy::Rec(Rc::new(fs))
}

/// Replaces type parameters.
pub fn subst_ty(t: &Ty, s: &BTreeMap<String, Ty>) -> Ty {
    if s.is_empty() {
        return t.clone();
    }
    let f = |x: &Ty| subst_ty(x, s);
    match t {
        Ty::Param(p) => s.get(p).cloned().unwrap_or_else(|| t.clone()),
        Ty::Array(x) => Ty::Array(Box::new(f(x))),
        Ty::Map(k, v) => Ty::Map(Box::new(f(k)), Box::new(f(v))),
        Ty::Record(fs) => Ty::Record(fs.iter().map(|(n, x)| (n.clone(), f(x))).collect()),
        Ty::Union(vs) => Ty::Union(vs.iter().map(f).collect()),
        Ty::App(n, args) => Ty::App(n.clone(), args.iter().map(f).collect()),
        Ty::Option(x) => Ty::Option(Box::new(f(x))),
        Ty::Null(x) => Ty::Null(Box::new(f(x))),
        Ty::Result(a, b) => Ty::Result(Box::new(f(a)), Box::new(f(b))),
        Ty::Fn(ps, r) => Ty::Fn(ps.iter().map(f).collect(), Box::new(f(r))),
        Ty::Table(x) => Ty::Table(Box::new(f(x))),
        Ty::WorkerScope(x) => Ty::WorkerScope(Box::new(f(x))),
        Ty::Worker(a, b) => Ty::Worker(Box::new(f(a)), Box::new(f(b))),
        Ty::Coll(k, a, b) => Ty::Coll(*k, Box::new(f(a)), Box::new(f(b))),
        _ => t.clone(),
    }
}

/// Compiles the program's entry and everything it reaches into an object file whose
/// `marmot_main(argc, argv)` runs the program and returns its exit code.
pub fn build_object(prog: &Program, tests: bool) -> Result<Vec<u8>, String> {
    // The nullable layout of `Option` first; a program that needs the record layout (it reads
    // `.kind` or `.value` of an optional value, or nests optional types) is built again with it.
    match build_object_with(prog, tests, true) {
        // (an error while the layout was refused may come from the refusal itself: build again)
        Err(_) => build_object_with(prog, tests, false),
        r => r,
    }
}

const FALLBACK: &str = "nullable layout not usable";

fn build_object_with(prog: &Program, tests: bool, nullable: bool) -> Result<Vec<u8>, String> {
    let mut lifted = crate::closures::lift(prog);
    let throws = crate::errors::analyze(&lifted);
    crate::errors::normalize(&mut lifted, &throws)
        .map_err(|w| format!("native code generation does not support {w} yet"))?;
    crate::fill::rewrite(&mut lifted);
    let prog = &lifted;
    let mut flags = settings::builder();
    flags.set("opt_level", "speed").map_err(|e| e.to_string())?;
    // Linux and macOS link position-independent executables (PIE): the object must be PIC.
    if !cfg!(windows) {
        flags.set("is_pic", "true").map_err(|e| e.to_string())?;
    }
    let isa = cranelift_native::builder()
        .map_err(|e| format!("native output is not supported on this computer: {e}"))?
        .finish(settings::Flags::new(flags))
        .map_err(|e| e.to_string())?;
    let builder = ObjectBuilder::new(isa, "marmot_program", default_libcall_names()).map_err(|e| e.to_string())?;
    let mut g = Gen::new(prog, ObjectModule::new(builder));
    g.throws = throws;
    g.nullable = nullable;
    let entry_fns: std::collections::BTreeSet<String> = prog.modules[prog.entry]
        .items
        .iter()
        .filter_map(|it| match it {
            Item::Fn(f) if f.exported || f.name == "main" || f.name == "handle" || f.name.starts_with("test") => {
                Some(prog.qualify(prog.entry, &f.name))
            }
            _ => None,
        })
        .collect();
    g.borrowed = borrow::infer(&g.fns, &entry_fns);

    let entry = prog.entry;
    let own: Vec<&FnDef> = prog.modules[entry]
        .items
        .iter()
        .filter_map(|it| match it {
            Item::Fn(f) => Some(f),
            _ => None,
        })
        .collect();
    if tests {
        // `marmot test`: the program runs the test named by its first argument.
        let mut targets = Vec::new();
        for f in own.iter().filter(|f| f.name.starts_with("test")) {
            let id = g.instance(&prog.qualify(entry, &f.name), &[], entry, f.span)?;
            // `db: Db` is the only parameter a test may have (a capability: 0).
            targets.push(Target { name: f.name.clone(), id, args: f.params.iter().map(|_| None).collect(), ret: None });
        }
        g.drain()?;
        g.check_fallback()?;
        return g.finish_dispatch(targets);
    }
    let q = prog.qualify(entry, "main");
    if let Some((_, main)) = g.fns.get(&q).copied() {
        let kind = match (main.params.is_empty(), g.nty(&main.ret)) {
            (true, Some(NTy::Int)) => Entry::Int,
            (true, Some(NTy::Bool)) => Entry::Bool,
            (false, _) if main.params.first().is_some_and(|p| matches!(&p.ty, Ty::Named(n) if n == "Cli")) => {
                Entry::Cli
            }
            _ => return Err(g.err(entry, main.span, "a main of this shape")),
        };
        let main_id = g.instance(&q, &[], entry, main.span)?;
        g.drain()?;
        g.check_fallback()?;
        g.entry_wrapper(main_id, kind, main.params.len())?;
        return g.finish_object();
    }
    // `handle`: an HTTP server that calls it for every request.
    let qh = prog.qualify(entry, "handle");
    if let Some((_, h)) = g.fns.get(&qh).copied().filter(|(_, h)| h.exported) {
        let id = g.instance(&qh, &[], entry, h.span)?;
        g.drain()?;
        g.check_fallback()?;
        g.server_wrapper(id, h.params.len())?;
        return g.finish_object();
    }
    // No `main`: every exported non-generic function is an entry, called by name with its
    // arguments as one JSON object (`marmot run file function '{"name": value}'`).
    let mut targets = Vec::new();
    for f in own.iter().filter(|f| f.exported && f.tparams.is_empty()) {
        let id = g.instance(&prog.qualify(entry, &f.name), &[], entry, f.span)?;
        let mut args = Vec::new();
        for p in &f.params {
            let t = g.nty(&p.ty).ok_or_else(|| g.err(entry, p.span, "this parameter type"))?;
            args.push(match t {
                NTy::Cap(_) => None,
                t => Some((p.name.clone(), g.desc(&t))),
            });
        }
        let rt = g.nty(&f.ret).ok_or_else(|| g.err(entry, f.span, "this return type"))?;
        let is_result = matches!(&f.ret, Ty::Result(..));
        targets.push(Target { name: f.name.clone(), id, args, ret: Some((g.desc(&rt), is_result)) });
    }
    if targets.is_empty() {
        return Err(format!(
            "{}: no entry point: needs `export function main` or an exported function",
            prog.files[entry].id
        ));
    }
    g.drain()?;
    g.check_fallback()?;
    g.finish_dispatch(targets)
}

/// An entry chosen by name at run time: a test (no arguments, `Check[]`) or an exported function
/// (arguments by name and type description, `None` for a capability; result description and
/// whether it is a `Result`).
struct Target {
    name: String,
    id: FuncId,
    args: Vec<Option<(String, String)>>,
    ret: Option<(String, bool)>,
}

#[derive(Clone, Copy, PartialEq)]
enum Entry {
    Int,
    Bool,
    Cli,
}

/// A function instance: a user function with its type arguments, or a const.
struct Instance {
    id: FuncId,
    q: String,
    subst: BTreeMap<String, Ty>,
}

pub struct Gen<'p> {
    prog: &'p Program,
    /// Qualified name → (type parameters, definition).
    aliases: BTreeMap<String, (Vec<String>, Ty)>,
    fns: BTreeMap<String, (usize, &'p FnDef)>,
    consts: BTreeMap<String, (usize, &'p Expr, Span)>,
    module: ObjectModule,
    instances: BTreeMap<String, Instance>,
    queue: VecDeque<String>,
    rt: BTreeMap<&'static str, FuncId>,
    /// String literal → (bytes, slot holding the immortal string once made).
    lits: BTreeMap<String, (DataId, DataId)>,
    /// Type description bytes for `equals`/`json.encode`.
    blobs: BTreeMap<String, DataId>,
    /// Worker entries (`new Worker`): `onmessage` instance → (wrapper, parameter count), and
    /// the wrappers still to define.
    wrappers: BTreeMap<FuncId, FuncId>,
    pending_wrappers: Vec<(FuncId, FuncId, usize)>,
    /// Closure trampolines: (function instance, heap mask of the captured values, parameter
    /// count) → trampoline, and those still to define.
    trampolines: BTreeMap<(FuncId, Vec<bool>, usize), FuncId>,
    pending_trampolines: Vec<(FuncId, FuncId, Vec<bool>, usize)>,
    /// What can throw: calls to these are followed by a check.
    pub throws: crate::errors::Throws,
    /// Use the nullable layout for `Option` of a heap value (see `NTy::Opt`).
    nullable: bool,
    /// The runtime's `marmot_none_rec` (declared on first use).
    none_data: Option<DataId>,
    /// Borrowed parameters per function (`borrow.rs`).
    borrowed: borrow::Table,
    /// Set when the program does something the nullable layout cannot do (reads `.kind` or
    /// `.value` of an optional value, nests optional types): it is built again without it.
    pub fallback: std::cell::Cell<bool>,
    /// What the run-time stack trace needs of each compiled function (`frames.rs`).
    frames: Vec<frames::Frame>,
    frame_table: DataId,
}

impl<'p> Gen<'p> {
    fn new(prog: &'p Program, mut module: ObjectModule) -> Self {
        let frame_table = Self::declare_frame_table(&mut module);
        let mut aliases = BTreeMap::new();
        let mut fns = BTreeMap::new();
        let mut consts = BTreeMap::new();
        for (m, md) in prog.modules.iter().enumerate() {
            for it in &md.items {
                match it {
                    Item::Type(t) => {
                        aliases.insert(prog.qualify(m, &t.name), (t.params.clone(), t.ty.clone()));
                    }
                    Item::Fn(f) => {
                        fns.insert(prog.qualify(m, &f.name), (m, f));
                    }
                    Item::Const(c) => {
                        consts.insert(prog.qualify(m, &c.name), (m, &c.value, c.span));
                    }
                }
            }
        }
        Gen {
            prog,
            aliases,
            fns,
            consts,
            module,
            instances: BTreeMap::new(),
            queue: VecDeque::new(),
            rt: BTreeMap::new(),
            lits: BTreeMap::new(),
            blobs: BTreeMap::new(),
            wrappers: BTreeMap::new(),
            pending_wrappers: Vec::new(),
            trampolines: BTreeMap::new(),
            pending_trampolines: Vec::new(),
            throws: crate::errors::Throws::default(),
            nullable: false,
            none_data: None,
            borrowed: BTreeMap::new(),
            fallback: std::cell::Cell::new(false),
            frames: Vec::new(),
            frame_table,
        }
    }

    fn err(&self, m: usize, span: Span, what: &str) -> String {
        let f = &self.prog.files[m];
        let (line, col) = LineIndex::new(&f.src).pos(span.start);
        format!("{}:{line}:{col}: native output does not handle {what} yet (compiler bug)", f.id)
    }

    // ---------- types ----------

    pub fn nty(&self, t: &Ty) -> Option<NTy> {
        self.nty_in(t, &mut Vec::new())
    }

    fn nty_in(&self, t: &Ty, stack: &mut Vec<String>) -> Option<NTy> {
        Some(match t {
            Ty::Int => NTy::Int,
            Ty::Bool => NTy::Bool,
            Ty::Float => NTy::Float,
            Ty::Str | Ty::StrLit(_) => NTy::Str,
            Ty::Decimal => NTy::Dec,
            Ty::Cap(c) => NTy::Cap(*c),
            // A table is its name; its row type travels with each `db` call.
            Ty::Table(_) => NTy::Str,
            // A worker is its number in the runtime's list; its types travel with each call.
            Ty::Worker(..) | Ty::WorkerScope(_) => NTy::Int,
            // a reader of JSON lines is its number in the runtime's list of readers
            Ty::Coll(CollKind::Lines, ..) => NTy::Int,
            Ty::Coll(k, a, b) => {
                NTy::Coll(*k, Rc::new(self.nty_in(a, stack)?), Rc::new(self.nty_in(b, stack).unwrap_or(NTy::Int)))
            }
            // A write stream is its number in the runtime's list of open writers.
            Ty::Writer => NTy::Int,
            Ty::Array(x) => NTy::Arr(Rc::new(self.nty_in(x, stack)?)),
            Ty::Map(k, v) => {
                let k = self.nty_in(k, stack)?;
                if !matches!(k, NTy::Int | NTy::Str | NTy::Float) {
                    return None;
                }
                NTy::Map(Rc::new(k), Rc::new(self.nty_in(v, stack)?))
            }
            Ty::Record(fs) => {
                let mut out = Vec::with_capacity(fs.len());
                for (n, x) in fs {
                    out.push((n.clone(), self.nty_in(x, stack)?));
                }
                out.sort_by(|a, b| a.0.cmp(&b.0));
                NTy::Rec(Rc::new(out))
            }
            Ty::Union(vs) => {
                let mut out = Vec::new();
                for v in vs {
                    match self.nty_in(v, stack)? {
                        NTy::Opt(_) => {
                            self.fallback.set(true);
                            return None;
                        }
                        NTy::Union(inner) => out.extend(inner.iter().cloned()),
                        x if x.heap() => out.push(x),
                        _ => return None,
                    }
                }
                if out.iter().all(|x| *x == NTy::Str) {
                    NTy::Str
                } else {
                    NTy::Union(Rc::new(out))
                }
            }
            Ty::Option(x) | Ty::Null(x) => {
                let nested = self.ty_optional(x);
                let x = self.nty_in(x, stack)?;
                self.opt_nty(x, nested)
            }
            Ty::Result(a, b) => {
                let a = self.nty_in(a, stack)?;
                let b = self.nty_in(b, stack)?;
                NTy::Union(Rc::new(vec![
                    rec(vec![("kind", NTy::Str), ("value", a)]),
                    rec(vec![("error", b), ("kind", NTy::Str)]),
                ]))
            }
            Ty::Named(n) => self.alias(n, &[], stack)?,
            Ty::App(n, args) => self.alias(n, args, stack)?,
            Ty::Fn(ps, _) => NTy::Fn(ps.len()),
            Ty::Typed(k) => NTy::Typed(*k),
            Ty::BitSet => NTy::BitSet,
            // numbers (no state): the flags of a decoder
            Ty::TextEncoder | Ty::TextDecoder => NTy::Int,
            // the value of a `void` function is `undefined`: an Option that is never present
            Ty::Never => NTy::Int,
            _ => return None,
        })
    }

    /// Whether `t` is itself `T | null` / `Option<T>` (through aliases): optional types nested in
    /// each other cannot share one missing value.
    fn ty_optional(&self, t: &Ty) -> bool {
        let mut cur = t.clone();
        for _ in 0..16 {
            match &cur {
                Ty::Option(_) | Ty::Null(_) => return true,
                Ty::Named(n) => match self.alias_body(n, &[]) {
                    Some(b) => cur = b,
                    None => return false,
                },
                Ty::App(n, args) => match self.alias_body(n, args) {
                    Some(b) => cur = b,
                    None => return false,
                },
                _ => return false,
            }
        }
        false
    }

    /// Whether `t` is an optional value (or its `some` / `none` variants) seen as the record
    /// `{ kind, value }`: reading `.kind` or `.value` of it needs the record layout.
    fn ty_option_view(&self, t: &Ty) -> bool {
        let mut cur = t.clone();
        for _ in 0..16 {
            let is_variant = |t: &Ty| matches!(t, Ty::Record(fs) if fs.iter().any(|(n, x)| n == "kind" && matches!(x, Ty::StrLit(l) if l == "some" || l == "none")));
            match &cur {
                Ty::Option(_) | Ty::Null(_) => return true,
                x if is_variant(x) => return true,
                Ty::Union(vs) => return vs.iter().any(is_variant),
                Ty::Named(n) => match self.alias_body(n, &[]) {
                    Some(b) => cur = b,
                    None => return false,
                },
                Ty::App(n, args) => match self.alias_body(n, args) {
                    Some(b) => cur = b,
                    None => return false,
                },
                _ => return false,
            }
        }
        false
    }

    /// The native type of an optional value of type `x`: nullable layout for a heap value that is
    /// not optional itself, else the union of the `some` and `none` records.
    fn opt_nty(&self, x: NTy, nested: bool) -> NTy {
        if self.nullable {
            if nested {
                self.fallback.set(true);
            } else if x.heap() {
                return NTy::Opt(Rc::new(x));
            }
        }
        NTy::Union(Rc::new(vec![rec(vec![("kind", NTy::Str), ("value", x)]), rec(vec![("kind", NTy::Str)])]))
    }

    fn alias(&self, n: &str, args: &[Ty], stack: &mut Vec<String>) -> Option<NTy> {
        let key = format!("{n}<{}>", args.iter().map(|a| a.show()).collect::<Vec<_>>().join(","));
        if stack.contains(&key) {
            return Some(NTy::Ref(n.to_string(), args.to_vec()));
        }
        let body = match self.aliases.get(n) {
            Some((params, body)) => {
                let s: BTreeMap<String, Ty> = params.iter().cloned().zip(args.iter().cloned()).collect();
                subst_ty(body, &s)
            }
            None => stdlib::std_type(n)?,
        };
        stack.push(key);
        let r = self.nty_in(&body, stack);
        stack.pop();
        r
    }

    /// One level of a `Ref`.
    pub fn resolve(&self, t: &NTy) -> NTy {
        match t {
            NTy::Ref(n, args) => {
                let ty = if args.is_empty() { Ty::Named(n.clone()) } else { Ty::App(n.clone(), args.clone()) };
                self.nty(&ty).unwrap_or(NTy::Int)
            }
            _ => t.clone(),
        }
    }

    /// The description `equals` and `json.encode` read (format in the runtime).
    fn desc(&self, t: &NTy) -> String {
        let mut refs: Vec<NTy> = Vec::new();
        let mut out = String::new();
        self.desc_in(t, &mut out, &mut refs);
        let mut i = 0;
        while i < refs.len() {
            let mut d = String::new();
            let body = self.resolve(&refs[i]);
            self.desc_in(&body, &mut d, &mut refs);
            out.push('|');
            out.push_str(&d);
            i += 1;
        }
        out
    }

    /// The description `json.decode` reads: as [`Self::desc`], but made from the checked type
    /// so that a string literal type keeps its text (`l<len>:<text>`) and is checked.
    pub fn check_desc(&self, t: &Ty) -> Option<String> {
        let mut refs: Vec<(String, Vec<Ty>)> = Vec::new();
        let mut out = String::new();
        out.push_str(&self.lit_desc(t, &mut refs, &mut Vec::new())?.render());
        let mut i = 0;
        while i < refs.len() {
            let (n, args) = refs[i].clone();
            let mut stack = vec![alias_key(&n, &args)];
            let body = self.lit_desc(&self.alias_body(&n, &args)?, &mut refs, &mut stack)?;
            out.push('|');
            out.push_str(&body.render());
            i += 1;
        }
        Some(out)
    }

    fn alias_body(&self, n: &str, args: &[Ty]) -> Option<Ty> {
        match self.aliases.get(n) {
            Some((params, body)) => {
                let s: BTreeMap<String, Ty> = params.iter().cloned().zip(args.iter().cloned()).collect();
                Some(subst_ty(body, &s))
            }
            None => stdlib::std_type(n),
        }
    }

    fn lit_desc(&self, t: &Ty, refs: &mut Vec<(String, Vec<Ty>)>, stack: &mut Vec<String>) -> Option<LitDesc> {
        let tagged = |fs: Vec<(&str, String)>| {
            let mut out = format!("r{}:", fs.len());
            for (n, d) in fs {
                out.push_str(&format!("{}:{n}{d}", n.len()));
            }
            LitDesc::Desc(out)
        };
        let lit = |x: &str| format!("l{}:{x}", x.len());
        Some(match t {
            Ty::Int | Ty::Cap(_) => LitDesc::Desc("i".into()),
            Ty::Bool => LitDesc::Desc("b".into()),
            Ty::Float => LitDesc::Desc("f".into()),
            Ty::Str | Ty::Table(_) => LitDesc::Str,
            Ty::StrLit(x) => LitDesc::Lit(x.clone()),
            Ty::Decimal => LitDesc::Desc("d".into()),
            Ty::Array(x) => LitDesc::Desc(format!("a{}", self.lit_desc(x, refs, stack)?.render())),
            Ty::Map(k, v) => {
                let k = self.lit_desc(k, refs, stack)?.render();
                LitDesc::Desc(format!("m{k}{}", self.lit_desc(v, refs, stack)?.render()))
            }
            Ty::Record(fs) => {
                let mut out = Vec::with_capacity(fs.len());
                for (n, x) in fs {
                    out.push((n.as_str(), self.lit_desc(x, refs, stack)?.render()));
                }
                out.sort_by(|a, b| a.0.cmp(b.0));
                tagged(out)
            }
            Ty::Union(vs) => {
                let mut out = Vec::new();
                for v in vs {
                    match self.lit_desc(v, refs, stack)? {
                        LitDesc::Union(inner) => out.extend(inner),
                        x => out.push(x),
                    }
                }
                LitDesc::Union(out)
            }
            Ty::Option(x) | Ty::Null(x) => {
                let nested = self.ty_optional(x);
                let heap = self.nty(x).is_some_and(|n| n.heap());
                let x = self.lit_desc(x, refs, stack)?.render();
                if self.nullable && heap && !nested {
                    return Some(LitDesc::Desc(format!("n{x}")));
                }
                LitDesc::Union(vec![
                    tagged(vec![("kind", lit("some")), ("value", x)]),
                    tagged(vec![("kind", lit("none"))]),
                ])
            }
            Ty::Result(a, b) => {
                let a = self.lit_desc(a, refs, stack)?.render();
                let b = self.lit_desc(b, refs, stack)?.render();
                LitDesc::Union(vec![
                    tagged(vec![("kind", lit("ok")), ("value", a)]),
                    tagged(vec![("error", b), ("kind", lit("err"))]),
                ])
            }
            Ty::Named(n) if n == "Json" && !self.aliases.contains_key("Json") => LitDesc::Desc("J".into()),
            Ty::Named(n) => self.lit_alias(n, &[], refs, stack)?,
            Ty::App(n, args) => self.lit_alias(n, args, refs, stack)?,
            _ => return None,
        })
    }

    fn lit_alias(
        &self,
        n: &str,
        args: &[Ty],
        refs: &mut Vec<(String, Vec<Ty>)>,
        stack: &mut Vec<String>,
    ) -> Option<LitDesc> {
        let key = alias_key(n, args);
        if stack.contains(&key) {
            let k = match refs.iter().position(|(rn, ra)| rn == n && ra == args) {
                Some(k) => k,
                None => {
                    refs.push((n.to_string(), args.to_vec()));
                    refs.len() - 1
                }
            };
            return Some(LitDesc::Desc(format!("R{k}:")));
        }
        let body = self.alias_body(n, args)?;
        stack.push(key);
        let r = self.lit_desc(&body, refs, stack);
        stack.pop();
        r
    }

    /// Whether `t` is the `Json` type: a `Json` value is already JSON, so `json.encode` and
    /// `json.toString` write it as it is and do not treat it as a plain record.
    fn is_json(&self, t: &NTy) -> bool {
        match t {
            NTy::Ref(n, a) => n == "Json" && a.is_empty(),
            NTy::Union(vs) if vs.len() == 6 => self.nty(&Ty::Named("Json".into())).is_some_and(|j| &j == t),
            _ => false,
        }
    }

    fn desc_in(&self, t: &NTy, out: &mut String, refs: &mut Vec<NTy>) {
        if self.is_json(t) {
            out.push('J');
            return;
        }
        match t {
            NTy::Int => out.push('i'),
            NTy::Bool => out.push('b'),
            NTy::Float => out.push('f'),
            NTy::Str => out.push('s'),
            NTy::Dec => out.push('d'),
            // (function values are never compared, encoded or copied: the checker refuses it)
            // (nor are typed arrays: the checker refuses them as data)
            NTy::Cap(_) | NTy::Fn(_) | NTy::Typed(_) | NTy::BitSet | NTy::Coll(..) => out.push('i'),
            NTy::Arr(e) => {
                out.push('a');
                self.desc_in(e, out, refs);
            }
            NTy::Map(k, v) => {
                out.push('m');
                self.desc_in(k, out, refs);
                self.desc_in(v, out, refs);
            }
            NTy::Rec(fs) => {
                out.push_str(&format!("r{}:", fs.len()));
                for (n, x) in fs.iter() {
                    out.push_str(&format!("{}:{n}", n.len()));
                    self.desc_in(x, out, refs);
                }
            }
            NTy::Opt(x) => {
                out.push('n');
                self.desc_in(x, out, refs);
            }
            NTy::Union(vs) => {
                out.push_str(&format!("u{}:", vs.len()));
                for v in vs.iter() {
                    self.desc_in(v, out, refs);
                }
            }
            NTy::Ref(..) => {
                let k = match refs.iter().position(|r| r == t) {
                    Some(k) => k,
                    None => {
                        refs.push(t.clone());
                        refs.len() - 1
                    }
                };
                out.push_str(&format!("R{k}:"));
            }
        }
    }

    // ---------- functions ----------

    fn signature(&self, params: usize) -> Signature {
        let mut sig = self.module.make_signature();
        sig.params.extend((0..params).map(|_| AbiParam::new(I64)));
        sig.returns.push(AbiParam::new(I64));
        sig
    }

    /// Declares (on first use) the instance of user function or const `q` for `targs`.
    fn instance(&mut self, q: &str, targs: &[Ty], m: usize, span: Span) -> Result<FuncId, String> {
        let key = if targs.is_empty() {
            q.to_string()
        } else {
            format!("{q}<{}>", targs.iter().map(|t| t.show()).collect::<Vec<_>>().join(", "))
        };
        if let Some(i) = self.instances.get(&key) {
            return Ok(i.id);
        }
        let (params, subst) = if let Some((fm, f)) = self.fns.get(q).copied() {
            if f.tparams.len() != targs.len() {
                return Err(self.err(fm, f.span, "a generic call with unknown type arguments"));
            }
            let subst: BTreeMap<String, Ty> = f.tparams.iter().cloned().zip(targs.iter().cloned()).collect();
            for p in &f.params {
                if self.nty(&subst_ty(&p.ty, &subst)).is_none() {
                    return Err(self.err(fm, p.span, &format!("the parameter type `{}`", p.ty.show())));
                }
            }
            if self.nty(&subst_ty(&f.ret, &subst)).is_none() {
                return Err(self.err(fm, f.span, &format!("the return type `{}`", f.ret.show())));
            }
            (f.params.len(), subst)
        } else if self.consts.contains_key(q) {
            (0, BTreeMap::new())
        } else {
            return Err(self.err(m, span, &format!("the standard function `{}`", local_name(q))));
        };
        let sig = self.signature(params);
        let name = format!("marmot_f{}", self.instances.len());
        let id = self.module.declare_function(&name, Linkage::Local, &sig).map_err(|e| e.to_string())?;
        self.instances.insert(key.clone(), Instance { id, q: q.to_string(), subst });
        self.queue.push_back(key);
        Ok(id)
    }

    /// A runtime function (all arguments and results are 64-bit words).
    /// The runtime's one missing value of the nullable `Option` layout (`marmot_none_rec`).
    fn none_data(&mut self) -> DataId {
        if let Some(id) = self.none_data {
            return id;
        }
        let id = self.module.declare_data("marmot_none_rec", Linkage::Import, false, false).expect("runtime data");
        self.none_data = Some(id);
        id
    }

    fn check_fallback(&self) -> Result<(), String> {
        if self.fallback.get() {
            Err(FALLBACK.to_string())
        } else {
            Ok(())
        }
    }

    /// First thing a program's `marmot_main` does.
    fn prologue(&mut self, b: &mut FunctionBuilder) {
        let set = self.rt_fn("marmot_set_frames", 1, false);
        let set = self.module.declare_func_in_func(set, b.func);
        let gv = self.module.declare_data_in_func(self.frame_table, b.func);
        let table = b.ins().symbol_value(I64, gv);
        b.ins().call(set, &[table]);
        if self.nullable {
            let id = self.rt_fn("marmot_set_nullable_opt", 0, false);
            let r = self.module.declare_func_in_func(id, b.func);
            b.ins().call(r, &[]);
        }
    }

    fn rt_fn(&mut self, name: &'static str, params: usize, ret: bool) -> FuncId {
        if let Some(id) = self.rt.get(name) {
            return *id;
        }
        let mut sig = self.module.make_signature();
        sig.params.extend((0..params).map(|_| AbiParam::new(I64)));
        if ret {
            sig.returns.push(AbiParam::new(I64));
        }
        let id = self.module.declare_function(name, Linkage::Import, &sig).expect("runtime declaration");
        self.rt.insert(name, id);
        id
    }

    /// Read-only bytes in the object.
    fn blob(&mut self, bytes: &str) -> DataId {
        if let Some(id) = self.blobs.get(bytes) {
            return *id;
        }
        let name = format!("marmot_b{}", self.blobs.len());
        let id = self.module.declare_data(&name, Linkage::Local, false, false).expect("data declaration");
        let mut d = DataDescription::new();
        let mut v = bytes.as_bytes().to_vec();
        if v.is_empty() {
            v.push(0);
        }
        d.define(v.into_boxed_slice());
        self.module.define_data(id, &d).expect("data definition");
        self.blobs.insert(bytes.to_string(), id);
        id
    }

    /// A string literal: its bytes and the slot that caches its immortal string.
    fn lit(&mut self, s: &str) -> (DataId, DataId) {
        if let Some(x) = self.lits.get(s) {
            return *x;
        }
        let bytes = self.blob(s);
        let name = format!("marmot_s{}", self.lits.len());
        let slot = self.module.declare_data(&name, Linkage::Local, true, false).expect("data declaration");
        let mut d = DataDescription::new();
        d.define_zeroinit(8);
        d.set_align(8);
        self.module.define_data(slot, &d).expect("data definition");
        self.lits.insert(s.to_string(), (bytes, slot));
        (bytes, slot)
    }

    fn compile(&mut self, key: &str) -> Result<(), String> {
        func::compile(self, key)
    }

    fn drain(&mut self) -> Result<(), String> {
        while let Some(key) = self.queue.pop_front() {
            self.compile(&key)?;
        }
        for (wid, handler, nparams) in std::mem::take(&mut self.pending_wrappers) {
            self.define_worker_wrapper(wid, handler, nparams)?;
        }
        for (tid, target, heap, nparams) in std::mem::take(&mut self.pending_trampolines) {
            self.define_trampoline(tid, target, &heap, nparams)?;
        }
        Ok(())
    }

    /// The code a closure points to: `fn(closure, args…)` calling `target(captured…, args…)`;
    /// the captured values are read from the closure (the caller keeps it) and duplicated,
    /// since a callee owns its parameters.
    fn trampoline(&mut self, target: FuncId, heap: &[bool], nparams: usize) -> Result<FuncId, String> {
        let key = (target, heap.to_vec(), nparams);
        if let Some(t) = self.trampolines.get(&key) {
            return Ok(*t);
        }
        let sig = self.signature(1 + nparams);
        let name = format!("marmot_t{}", self.trampolines.len());
        let id = self.module.declare_function(&name, Linkage::Local, &sig).map_err(|e| e.to_string())?;
        self.trampolines.insert(key, id);
        self.pending_trampolines.push((id, target, heap.to_vec(), nparams));
        Ok(id)
    }

    fn define_trampoline(&mut self, id: FuncId, target: FuncId, heap: &[bool], nparams: usize) -> Result<(), String> {
        let frontend = self.module.isa().frontend_config();
        let dup = self.rt_fn("marmot_dup", 1, false);
        let mut ctx = self.module.make_context();
        ctx.func.signature = self.signature(1 + nparams);
        let mut fctx = FunctionBuilderContext::new();
        {
            let mut b = FunctionBuilder::new(&mut ctx.func, &mut fctx);
            let blk = b.create_block();
            b.append_block_params_for_function_params(blk);
            b.switch_to_block(blk);
            b.seal_block(blk);
            let params = b.block_params(blk).to_vec();
            let env = params[0];
            let dup_ref = self.module.declare_func_in_func(dup, b.func);
            let mut args = Vec::new();
            for (i, h) in heap.iter().enumerate() {
                // fields after the header words and `#code`
                let v = b.ins().load(I64, cranelift_codegen::ir::MemFlagsData::trusted(), env, (4 + i as i32) * 8);
                if *h {
                    b.ins().call(dup_ref, &[v]);
                }
                args.push(v);
            }
            args.extend_from_slice(&params[1..]);
            let f = self.module.declare_func_in_func(target, b.func);
            let c = b.ins().call(f, &args);
            let res = b.inst_results(c)[0];
            b.ins().return_(&[res]);
            b.finalize(frontend);
        }
        self.module
            .define_function(id, &mut ctx)
            .map_err(|e| format!("native code generation failed (compiler bug): {e:?}"))?;
        self.module.clear_context(&mut ctx);
        Ok(())
    }

    /// The entry of a worker thread for `handler` (an instance with `nparams` parameters):
    /// `fn(event) -> void`, calling `onmessage(event, 0, …)` (`self` and capabilities are 0 at
    /// run time).
    fn worker_wrapper(&mut self, handler: FuncId, nparams: usize) -> Result<FuncId, String> {
        if let Some(w) = self.wrappers.get(&handler) {
            return Ok(*w);
        }
        let sig = self.signature(1);
        let name = format!("marmot_wk{}", self.wrappers.len());
        let id = self.module.declare_function(&name, Linkage::Local, &sig).map_err(|e| e.to_string())?;
        self.wrappers.insert(handler, id);
        self.pending_wrappers.push((id, handler, nparams));
        Ok(id)
    }

    fn define_worker_wrapper(&mut self, id: FuncId, handler: FuncId, nparams: usize) -> Result<(), String> {
        let frontend = self.module.isa().frontend_config();
        let mut ctx = self.module.make_context();
        ctx.func.signature = self.signature(1);
        let mut fctx = FunctionBuilderContext::new();
        {
            let mut b = FunctionBuilder::new(&mut ctx.func, &mut fctx);
            let blk = b.create_block();
            b.append_block_params_for_function_params(blk);
            b.switch_to_block(blk);
            b.seal_block(blk);
            let msg = b.block_params(blk)[0];
            let zero = b.ins().iconst(I64, 0);
            let mut args = vec![msg];
            args.extend((1..nparams).map(|_| zero));
            let f = self.module.declare_func_in_func(handler, b.func);
            let c = b.ins().call(f, &args);
            let res = b.inst_results(c)[0];
            b.ins().return_(&[res]);
            b.finalize(frontend);
        }
        self.module
            .define_function(id, &mut ctx)
            .map_err(|e| format!("native code generation failed (compiler bug): {e:?}"))?;
        self.module.clear_context(&mut ctx);
        Ok(())
    }

    /// `marmot_main` for entries chosen by the first command-line argument, then the object file.
    fn finish_dispatch(mut self, targets: Vec<Target>) -> Result<Vec<u8>, String> {
        let mut sig = self.module.make_signature();
        sig.params.extend([AbiParam::new(I64), AbiParam::new(I64)]);
        sig.returns.push(AbiParam::new(I64));
        let id = self.module.declare_function("marmot_main", Linkage::Export, &sig).map_err(|e| e.to_string())?;
        let names = targets.iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join("\n");
        let index = self.rt_fn("marmot_entry_index", 2, true);
        let arg = self.rt_fn("marmot_entry_arg", 4, true);
        let result = self.rt_fn("marmot_entry_result", 4, true);
        let report = self.rt_fn("marmot_test_report", 1, true);
        let mut ctx = self.module.make_context();
        ctx.func.signature = sig;
        let mut fctx = FunctionBuilderContext::new();
        let frontend = self.module.isa().frontend_config();
        {
            let mut b = FunctionBuilder::new(&mut ctx.func, &mut fctx);
            let blk = b.create_block();
            b.append_block_params_for_function_params(blk);
            b.switch_to_block(blk);
            b.seal_block(blk);
            self.prologue(&mut b);
            let bytes = |g: &mut Self, b: &mut FunctionBuilder, text: &str| {
                let data = g.blob(text);
                let gv = g.module.declare_data_in_func(data, b.func);
                let addr = b.ins().symbol_value(I64, gv);
                let len = b.ins().iconst(I64, text.len() as i64);
                (addr, len)
            };
            let (na, nl) = bytes(&mut self, &mut b, &names);
            let index_ref = self.module.declare_func_in_func(index, b.func);
            let c = b.ins().call(index_ref, &[na, nl]);
            let k = b.inst_results(c)[0];
            for (i, t) in targets.iter().enumerate() {
                let (this, next) = (b.create_block(), b.create_block());
                let hit = b.ins().icmp_imm_s(IntCC::Equal, k, i as i64);
                b.ins().brif(hit, this, &[], next, &[]);
                b.switch_to_block(this);
                b.seal_block(this);
                let mut vals = Vec::new();
                for a in &t.args {
                    match a {
                        // a capability: 0, or for a test (no result to print) the fake 1 (a fixed
                        // clock and seeded randomness; `marmot-rt` `FAKE`)
                        None => vals.push(b.ins().iconst(I64, i64::from(t.ret.is_none()))),
                        Some((name, desc)) => {
                            let (pa, pl) = bytes(&mut self, &mut b, name);
                            let (da, dl) = bytes(&mut self, &mut b, desc);
                            let r = self.module.declare_func_in_func(arg, b.func);
                            let c = b.ins().call(r, &[pa, pl, da, dl]);
                            vals.push(b.inst_results(c)[0]);
                        }
                    }
                }
                let f = self.module.declare_func_in_func(t.id, b.func);
                let c = b.ins().call(f, &vals);
                let v = b.inst_results(c)[0];
                let code = match &t.ret {
                    None => {
                        let r = self.module.declare_func_in_func(report, b.func);
                        let c = b.ins().call(r, &[v]);
                        b.inst_results(c)[0]
                    }
                    Some((desc, is_result)) => {
                        let (da, dl) = bytes(&mut self, &mut b, desc);
                        let flag = b.ins().iconst(I64, i64::from(*is_result));
                        let r = self.module.declare_func_in_func(result, b.func);
                        let c = b.ins().call(r, &[v, da, dl, flag]);
                        b.inst_results(c)[0]
                    }
                };
                b.ins().return_(&[code]);
                b.switch_to_block(next);
                b.seal_block(next);
            }
            let two = b.ins().iconst(I64, 2);
            b.ins().return_(&[two]);
            b.finalize(frontend);
        }
        self.module
            .define_function(id, &mut ctx)
            .map_err(|e| format!("native code generation failed (compiler bug): {e:?}"))?;
        self.finish_object()
    }

    /// `marmot_handler(req) -> res` calls `handle(req, capabilities...)`; `marmot_main` runs the
    /// runtime's HTTP server (`marmot_serve`) with it.
    fn server_wrapper(&mut self, handle: FuncId, nparams: usize) -> Result<(), String> {
        let gen_err = |e| format!("native code generation failed (compiler bug): {e:?}");
        let mut hsig = self.module.make_signature();
        hsig.params.push(AbiParam::new(I64));
        hsig.returns.push(AbiParam::new(I64));
        let hid = self.module.declare_function("marmot_handler", Linkage::Local, &hsig).map_err(|e| e.to_string())?;
        let frontend = self.module.isa().frontend_config();
        let mut ctx = self.module.make_context();
        ctx.func.signature = hsig;
        let mut fctx = FunctionBuilderContext::new();
        {
            let mut b = FunctionBuilder::new(&mut ctx.func, &mut fctx);
            let blk = b.create_block();
            b.append_block_params_for_function_params(blk);
            b.switch_to_block(blk);
            b.seal_block(blk);
            let req = b.block_params(blk)[0];
            let zero = b.ins().iconst(I64, 0);
            let mut args = vec![req];
            args.extend((1..nparams).map(|_| zero));
            let f = self.module.declare_func_in_func(handle, b.func);
            let c = b.ins().call(f, &args);
            let res = b.inst_results(c)[0];
            b.ins().return_(&[res]);
            b.finalize(frontend);
        }
        self.module.define_function(hid, &mut ctx).map_err(gen_err)?;
        self.module.clear_context(&mut ctx);

        let mut sig = self.module.make_signature();
        sig.params.extend([AbiParam::new(I64), AbiParam::new(I64)]);
        sig.returns.push(AbiParam::new(I64));
        let id = self.module.declare_function("marmot_main", Linkage::Export, &sig).map_err(|e| e.to_string())?;
        let serve = self.rt_fn("marmot_serve", 1, true);
        ctx.func.signature = sig;
        {
            let mut b = FunctionBuilder::new(&mut ctx.func, &mut fctx);
            let blk = b.create_block();
            b.append_block_params_for_function_params(blk);
            b.switch_to_block(blk);
            b.seal_block(blk);
            self.prologue(&mut b);
            let h = self.module.declare_func_in_func(hid, b.func);
            let addr = b.ins().func_addr(I64, h);
            let s = self.module.declare_func_in_func(serve, b.func);
            let c = b.ins().call(s, &[addr]);
            let code = b.inst_results(c)[0];
            b.ins().return_(&[code]);
            b.finalize(frontend);
        }
        self.module.define_function(id, &mut ctx).map_err(gen_err)
    }

    /// `marmot_main(argc, argv) -> exit code`: calls main and prints or returns its result.
    fn entry_wrapper(&mut self, main: FuncId, kind: Entry, nparams: usize) -> Result<(), String> {
        let mut sig = self.module.make_signature();
        sig.params.extend([AbiParam::new(I64), AbiParam::new(I64)]);
        sig.returns.push(AbiParam::new(I64));
        let id = self.module.declare_function("marmot_main", Linkage::Export, &sig).map_err(|e| e.to_string())?;
        let print = match kind {
            Entry::Int => self.rt_fn("marmot_print_int", 1, true),
            Entry::Bool => self.rt_fn("marmot_print_bool", 1, true),
            Entry::Cli => self.rt_fn("marmot_cli_exit", 1, true),
        };
        let cli = self.rt_fn("marmot_cli", 2, true);
        let mut ctx = self.module.make_context();
        ctx.func.signature = sig;
        let mut fctx = FunctionBuilderContext::new();
        let frontend = self.module.isa().frontend_config();
        {
            let mut b = FunctionBuilder::new(&mut ctx.func, &mut fctx);
            let blk = b.create_block();
            b.append_block_params_for_function_params(blk);
            b.switch_to_block(blk);
            b.seal_block(blk);
            self.prologue(&mut b);
            let (argc, argv) = (b.block_params(blk)[0], b.block_params(blk)[1]);
            let main_ref = self.module.declare_func_in_func(main, b.func);
            let print_ref = self.module.declare_func_in_func(print, b.func);
            let mut args = Vec::new();
            if kind == Entry::Cli {
                let cli_ref = self.module.declare_func_in_func(cli, b.func);
                let c = b.ins().call(cli_ref, &[argc, argv]);
                args.push(b.inst_results(c)[0]);
                let zero = b.ins().iconst(I64, 0);
                args.extend((1..nparams).map(|_| zero));
            }
            let call = b.ins().call(main_ref, &args);
            let v = b.inst_results(call)[0];
            let p = b.ins().call(print_ref, &[v]);
            let code = b.inst_results(p)[0];
            b.ins().return_(&[code]);
            b.finalize(frontend);
        }
        self.module
            .define_function(id, &mut ctx)
            .map_err(|e| format!("native code generation failed (compiler bug): {e:?}"))
    }
}
