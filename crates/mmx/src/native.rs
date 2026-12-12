//! Native backend: MMX-IR → Cranelift → object file, linked with `std/native/rt.rs`.
//!
//! Covers `int`, `boolean`, records, top-level functions and consts, `let`/assignment, `if`,
//! counted `for`, `return`/`break`/`continue`, `intDiv` and `%`. Everything else is refused
//! with its location; the TS backend stays the reference for what a program means.
//!
//! Memory (08 5장): records are heap blocks `[rc, field count, record-field mask, fields...]`
//! (fields in code-point order of their names) with Perceus-style reference counting. Every
//! variable owns one reference. A use passes ownership when it is the variable's last use (the
//! only mention in its statement, the variable dead afterwards, not under `?:`/`&&`/`||`);
//! other uses `dup`. A variable is dropped as soon as it is dead: after a statement, at the
//! start of a branch or loop body that does not use it, before `return`/`break`/`continue`.
//! Field reads borrow. Reuse of dropped blocks is not done yet.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use cranelift_codegen::ir::condcodes::IntCC;
use cranelift_codegen::ir::types::I64;
use cranelift_codegen::ir::{
    AbiParam, Block as CBlock, FuncRef, InstBuilder, MemFlagsData, Signature, TrapCode, Value,
};
use cranelift_codegen::settings::{self, Configurable};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use cranelift_module::{default_libcall_names, FuncId, Linkage, Module as _};
use cranelift_object::{ObjectBuilder, ObjectModule};

use crate::diag::{LineIndex, Span};
use crate::ir::{local_name, BinOp, Block, Expr, ExprKind, FnDef, Item, RecField, Stmt, StmtKind, Ty, UnOp};
use crate::program::{NameKind, Program};

/// The runtime linked into every native program.
pub const RUNTIME: &str = include_str!("../../../std/native/rt.rs");

/// `int` is ±(2^53−1) in every backend.
const INT_MAX: i64 = (1 << 53) - 1;
/// Record header words before the fields.
const HEADER: usize = 3;
/// Panic codes of `mmx_panic` (messages are the TS runtime's).
const P_OVERFLOW: i64 = 1;
const P_DIV0: i64 = 2;
const P_REM0: i64 = 3;

#[derive(Clone, Debug, PartialEq)]
enum NTy {
    Int,
    Bool,
    /// Fields sorted by name.
    Rec(Vec<(String, NTy)>),
}

impl NTy {
    fn is_rec(&self) -> bool {
        matches!(self, NTy::Rec(_))
    }
}

type Set = BTreeSet<String>;

/// Compiles the program's `export function main(): int | boolean` and everything it reaches
/// into an object file whose `mmx_main` prints main's result.
pub fn build_object(prog: &Program) -> Result<Vec<u8>, String> {
    let mut flags = settings::builder();
    flags.set("opt_level", "speed").map_err(|e| e.to_string())?;
    let isa = cranelift_native::builder()
        .map_err(|e| format!("이 컴퓨터는 네이티브 출력을 지원하지 않습니다: {e}"))?
        .finish(settings::Flags::new(flags))
        .map_err(|e| e.to_string())?;
    let builder = ObjectBuilder::new(isa, "mmx_program", default_libcall_names()).map_err(|e| e.to_string())?;
    let mut g = Gen::new(prog, ObjectModule::new(builder))?;

    let entry = prog.entry;
    let main = g.fns.get(&prog.qualify(entry, "main")).map(|(_, f)| *f);
    let Some(main) = main.filter(|f| f.exported && f.params.is_empty()) else {
        return Err(format!(
            "{}: 네이티브 출력의 진입점은 `export function main(): int` (또는 boolean)입니다",
            prog.files[entry].id
        ));
    };
    let kind = match g.nty(&main.ret) {
        Some(NTy::Int) => "mmx_print_int",
        Some(NTy::Bool) => "mmx_print_bool",
        _ => return Err(g.err(entry, main.span, "int·boolean이 아닌 main 반환")),
    };
    let main_id = g.func_id(&prog.qualify(entry, "main"), entry, main.span)?;
    while let Some(q) = g.queue.pop_front() {
        g.compile(&q)?;
    }
    g.entry_wrapper(main_id, kind)?;
    let product = g.module.finish();
    product.emit().map_err(|e| e.to_string())
}

