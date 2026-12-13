//! Native backend: MMX-IR → Cranelift → object file, linked with the runtime (`crates/mmx-rt`).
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
//! Memory (08 5장): Perceus-style reference counting. Every local owns one reference. A use
//! passes ownership when it is the last mention of the variable in its statement (evaluated
//! last), the variable is dead afterwards and the use is not under `?:`/`&&`/`||`; other uses
//! `dup`. A variable is dropped as soon as it is dead. Field reads, loop elements and lambda
//! parameters borrow. Containers given away for the last time are changed in place when no one
//! else holds them (reuse).

mod func;
mod live;

use std::collections::{BTreeMap, VecDeque};
use std::rc::Rc;

use cranelift_codegen::ir::types::I64;
use cranelift_codegen::ir::{AbiParam, InstBuilder, Signature};
use cranelift_codegen::settings::{self, Configurable};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use cranelift_module::{default_libcall_names, DataDescription, DataId, FuncId, Linkage, Module as _};
use cranelift_object::{ObjectBuilder, ObjectModule};

use crate::diag::{LineIndex, Span};
use crate::ir::{local_name, Cap, Expr, FnDef, Item, Ty};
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
}

impl NTy {
    pub fn heap(&self) -> bool {
        !matches!(self, NTy::Int | NTy::Bool | NTy::Float | NTy::Cap(_))
    }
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
        Ty::Result(a, b) => Ty::Result(Box::new(f(a)), Box::new(f(b))),
        Ty::Fn(ps, r) => Ty::Fn(ps.iter().map(f).collect(), Box::new(f(r))),
        Ty::Table(x) => Ty::Table(Box::new(f(x))),
        _ => t.clone(),
    }
}

/// Compiles the program's entry and everything it reaches into an object file whose
/// `mmx_main(argc, argv)` runs the program and returns its exit code.
pub fn build_object(prog: &Program) -> Result<Vec<u8>, String> {
    let mut flags = settings::builder();
    flags.set("opt_level", "speed").map_err(|e| e.to_string())?;
    let isa = cranelift_native::builder()
        .map_err(|e| format!("이 컴퓨터는 네이티브 출력을 지원하지 않습니다: {e}"))?
        .finish(settings::Flags::new(flags))
        .map_err(|e| e.to_string())?;
    let builder = ObjectBuilder::new(isa, "mmx_program", default_libcall_names()).map_err(|e| e.to_string())?;
    let mut g = Gen::new(prog, ObjectModule::new(builder));

    let entry = prog.entry;
    let q = prog.qualify(entry, "main");
    let Some((_, main)) = g.fns.get(&q).copied() else {
        return Err(format!("{}: 네이티브 출력의 진입점은 `export function main`입니다", prog.files[entry].id));
    };
    let kind = match (main.params.is_empty(), g.nty(&main.ret)) {
        (true, Some(NTy::Int)) => Entry::Int,
        (true, Some(NTy::Bool)) => Entry::Bool,
        (false, _) if main.params.first().is_some_and(|p| matches!(&p.ty, Ty::Named(n) if n == "Cli")) => Entry::Cli,
        _ => return Err(g.err(entry, main.span, "이런 모양의 main")),
    };
    let main_id = g.instance(&q, &[], entry, main.span)?;
    while let Some(key) = g.queue.pop_front() {
        g.compile(&key)?;
    }
    g.entry_wrapper(main_id, kind, main.params.len())?;
    let product = g.module.finish();
    product.emit().map_err(|e| e.to_string())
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
}

impl<'p> Gen<'p> {
    fn new(prog: &'p Program, module: ObjectModule) -> Self {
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
        }
    }

    fn err(&self, m: usize, span: Span, what: &str) -> String {
        let f = &self.prog.files[m];
        let (line, col) = LineIndex::new(&f.src).pos(span.start);
        format!("{}:{line}:{col}: 네이티브 출력은 아직 {what}을(를) 다루지 않습니다 (TS 출력은 됩니다)", f.id)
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
            Ty::Array(x) => NTy::Arr(Rc::new(self.nty_in(x, stack)?)),
            Ty::Map(k, v) => {
                let k = self.nty_in(k, stack)?;
                if !matches!(k, NTy::Int | NTy::Str) {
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
                if out.len() > 62 {
                    return None;
                }
                NTy::Rec(Rc::new(out))
            }
            Ty::Union(vs) => {
                let mut out = Vec::new();
                for v in vs {
                    match self.nty_in(v, stack)? {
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
            Ty::Option(x) => {
                let x = self.nty_in(x, stack)?;
                NTy::Union(Rc::new(vec![rec(vec![("kind", NTy::Str), ("value", x)]), rec(vec![("kind", NTy::Str)])]))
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
            _ => return None,
        })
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

    fn desc_in(&self, t: &NTy, out: &mut String, refs: &mut Vec<NTy>) {
        match t {
            NTy::Int => out.push('i'),
            NTy::Bool => out.push('b'),
            NTy::Float => out.push('f'),
            NTy::Str => out.push('s'),
            NTy::Dec => out.push('d'),
            NTy::Cap(_) => out.push('i'),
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
                return Err(self.err(fm, f.span, "타입 인자를 알 수 없는 제네릭 호출"));
            }
            let subst: BTreeMap<String, Ty> = f.tparams.iter().cloned().zip(targs.iter().cloned()).collect();
            for p in &f.params {
                if self.nty(&subst_ty(&p.ty, &subst)).is_none() {
                    return Err(self.err(fm, p.span, &format!("매개변수 타입 `{}`", p.ty.show())));
                }
            }
            if self.nty(&subst_ty(&f.ret, &subst)).is_none() {
                return Err(self.err(fm, f.span, &format!("반환 타입 `{}`", f.ret.show())));
            }
            (f.params.len(), subst)
        } else if self.consts.contains_key(q) {
            (0, BTreeMap::new())
        } else {
            return Err(self.err(m, span, &format!("표준 함수 `{}`", local_name(q))));
        };
        let sig = self.signature(params);
        let name = format!("mmx_f{}", self.instances.len());
        let id = self.module.declare_function(&name, Linkage::Local, &sig).map_err(|e| e.to_string())?;
        self.instances.insert(key.clone(), Instance { id, q: q.to_string(), subst });
        self.queue.push_back(key);
        Ok(id)
    }

    /// A runtime function (all arguments and results are 64-bit words).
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
        let name = format!("mmx_b{}", self.blobs.len());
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
        let name = format!("mmx_s{}", self.lits.len());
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

    /// `mmx_main(argc, argv) -> exit code`: calls main and prints or returns its result.
    fn entry_wrapper(&mut self, main: FuncId, kind: Entry, nparams: usize) -> Result<(), String> {
        let mut sig = self.module.make_signature();
        sig.params.extend([AbiParam::new(I64), AbiParam::new(I64)]);
        sig.returns.push(AbiParam::new(I64));
        let id = self.module.declare_function("mmx_main", Linkage::Export, &sig).map_err(|e| e.to_string())?;
        let print = match kind {
            Entry::Int => self.rt_fn("mmx_print_int", 1, false),
            Entry::Bool => self.rt_fn("mmx_print_bool", 1, false),
            Entry::Cli => self.rt_fn("mmx_cli_exit", 1, true),
        };
        let cli = self.rt_fn("mmx_cli", 2, true);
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
            let code = if kind == Entry::Cli { b.inst_results(p)[0] } else { b.ins().iconst(I64, 0) };
            b.ins().return_(&[code]);
            b.finalize(frontend);
        }
        self.module.define_function(id, &mut ctx).map_err(|e| format!("네이티브 코드 생성 실패 (컴파일러 버그): {e:?}"))
    }
}