struct Gen<'p> {
    prog: &'p Program,
    /// Qualified name → definition, for non-generic type aliases.
    aliases: BTreeMap<String, Ty>,
    fns: BTreeMap<String, (usize, &'p FnDef)>,
    /// Qualified const name → (module, value).
    consts: BTreeMap<String, (usize, &'p Expr, Span)>,
    module: ObjectModule,
    ids: BTreeMap<String, FuncId>,
    queue: VecDeque<String>,
    rt: BTreeMap<&'static str, FuncId>,
}

impl<'p> Gen<'p> {
    fn new(prog: &'p Program, mut module: ObjectModule) -> Result<Self, String> {
        let mut aliases = BTreeMap::new();
        let mut fns = BTreeMap::new();
        let mut consts = BTreeMap::new();
        for (m, md) in prog.modules.iter().enumerate() {
            for it in &md.items {
                match it {
                    Item::Type(t) if t.params.is_empty() => {
                        aliases.insert(prog.qualify(m, &t.name), t.ty.clone());
                    }
                    Item::Fn(f) => {
                        fns.insert(prog.qualify(m, &f.name), (m, f));
                    }
                    Item::Const(c) => {
                        consts.insert(prog.qualify(m, &c.name), (m, &c.value, c.span));
                    }
                    Item::Type(_) => {}
                }
            }
        }
        let mut rt = BTreeMap::new();
        let runtime: [(&'static str, usize, bool); 6] = [
            ("mmx_alloc", 2, true),
            ("mmx_dup", 1, false),
            ("mmx_drop", 1, false),
            ("mmx_panic", 1, false),
            ("mmx_print_int", 1, false),
            ("mmx_print_bool", 1, false),
        ];
        for (name, n, ret) in runtime {
            let mut sig = module.make_signature();
            sig.params.extend((0..n).map(|_| AbiParam::new(I64)));
            if ret {
                sig.returns.push(AbiParam::new(I64));
            }
            let id = module.declare_function(name, Linkage::Import, &sig).map_err(|e| e.to_string())?;
            rt.insert(name, id);
        }
        Ok(Gen { prog, aliases, fns, consts, module, ids: BTreeMap::new(), queue: VecDeque::new(), rt })
    }

    fn err(&self, m: usize, span: Span, what: &str) -> String {
        let f = &self.prog.files[m];
        let (line, col) = LineIndex::new(&f.src).pos(span.start);
        format!("{}:{line}:{col}: 네이티브 출력은 아직 {what}을(를) 다루지 않습니다 (TS 출력은 됩니다)", f.id)
    }

    fn nty(&self, t: &Ty) -> Option<NTy> {
        match t {
            Ty::Int => Some(NTy::Int),
            Ty::Bool => Some(NTy::Bool),
            Ty::Record(fs) => {
                let mut out = fs.iter().map(|(n, t)| Some((n.clone(), self.nty(t)?))).collect::<Option<Vec<_>>>()?;
                out.sort_by(|a, b| a.0.cmp(&b.0));
                (out.len() <= 62).then_some(NTy::Rec(out))
            }
            Ty::Named(n) => self.aliases.get(n).and_then(|t| self.nty(t)),
            _ => None,
        }
    }

    fn signature(&self, params: usize) -> Signature {
        let mut sig = self.module.make_signature();
        sig.params.extend((0..params).map(|_| AbiParam::new(I64)));
        sig.returns.push(AbiParam::new(I64));
        sig
    }

    /// Declares a user function or const (as a function of no arguments) on first use.
    fn func_id(&mut self, q: &str, m: usize, span: Span) -> Result<FuncId, String> {
        if let Some(id) = self.ids.get(q) {
            return Ok(*id);
        }
        let params = if let Some((fm, f)) = self.fns.get(q).copied() {
            if !f.tparams.is_empty() {
                return Err(self.err(fm, f.span, "제네릭 함수"));
            }
            for p in &f.params {
                if self.nty(&p.ty).is_none() {
                    return Err(self.err(fm, p.span, &format!("매개변수 타입 `{}`", p.ty.show())));
                }
            }
            if self.nty(&f.ret).is_none() {
                return Err(self.err(fm, f.span, &format!("반환 타입 `{}`", f.ret.show())));
            }
            f.params.len()
        } else if self.consts.contains_key(q) {
            0
        } else {
            return Err(self.err(m, span, &format!("표준 함수 `{}`", local_name(q))));
        };
        let sig = self.signature(params);
        let name = format!("mmx_f{}", self.ids.len());
        let id = self.module.declare_function(&name, Linkage::Local, &sig).map_err(|e| e.to_string())?;
        self.ids.insert(q.to_string(), id);
        self.queue.push_back(q.to_string());
        Ok(id)
    }

    fn compile(&mut self, q: &str) -> Result<(), String> {
        let id = self.ids[q];
        let (m, params, ret, body) = if let Some((m, f)) = self.fns.get(q).copied() {
            let ps: Vec<(String, Ty)> = f.params.iter().map(|p| (p.name.clone(), p.ty.clone())).collect();
            (m, ps, f.ret.clone(), f.body.clone())
        } else {
            let (m, value, span) = self.consts[q];
            let ret = value.ty.clone();
            (m, Vec::new(), ret, vec![Stmt { kind: StmtKind::Return(value.clone()), span }])
        };
        // Unique names for every local, so liveness can work on plain names.
        let mut rn = Renamer { scopes: vec![BTreeMap::new()], n: 0 };
        let params: Vec<(String, Ty)> = params.into_iter().map(|(n, t)| (rn.bind(&n), t)).collect();
        let mut body = body;
        rn.block(&mut body);

        let mut ctx = self.module.make_context();
        ctx.func.signature = self.signature(params.len());
        let mut fctx = FunctionBuilderContext::new();
        let frontend = self.module.isa().frontend_config();
        {
            let b = FunctionBuilder::new(&mut ctx.func, &mut fctx);
            if self.nty(&ret).is_none() {
                return Err(self.err(m, Span::new(0, 0), "반환 타입"));
            }
            let mut f = FnGen {
                g: self,
                b,
                m,
                vars: BTreeMap::new(),
                held: Set::new(),
                frefs: BTreeMap::new(),
                panics: Vec::new(),
                occ: BTreeMap::new(),
                after: Set::new(),
                cond_depth: 0,
                loops: Vec::new(),
            };
            let start = f.b.create_block();
            f.b.append_block_params_for_function_params(start);
            f.b.switch_to_block(start);
            f.b.seal_block(start);
            for (i, (name, ty)) in params.iter().enumerate() {
                let t = f.g.nty(ty).ok_or_else(|| f.g.err(m, Span::new(0, 0), "매개변수 타입"))?;
                let v = f.b.block_params(start)[i];
                let var = f.b.declare_var(I64);
                f.b.def_var(var, v);
                if t.is_rec() {
                    f.held.insert(name.clone());
                }
                f.vars.insert(name.clone(), (var, t));
            }
            let done = f.block(&body, &Set::new())?;
            if !done {
                f.b.ins().trap(TrapCode::unwrap_user(1));
            }
            f.panic_blocks();
            f.b.finalize(frontend);
        }
        self.module.define_function(id, &mut ctx).map_err(|e| format!("네이티브 코드 생성 실패 (컴파일러 버그): {e:?}"))
    }

    /// `mmx_main()`: calls main and prints its result.
    fn entry_wrapper(&mut self, main: FuncId, print: &'static str) -> Result<(), String> {
        let sig = self.module.make_signature();
        let id = self.module.declare_function("mmx_main", Linkage::Export, &sig).map_err(|e| e.to_string())?;
        let mut ctx = self.module.make_context();
        ctx.func.signature = sig;
        let mut fctx = FunctionBuilderContext::new();
        let frontend = self.module.isa().frontend_config();
        {
            let mut b = FunctionBuilder::new(&mut ctx.func, &mut fctx);
            let blk = b.create_block();
            b.switch_to_block(blk);
            b.seal_block(blk);
            let main_ref = self.module.declare_func_in_func(main, b.func);
            let print_ref = self.module.declare_func_in_func(self.rt[print], b.func);
            let call = b.ins().call(main_ref, &[]);
            let v = b.inst_results(call)[0];
            b.ins().call(print_ref, &[v]);
            b.ins().return_(&[]);
            b.finalize(frontend);
        }
        self.module.define_function(id, &mut ctx).map_err(|e| format!("네이티브 코드 생성 실패 (컴파일러 버그): {e:?}"))
    }
}

struct LoopCtx {
    latch: CBlock,
    exit: CBlock,
    head: Set,
    after: Set,
}

struct FnGen<'g, 'p, 'b> {
    g: &'g mut Gen<'p>,
    b: FunctionBuilder<'b>,
    m: usize,
    vars: BTreeMap<String, (Variable, NTy)>,
    /// Record variables that currently own a reference.
    held: Set,
    frefs: BTreeMap<FuncId, FuncRef>,
    panics: Vec<(CBlock, i64)>,
    /// Mentions of each variable in the statement being compiled, and what is live after it.
    occ: BTreeMap<String, usize>,
    after: Set,
    /// Inside `?:` arms or the right side of `&&`/`||`: uses never pass ownership.
    cond_depth: usize,
    loops: Vec<LoopCtx>,
}

impl FnGen<'_, '_, '_> {
    fn err(&self, span: Span, what: &str) -> String {
        self.g.err(self.m, span, what)
    }

    fn fref(&mut self, id: FuncId) -> FuncRef {
        if let Some(r) = self.frefs.get(&id) {
            return *r;
        }
        let r = self.g.module.declare_func_in_func(id, self.b.func);
        self.frefs.insert(id, r);
        r
    }

    fn call_rt(&mut self, name: &'static str, args: &[Value]) -> Option<Value> {
        let r = self.fref(self.g.rt[name]);
        let call = self.b.ins().call(r, args);
        self.b.inst_results(call).first().copied()
    }

    fn dup(&mut self, v: Value) {
        self.call_rt("mmx_dup", &[v]);
    }

    fn drop_val(&mut self, v: Value) {
        self.call_rt("mmx_drop", &[v]);
    }

    /// Drops every owned variable not in `live`.
    fn drop_dead(&mut self, live: &Set) {
        let dead: Vec<String> = self.held.iter().filter(|x| !live.contains(*x)).cloned().collect();
        for x in dead {
            let var = self.vars[&x].0;
            let v = self.b.use_var(var);
            self.drop_val(v);
            self.held.remove(&x);
        }
    }

    fn panic_if(&mut self, cond: Value, code: i64) {
        let pb = self.b.create_block();
        self.panics.push((pb, code));
        let cont = self.b.create_block();
        self.b.ins().brif(cond, pb, &[], cont, &[]);
        self.b.switch_to_block(cont);
        self.b.seal_block(cont);
    }

    fn panic_blocks(&mut self) {
        for (pb, code) in std::mem::take(&mut self.panics) {
            self.b.switch_to_block(pb);
            self.b.seal_block(pb);
            let c = self.b.ins().iconst(I64, code);
            self.call_rt("mmx_panic", &[c]);
            self.b.ins().trap(TrapCode::unwrap_user(1));
        }
    }

    fn check_range(&mut self, v: Value) {
        let shifted = self.b.ins().iadd_imm_s(v, INT_MAX);
        let bad = self.b.ins().icmp_imm_s(IntCC::UnsignedGreaterThan, shifted, 2 * INT_MAX);
        self.panic_if(bad, P_OVERFLOW);
    }

    // ---------- statements ----------

    fn loop_sets(&self) -> Option<(Set, Set)> {
        self.loops.last().map(|l| (l.after.clone(), l.head.clone()))
    }

    /// Compiles a block; `true` when it always ends in `return`/`break`/`continue`.
    fn block(&mut self, stmts: &[Stmt], after: &Set) -> Result<bool, String> {
        let lp = self.loop_sets();
        for (k, s) in stmts.iter().enumerate() {
            let live_after = live_block(&stmts[k + 1..], after, lp.as_ref());
            if self.stmt(s, &live_after)? {
                return Ok(true);
            }
            self.drop_dead(&live_after);
        }
        Ok(false)
    }

    fn set_ctx(&mut self, exprs: &[&Expr], after: &Set) {
        self.occ.clear();
        for e in exprs {
            count_vars(e, &mut self.occ);
        }
        self.after = after.clone();
    }

    fn stmt(&mut self, s: &Stmt, after: &Set) -> Result<bool, String> {
        let lp = self.loop_sets();
        match &s.kind {
            StmtKind::Let { name, value, .. } => {
                let mut a = after.clone();
                a.remove(name);
                self.set_ctx(&[value], &a);
                let (v, t) = self.expr(value)?;
                let var = self.b.declare_var(I64);
                self.b.def_var(var, v);
                if t.is_rec() {
                    self.held.insert(name.clone());
                }
                self.vars.insert(name.clone(), (var, t));
                Ok(false)
            }
            StmtKind::Assign { name, value } => {
                let mut a = after.clone();
                a.remove(name);
                self.set_ctx(&[value], &a);
                let (v, _) = self.expr(value)?;
                let (var, t) = self.vars.get(name).cloned().ok_or_else(|| self.err(s.span, "이 대입"))?;
                if t.is_rec() {
                    if self.held.remove(name) {
                        let old = self.b.use_var(var);
                        self.drop_val(old);
                    }
                    self.held.insert(name.clone());
                }
                self.b.def_var(var, v);
                Ok(false)
            }
            StmtKind::If { cond, then, els } => {
                let empty: Block = Vec::new();
                let els = els.as_ref().unwrap_or(&empty);
                let lt = live_block(then, after, lp.as_ref());
                let le = live_block(els, after, lp.as_ref());
                let both: Set = lt.union(&le).cloned().collect();
                self.set_ctx(&[cond], &both);
                let (c, _) = self.expr(cond)?;
                let (tb, eb, mb) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
                self.b.ins().brif(c, tb, &[], eb, &[]);
                let held0 = self.held.clone();
                self.b.switch_to_block(tb);
                self.b.seal_block(tb);
                self.drop_dead(&lt);
                let t_done = self.block(then, after)?;
                if !t_done {
                    self.b.ins().jump(mb, &[]);
                }
                self.held = held0.clone();
                self.b.switch_to_block(eb);
                self.b.seal_block(eb);
                self.drop_dead(&le);
                let e_done = self.block(els, after)?;
                if !e_done {
                    self.b.ins().jump(mb, &[]);
                }
                self.held = held0.intersection(after).cloned().collect();
                self.b.switch_to_block(mb);
                self.b.seal_block(mb);
                if t_done && e_done {
                    self.b.ins().trap(TrapCode::unwrap_user(1));
                }
                Ok(t_done && e_done)
            }
            StmtKind::ForRange { var, start, end, body } => {
                let head = loop_head(var, end, body, after);
                self.set_ctx(&[start], &head);
                let (sv, _) = self.expr(start)?;
                let iv = self.b.declare_var(I64);
                self.b.def_var(iv, sv);
                self.vars.insert(var.clone(), (iv, NTy::Int));
                self.drop_dead(&head);
                let (header, body_b, latch, exit_hdr, exit) = (
                    self.b.create_block(),
                    self.b.create_block(),
                    self.b.create_block(),
                    self.b.create_block(),
                    self.b.create_block(),
                );
                self.b.ins().jump(header, &[]);
                self.b.switch_to_block(header);
                let lb = live_block(body, &head, Some(&(after.clone(), head.clone())));
                let end_after: Set = lb.union(after).cloned().collect();
                self.set_ctx(&[end], &end_after);
                let (ev, _) = self.expr(end)?;
                let i = self.b.use_var(iv);
                let c = self.b.ins().icmp(IntCC::SignedLessThan, i, ev);
                self.b.ins().brif(c, body_b, &[], exit_hdr, &[]);
                let held_hdr = self.held.clone();

                self.b.switch_to_block(body_b);
                self.b.seal_block(body_b);
                self.drop_dead(&lb);
                self.loops.push(LoopCtx { latch, exit, head: head.clone(), after: after.clone() });
                let done = self.block(body, &head)?;
                self.loops.pop();
                if !done {
                    self.b.ins().jump(latch, &[]);
                }
                self.b.switch_to_block(latch);
                self.b.seal_block(latch);
                let i = self.b.use_var(iv);
                let next = self.b.ins().iadd_imm_s(i, 1);
                self.b.def_var(iv, next);
                self.b.ins().jump(header, &[]);
                self.b.seal_block(header);

                self.held = held_hdr.clone();
                self.b.switch_to_block(exit_hdr);
                self.b.seal_block(exit_hdr);
                self.drop_dead(after);
                self.b.ins().jump(exit, &[]);
                self.b.switch_to_block(exit);
                self.b.seal_block(exit);
                self.held = held_hdr.intersection(after).cloned().collect();
                Ok(false)
            }
            StmtKind::Return(e) => {
                self.set_ctx(&[e], &Set::new());
                let (v, _) = self.expr(e)?;
                self.drop_dead(&Set::new());
                self.b.ins().return_(&[v]);
                Ok(true)
            }
            StmtKind::Break | StmtKind::Continue => {
                let Some(l) = self.loops.last() else {
                    return Err(self.err(s.span, "반복 밖의 break·continue"));
                };
                let (target, live) = if matches!(s.kind, StmtKind::Break) {
                    (l.exit, l.after.clone())
                } else {
                    (l.latch, l.head.clone())
                };
                self.drop_dead(&live);
                self.b.ins().jump(target, &[]);
                Ok(true)
            }
            StmtKind::Expr(e) => {
                self.set_ctx(&[e], after);
                let (v, t) = self.expr(e)?;
                if t.is_rec() {
                    self.drop_val(v);
                }
                Ok(false)
            }
            StmtKind::Switch { .. } => Err(self.err(s.span, "switch")),
            StmtKind::ForOf { .. } => Err(self.err(s.span, "for...of")),
        }
    }

    // ---------- expressions ----------

    fn consumable(&self, x: &str) -> bool {
        self.cond_depth == 0 && self.occ.get(x) == Some(&1) && !self.after.contains(x) && self.held.contains(x)
    }

    fn int_operand(&mut self, e: &Expr) -> Result<Value, String> {
        match self.expr(e)? {
            (v, NTy::Int | NTy::Bool) => Ok(v),
            _ => Err(self.err(e.span, "이 연산")),
        }
    }

    /// A record to read from: a local is borrowed, anything else is an owned temporary.
    fn borrow(&mut self, e: &Expr) -> Result<(Value, NTy, bool), String> {
        if let ExprKind::Var(x) = &e.kind {
            if let Some((var, t)) = self.vars.get(x).cloned() {
                let v = self.b.use_var(var);
                return Ok((v, t, false));
            }
        }
        let (v, t) = self.expr(e)?;
        Ok((v, t, true))
    }

    fn load_field(&mut self, p: Value, i: usize) -> Value {
        self.b.ins().load(I64, MemFlagsData::trusted(), p, ((HEADER + i) * 8) as i32)
    }

    fn call_user(&mut self, q: &str, args: &[Expr], span: Span) -> Result<Value, String> {
        let id = self.g.func_id(q, self.m, span)?;
        let mut vals = Vec::with_capacity(args.len());
        for a in args {
            vals.push(self.expr(a)?.0);
        }
        let r = self.fref(id);
        let call = self.b.ins().call(r, &vals);
        Ok(self.b.inst_results(call)[0])
    }

    fn ty_of(&self, e: &Expr) -> Result<NTy, String> {
        self.g.nty(&e.ty).ok_or_else(|| self.err(e.span, &format!("타입 `{}`", e.ty.show())))
    }

    fn expr(&mut self, e: &Expr) -> Result<(Value, NTy), String> {
        match &e.kind {
            ExprKind::Int(n) => Ok((self.b.ins().iconst(I64, *n), NTy::Int)),
            ExprKind::Bool(x) => Ok((self.b.ins().iconst(I64, i64::from(*x)), NTy::Bool)),
            ExprKind::Var(x) => {
                if let Some((var, t)) = self.vars.get(x).cloned() {
                    let v = self.b.use_var(var);
                    if t.is_rec() {
                        if self.consumable(x) {
                            self.held.remove(x);
                        } else {
                            self.dup(v);
                        }
                    }
                    return Ok((v, t));
                }
                let q = self.const_name(x).ok_or_else(|| self.err(e.span, &format!("이름 `{x}`")))?;
                let t = self.ty_of(e)?;
                Ok((self.call_user(&q, &[], e.span)?, t))
            }
            ExprKind::Field(base, f) => {
                let (p, t, owned) = self.borrow(base)?;
                let NTy::Rec(fs) = t else {
                    return Err(self.err(e.span, &format!("`.{f}` 읽기")));
                };
                let i = fs.iter().position(|(n, _)| n == f).ok_or_else(|| self.err(e.span, "이 필드"))?;
                let ft = fs[i].1.clone();
                let v = self.load_field(p, i);
                if ft.is_rec() {
                    self.dup(v);
                }
                if owned {
                    self.drop_val(p);
                }
                Ok((v, ft))
            }
            ExprKind::Call { name, args, .. } => {
                if name == "intDiv" && args.len() == 2 {
                    let a = self.int_operand(&args[0])?;
                    let b = self.int_operand(&args[1])?;
                    let zero = self.b.ins().icmp_imm_s(IntCC::Equal, b, 0);
                    self.panic_if(zero, P_DIV0);
                    return Ok((self.b.ins().sdiv(a, b), NTy::Int));
                }
                if !self.g.fns.contains_key(name) {
                    return Err(self.err(e.span, &format!("표준 함수 `{name}`")));
                }
                let t = self.ty_of(e)?;
                Ok((self.call_user(name, args, e.span)?, t))
            }
            ExprKind::Record(fields) => self.record(e, fields),
            ExprKind::Binary(op, l, r) => self.binary(e, *op, l, r),
            ExprKind::Unary(op, x) => {
                let v = self.int_operand(x)?;
                Ok(match op {
                    UnOp::Neg => (self.b.ins().ineg(v), NTy::Int),
                    UnOp::Not => (self.b.ins().bxor_imm_s(v, 1), NTy::Bool),
                })
            }
            ExprKind::Cond(c, a, b) => {
                let t = self.ty_of(e)?;
                let cv = self.int_operand(c)?;
                let (ab, bb, mb) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
                self.b.append_block_param(mb, I64);
                self.b.ins().brif(cv, ab, &[], bb, &[]);
                self.cond_depth += 1;
                for (blk, arm) in [(ab, a), (bb, b)] {
                    self.b.switch_to_block(blk);
                    self.b.seal_block(blk);
                    let (v, _) = self.expr(arm)?;
                    self.b.ins().jump(mb, &[v.into()]);
                }
                self.cond_depth -= 1;
                self.b.switch_to_block(mb);
                self.b.seal_block(mb);
                Ok((self.b.block_params(mb)[0], t))
            }
            ExprKind::Float(_) => Err(self.err(e.span, "float")),
            ExprKind::Str(_) | ExprKind::Template { .. } => Err(self.err(e.span, "문자열")),
            ExprKind::Regex { .. } => Err(self.err(e.span, "정규식")),
            ExprKind::Index(..) | ExprKind::Array(_) => Err(self.err(e.span, "배열")),
            ExprKind::Method { name, .. } => Err(self.err(e.span, &format!("메서드 `.{name}`"))),
            ExprKind::StdCall { name, .. } => Err(self.err(e.span, &format!("표준 함수 `{name}`"))),
            ExprKind::Lambda { .. } => Err(self.err(e.span, "화살표 함수")),
        }
    }

    /// A const visible in this module: its own or imported.
    fn const_name(&self, x: &str) -> Option<String> {
        let own = self.g.prog.qualify(self.m, x);
        if self.g.consts.contains_key(&own) {
            return Some(own);
        }
        match self.g.prog.imports[self.m].get(x) {
            Some((m, NameKind::Const)) => Some(self.g.prog.qualify(*m, x)),
            _ => None,
        }
    }

    fn record(&mut self, e: &Expr, fields: &[RecField]) -> Result<(Value, NTy), String> {
        let t = self.ty_of(e)?;
        let NTy::Rec(layout) = &t else {
            return Err(self.err(e.span, "이 레코드"));
        };
        let pos = |n: &str| layout.iter().position(|(f, _)| f == n);
        let mut slots: Vec<Option<Value>> = vec![None; layout.len()];
        // Source order, as TS evaluates it; a later field replaces an earlier one.
        for f in fields {
            match f {
                RecField::Field(n, x) => {
                    let (v, _) = self.expr(x)?;
                    let i = pos(n).ok_or_else(|| self.err(x.span, "이 필드"))?;
                    if let Some(old) = slots[i].replace(v) {
                        if layout[i].1.is_rec() {
                            self.drop_val(old);
                        }
                    }
                }
                RecField::Spread(x) => {
                    let (p, st, owned) = self.borrow(x)?;
                    let NTy::Rec(sf) = st else {
                        return Err(self.err(x.span, "이 펼치기"));
                    };
                    for (j, (n, ft)) in sf.iter().enumerate() {
                        let Some(i) = pos(n) else { continue };
                        let v = self.load_field(p, j);
                        if ft.is_rec() {
                            self.dup(v);
                        }
                        if let Some(old) = slots[i].replace(v) {
                            if layout[i].1.is_rec() {
                                self.drop_val(old);
                            }
                        }
                    }
                    if owned {
                        self.drop_val(p);
                    }
                }
            }
        }
        let mask: i64 = layout.iter().enumerate().filter(|(_, (_, t))| t.is_rec()).map(|(i, _)| 1i64 << i).sum();
        let n = self.b.ins().iconst(I64, layout.len() as i64);
        let mk = self.b.ins().iconst(I64, mask);
        let p = self.call_rt("mmx_alloc", &[n, mk]).ok_or_else(|| self.err(e.span, "할당"))?;
        for (i, slot) in slots.into_iter().enumerate() {
            let v = slot.ok_or_else(|| self.err(e.span, "빠진 필드"))?;
            self.b.ins().store(MemFlagsData::trusted(), v, p, ((HEADER + i) * 8) as i32);
        }
        Ok((p, t))
    }

    fn binary(&mut self, e: &Expr, op: BinOp, l: &Expr, r: &Expr) -> Result<(Value, NTy), String> {
        if matches!(op, BinOp::And | BinOp::Or) {
            let a = self.int_operand(l)?;
            let (rb, mb) = (self.b.create_block(), self.b.create_block());
            self.b.append_block_param(mb, I64);
            if op == BinOp::And {
                self.b.ins().brif(a, rb, &[], mb, &[a.into()]);
            } else {
                self.b.ins().brif(a, mb, &[a.into()], rb, &[]);
            }
            self.b.switch_to_block(rb);
            self.b.seal_block(rb);
            self.cond_depth += 1;
            let b = self.int_operand(r)?;
            self.cond_depth -= 1;
            self.b.ins().jump(mb, &[b.into()]);
            self.b.switch_to_block(mb);
            self.b.seal_block(mb);
            return Ok((self.b.block_params(mb)[0], NTy::Bool));
        }
        if !matches!(l.ty, Ty::Int | Ty::Bool) && !matches!(op, BinOp::Eq | BinOp::Ne) {
            return Err(self.err(e.span, &format!("`{}` 연산", l.ty.show())));
        }
        let a = self.int_operand(l)?;
        let b = self.int_operand(r)?;
        let cmp = |cc: IntCC| Some(cc);
        let cc = match op {
            BinOp::Lt => cmp(IntCC::SignedLessThan),
            BinOp::Le => cmp(IntCC::SignedLessThanOrEqual),
            BinOp::Gt => cmp(IntCC::SignedGreaterThan),
            BinOp::Ge => cmp(IntCC::SignedGreaterThanOrEqual),
            BinOp::Eq => cmp(IntCC::Equal),
            BinOp::Ne => cmp(IntCC::NotEqual),
            _ => None,
        };
        if let Some(cc) = cc {
            let c = self.b.ins().icmp(cc, a, b);
            return Ok((self.b.ins().uextend(I64, c), NTy::Bool));
        }
        let v = match op {
            BinOp::Add => {
                let v = self.b.ins().iadd(a, b);
                self.check_range(v);
                v
            }
            BinOp::Sub => {
                let v = self.b.ins().isub(a, b);
                self.check_range(v);
                v
            }
            BinOp::Mul => {
                let (v, of) = self.b.ins().smul_overflow(a, b);
                self.panic_if(of, P_OVERFLOW);
                self.check_range(v);
                v
            }
            BinOp::Rem => {
                let zero = self.b.ins().icmp_imm_s(IntCC::Equal, b, 0);
                self.panic_if(zero, P_REM0);
                self.b.ins().srem(a, b)
            }
            _ => return Err(self.err(e.span, "이 연산")),
        };
        Ok((v, NTy::Int))
    }
}

// ---------- unique local names ----------

struct Renamer {
    scopes: Vec<BTreeMap<String, String>>,
    n: usize,
}

impl Renamer {
    fn bind(&mut self, name: &str) -> String {
        self.n += 1;
        let id = format!("{name}'{}", self.n);
        if let Some(s) = self.scopes.last_mut() {
            s.insert(name.to_string(), id.clone());
        }
        id
    }
    fn get(&self, name: &str) -> Option<String> {
        self.scopes.iter().rev().find_map(|s| s.get(name).cloned())
    }
    fn block(&mut self, b: &mut Block) {
        self.scopes.push(BTreeMap::new());
        for s in b {
            self.stmt(s);
        }
        self.scopes.pop();
    }
    fn stmt(&mut self, s: &mut Stmt) {
        match &mut s.kind {
            StmtKind::Let { name, value, .. } => {
                self.expr(value);
                *name = self.bind(name);
            }
            StmtKind::Assign { name, value } => {
                self.expr(value);
                if let Some(id) = self.get(name) {
                    *name = id;
                }
            }
            StmtKind::If { cond, then, els } => {
                self.expr(cond);
                self.block(then);
                if let Some(e) = els {
                    self.block(e);
                }
            }
            StmtKind::ForRange { var, start, end, body } => {
                self.expr(start);
                self.scopes.push(BTreeMap::new());
                *var = self.bind(var);
                self.expr(end);
                self.block(body);
                self.scopes.pop();
            }
            StmtKind::Return(e) | StmtKind::Expr(e) => self.expr(e),
            // Not compiled natively; refused at code generation.
            StmtKind::Switch { .. } | StmtKind::ForOf { .. } | StmtKind::Break | StmtKind::Continue => {}
        }
    }
    fn expr(&mut self, e: &mut Expr) {
        match &mut e.kind {
            ExprKind::Var(n) => {
                if let Some(id) = self.get(n) {
                    *n = id;
                }
            }
            ExprKind::Field(b, _) | ExprKind::Unary(_, b) => self.expr(b),
            ExprKind::Binary(_, a, b) => {
                self.expr(a);
                self.expr(b);
            }
            ExprKind::Cond(c, a, b) => {
                self.expr(c);
                self.expr(a);
                self.expr(b);
            }
            ExprKind::Call { args, .. } => args.iter_mut().for_each(|a| self.expr(a)),
            ExprKind::Record(fs) => {
                for f in fs {
                    match f {
                        RecField::Field(_, x) | RecField::Spread(x) => self.expr(x),
                    }
                }
            }
            // Not compiled natively; refused at code generation.
            _ => {}
        }
    }
}

// ---------- liveness (on renamed locals) ----------

fn count_vars(e: &Expr, out: &mut BTreeMap<String, usize>) {
    match &e.kind {
        ExprKind::Var(n) => *out.entry(n.clone()).or_default() += 1,
        ExprKind::Field(b, _) | ExprKind::Unary(_, b) => count_vars(b, out),
        ExprKind::Binary(_, a, b) => {
            count_vars(a, out);
            count_vars(b, out);
        }
        ExprKind::Cond(c, a, b) => {
            count_vars(c, out);
            count_vars(a, out);
            count_vars(b, out);
        }
        ExprKind::Call { args, .. } | ExprKind::StdCall { args, .. } => args.iter().for_each(|a| count_vars(a, out)),
        ExprKind::Method { recv, args, .. } => {
            count_vars(recv, out);
            args.iter().for_each(|a| count_vars(a, out));
        }
        ExprKind::Record(fs) => {
            for f in fs {
                match f {
                    RecField::Field(_, x) | RecField::Spread(x) => count_vars(x, out),
                }
            }
        }
        _ => {}
    }
}

fn uses(e: &Expr, out: &mut Set) {
    let mut m = BTreeMap::new();
    count_vars(e, &mut m);
    out.extend(m.into_keys());
}

/// Variables live before `stmts`, given those live after; `lp` = (after the loop, loop head).
fn live_block(stmts: &[Stmt], after: &Set, lp: Option<&(Set, Set)>) -> Set {
    let mut live = after.clone();
    for s in stmts.iter().rev() {
        live = live_stmt(s, &live, lp);
    }
    live
}

fn live_stmt(s: &Stmt, after: &Set, lp: Option<&(Set, Set)>) -> Set {
    match &s.kind {
        StmtKind::Let { name, value, .. } | StmtKind::Assign { name, value } => {
            let mut l = after.clone();
            l.remove(name);
            uses(value, &mut l);
            l
        }
        StmtKind::If { cond, then, els } => {
            let mut l = live_block(then, after, lp);
            match els {
                Some(e) => l.extend(live_block(e, after, lp)),
                None => l.extend(after.iter().cloned()),
            }
            uses(cond, &mut l);
            l
        }
        StmtKind::ForRange { var, start, end, body } => {
            let mut l = loop_head(var, end, body, after);
            uses(start, &mut l);
            l
        }
        StmtKind::Return(e) => {
            let mut l = Set::new();
            uses(e, &mut l);
            l
        }
        StmtKind::Break => lp.map(|p| p.0.clone()).unwrap_or_default(),
        StmtKind::Continue => lp.map(|p| p.1.clone()).unwrap_or_default(),
        StmtKind::Expr(e) => {
            let mut l = after.clone();
            uses(e, &mut l);
            l
        }
        StmtKind::Switch { .. } | StmtKind::ForOf { .. } => after.clone(),
    }
}

/// Variables live at the loop header (before the `i < end` test): a fixpoint over the back edge.
fn loop_head(var: &str, end: &Expr, body: &[Stmt], after: &Set) -> Set {
    let mut head = after.clone();
    loop {
        let mut next = live_block(body, &head, Some(&(after.clone(), head.clone())));
        next.extend(after.iter().cloned());
        uses(end, &mut next);
        next.remove(var);
        if next == head {
            return head;
        }
        head = next;
    }
}
