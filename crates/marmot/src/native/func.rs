//! Code generation for one function instance: statements, expressions, std functions.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use cranelift_codegen::ir::condcodes::{FloatCC, IntCC};
use cranelift_codegen::ir::types::{F64, I64};
use cranelift_codegen::ir::{Block as CBlock, FuncRef, InstBuilder, MemFlagsData, TrapCode, Value};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use cranelift_module::{DataId, FuncId, Module as _};

use super::live::{count_vars, live_block, loop_head, pat_names, Jumps, Renamer, Set};
use super::{shape, subst_ty, Gen, NTy};
use crate::diag::Span;
use crate::ir::{ArrElem, BinOp, Block, Cap, Expr, ExprKind, ForPat, LambdaBody, RecField, Stmt, StmtKind, Ty, UnOp};
use crate::program::NameKind;
use crate::std as stdlib;

type R<T> = Result<T, String>;

/// Words before a record's fields: `[0 | n << 8, heap-field mask, shape]`.
const HEADER: i32 = 3;
const P_OVERFLOW: i64 = 1;
// `marmot_math1`/`marmot_math2` codes beyond the `MATH_F1` positions
const F1_ABS: i64 = 100;
const F1_SIGN: i64 = 101;
const F2_POW: i64 = 0;
const F2_ATAN2: i64 = 1;
const F2_MIN: i64 = 2;
const F2_MAX: i64 = 3;
const P_DIV0: i64 = 2;
const P_REM0: i64 = 3;
const P_SWITCH: i64 = 4;

/// Runtime functions that return nothing.
const VOID: &[&str] = &[
    "marmot_throw",
    "marmot_dup",
    "marmot_drop",
    "marmot_panic",
    "marmot_sb_str",
    "marmot_sb_lit",
    "marmot_sb_int",
    "marmot_sb_float",
    "marmot_sb_bool",
    "marmot_sb_dec",
    "marmot_arr_put",
    "marmot_note_reuse",
    "marmot_int_exact",
];

/// The wrapper of a C function (`declare function name(ffi: Ffi, …): T;`): converts the values
/// (float bits → double, boolean → bool, string → a NUL-terminated copy), calls the symbol
/// `name` with the C calling convention, converts the result back, and drops its own string
/// parameters (a callee owns its parameters).
fn compile_external(g: &mut Gen, id: FuncId, f: &crate::ir::FnDef) -> R<()> {
    use cranelift_codegen::ir::types::I8;
    use cranelift_codegen::ir::AbiParam;
    use cranelift_module::Linkage;
    let cty = |t: &Ty| match t {
        Ty::Float => F64,
        Ty::Bool => I8,
        _ => I64,
    };
    let mut csig = g.module.make_signature();
    csig.params.extend(f.params.iter().skip(1).map(|p| AbiParam::new(cty(&p.ty))));
    csig.returns.push(AbiParam::new(cty(&f.ret)));
    let fail = |e: cranelift_module::ModuleError| format!("cannot declare the C function `{}`: {e}", f.name);
    let cid = g.module.declare_function(&f.name, Linkage::Import, &csig).map_err(fail)?;
    let str_in = g.rt_fn("marmot_ffi_str_in", 1, true);
    let str_free = g.rt_fn("marmot_ffi_str_free", 1, false);
    let str_out = g.rt_fn("marmot_ffi_str_out", 1, true);
    let drop = g.rt_fn("marmot_drop", 1, false);
    let mut ctx = g.module.make_context();
    ctx.func.signature = g.signature(f.params.len());
    let mut fctx = FunctionBuilderContext::new();
    let frontend = g.module.isa().frontend_config();
    {
        let mut b = FunctionBuilder::new(&mut ctx.func, &mut fctx);
        let blk = b.create_block();
        b.append_block_params_for_function_params(blk);
        b.switch_to_block(blk);
        b.seal_block(blk);
        let ps: Vec<Value> = b.block_params(blk).to_vec();
        let call = |g: &mut Gen, b: &mut FunctionBuilder, id: FuncId, args: &[Value]| {
            let r = g.module.declare_func_in_func(id, b.func);
            let c = b.ins().call(r, args);
            b.inst_results(c).first().copied()
        };
        let mut args = Vec::new();
        let mut bufs = Vec::new();
        for (p, v) in f.params.iter().zip(&ps).skip(1) {
            args.push(match p.ty {
                Ty::Float => b.ins().bitcast(F64, MemFlagsData::new(), *v),
                Ty::Bool => b.ins().ireduce(I8, *v),
                Ty::Str => {
                    let ptr = call(g, &mut b, str_in, &[*v]).expect("pointer");
                    bufs.push(ptr);
                    ptr
                }
                _ => *v,
            });
        }
        let raw = call(g, &mut b, cid, &args).expect("C result");
        let out = match f.ret {
            Ty::Float => b.ins().bitcast(I64, MemFlagsData::new(), raw),
            Ty::Bool => {
                let nz = b.ins().icmp_imm_u(IntCC::NotEqual, raw, 0);
                b.ins().uextend(I64, nz)
            }
            Ty::Str => call(g, &mut b, str_out, &[raw]).expect("string"),
            _ => {
                // a C int64 TS would round stops the program
                let check = g.rt_fn("marmot_int_exact", 1, false);
                call(g, &mut b, check, &[raw]);
                raw
            }
        };
        for ptr in bufs {
            call(g, &mut b, str_free, &[ptr]);
        }
        for (p, v) in f.params.iter().zip(&ps).skip(1) {
            if p.ty == Ty::Str {
                call(g, &mut b, drop, &[*v]);
            }
        }
        b.ins().return_(&[out]);
        b.finalize(frontend);
    }
    g.module.define_function(id, &mut ctx).map_err(|e| format!("native code generation failed (compiler bug): {e:?}"))
}

pub fn compile(g: &mut Gen, key: &str) -> R<()> {
    let inst = &g.instances[key];
    let (id, q, subst) = (inst.id, inst.q.clone(), inst.subst.clone());
    let (m, params, body) = if let Some((m, f)) = g.fns.get(&q).copied() {
        if f.external {
            return compile_external(g, id, f);
        }
        let ps: Vec<(String, Ty)> = f.params.iter().map(|p| (p.name.clone(), p.ty.clone())).collect();
        (m, ps, f.body.clone())
    } else {
        let (m, value, span) = g.consts[&q];
        (m, Vec::new(), vec![Stmt { kind: StmtKind::Return(value.clone()), span }])
    };
    let mut rn = Renamer::new();
    let params: Vec<(String, Ty)> = params.into_iter().map(|(n, t)| (rn.bind(&n), t)).collect();
    let mut body = body;
    rn.block(&mut body);

    let mut ctx = g.module.make_context();
    ctx.func.signature = g.signature(params.len());
    let mut fctx = FunctionBuilderContext::new();
    let frontend = g.module.isa().frontend_config();
    {
        let b = FunctionBuilder::new(&mut ctx.func, &mut fctx);
        let mut f = FnGen {
            g,
            b,
            m,
            subst,
            vars: BTreeMap::new(),
            held: Set::new(),
            pinned: Vec::new(),
            handlers: Vec::new(),
            frefs: BTreeMap::new(),
            panics: Vec::new(),
            occ: BTreeMap::new(),
            after: Set::new(),
            cond_depth: 0,
            jumps: Vec::new(),
            ret_target: None,
        };
        let start = f.b.create_block();
        f.b.append_block_params_for_function_params(start);
        f.b.switch_to_block(start);
        f.b.seal_block(start);
        for (i, (name, ty)) in params.iter().enumerate() {
            let t = f.ty(ty).ok_or_else(|| f.err(Span::new(0, 0), "this parameter type"))?;
            let v = f.b.block_params(start)[i];
            let var = f.b.declare_var(I64);
            f.b.def_var(var, v);
            if t.heap() {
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
    g.module.define_function(id, &mut ctx).map_err(|e| format!("native code generation failed (compiler bug): {e:?}"))
}

enum Jump {
    Loop {
        latch: CBlock,
        exit: CBlock,
        head: Set,
        after: Set,
        pinned: usize,
    },
    Switch {
        end: CBlock,
        after: Set,
    },
    /// Inside a `try` body: what is live where its `catch` starts.
    Try {
        live: Set,
    },
}

/// Where an exception thrown here goes: a `catch` block of this function.
struct Handler {
    block: CBlock,
    /// Live where the `catch` starts (owned locals not in it are dropped on the way).
    live: Set,
    /// `pinned` entries made inside the `try`, dropped on the way.
    pinned: usize,
}

struct FnGen<'g, 'p, 'b> {
    g: &'g mut Gen<'p>,
    b: FunctionBuilder<'b>,
    m: usize,
    subst: BTreeMap<String, Ty>,
    vars: BTreeMap<String, (Variable, NTy)>,
    /// Heap locals that currently own a reference.
    held: Set,
    /// Collections a `for...of` iterates, owned until the loop ends.
    pinned: Vec<Value>,
    /// The enclosing `try` statements with a `catch`, innermost last.
    handlers: Vec<Handler>,
    frefs: BTreeMap<FuncId, FuncRef>,
    panics: Vec<(CBlock, i64)>,
    /// Mentions of each local not yet evaluated in the current statement, and what is live after it.
    occ: BTreeMap<String, usize>,
    after: Set,
    cond_depth: usize,
    jumps: Vec<Jump>,
    /// Inside an inlined arrow function with a block body: where `return` goes.
    ret_target: Option<CBlock>,
}

impl FnGen<'_, '_, '_> {
    fn err(&self, span: Span, what: &str) -> String {
        self.g.err(self.m, span, what)
    }

    fn ty(&self, t: &Ty) -> Option<NTy> {
        self.g.nty(&subst_ty(t, &self.subst))
    }

    fn ty_of(&self, e: &Expr) -> R<NTy> {
        self.ty(&e.ty).ok_or_else(|| self.err(e.span, &format!("the type `{}`", e.ty.show())))
    }

    fn res(&self, t: &NTy) -> NTy {
        self.g.resolve(t)
    }

    // ---------- runtime calls ----------

    fn fref(&mut self, id: FuncId) -> FuncRef {
        if let Some(r) = self.frefs.get(&id) {
            return *r;
        }
        let r = self.g.module.declare_func_in_func(id, self.b.func);
        self.frefs.insert(id, r);
        r
    }

    fn rt(&mut self, name: &'static str, args: &[Value]) -> Value {
        let ret = !VOID.contains(&name);
        let id = self.g.rt_fn(name, args.len(), ret);
        let r = self.fref(id);
        let call = self.b.ins().call(r, args);
        match self.b.inst_results(call).first() {
            Some(v) => *v,
            None => self.b.ins().iconst(I64, 0),
        }
    }

    fn dup(&mut self, v: Value) {
        self.rt("marmot_dup", &[v]);
    }

    fn drop_val(&mut self, v: Value) {
        self.rt("marmot_drop", &[v]);
    }

    fn data_addr(&mut self, id: DataId) -> Value {
        let gv = self.g.module.declare_data_in_func(id, self.b.func);
        self.b.ins().symbol_value(I64, gv)
    }

    /// An immortal string for a literal, made on first use.
    fn str_lit(&mut self, s: &str) -> Value {
        let (bytes, slot) = self.g.lit(s);
        let slot_addr = self.data_addr(slot);
        let cur = self.b.ins().load(I64, MemFlagsData::trusted(), slot_addr, 0);
        let (make, done) = (self.b.create_block(), self.b.create_block());
        self.b.append_block_param(done, I64);
        let empty = self.b.ins().icmp_imm_s(IntCC::Equal, cur, 0);
        self.b.ins().brif(empty, make, &[], done, &[cur.into()]);
        self.b.switch_to_block(make);
        self.b.seal_block(make);
        let addr = self.data_addr(bytes);
        let len = self.b.ins().iconst(I64, s.len() as i64);
        let v = self.rt("marmot_str_static", &[addr, len]);
        self.b.ins().store(MemFlagsData::trusted(), v, slot_addr, 0);
        self.b.ins().jump(done, &[v.into()]);
        self.b.switch_to_block(done);
        self.b.seal_block(done);
        self.b.block_params(done)[0]
    }

    /// `module:line:col` of a source position, as an immortal string.
    fn at(&mut self, span: Span) -> Value {
        let f = &self.g.prog.files[self.m];
        let (line, col) = crate::diag::LineIndex::new(&f.src).pos(span.start);
        let text = format!("{}:{line}:{col}", f.id);
        self.str_lit(&text)
    }

    /// (address, length) of read-only bytes.
    fn blob(&mut self, s: &str) -> (Value, Value) {
        let id = self.g.blob(s);
        let addr = self.data_addr(id);
        (addr, self.b.ins().iconst(I64, s.len() as i64))
    }

    // ---------- ownership ----------

    /// Drops every owned local not in `live`.
    fn drop_dead(&mut self, live: &Set) {
        let dead: Vec<String> = self.held.iter().filter(|x| !live.contains(*x)).cloned().collect();
        for x in dead {
            let var = self.vars[&x].0;
            let v = self.b.use_var(var);
            self.drop_val(v);
            self.held.remove(&x);
        }
    }

    fn drop_pinned_from(&mut self, from: usize) {
        for i in from..self.pinned.len() {
            let v = self.pinned[i];
            self.drop_val(v);
        }
    }

    /// A mention of local `x` is evaluated: `true` when it may take the variable's reference.
    fn visit(&mut self, x: &str) -> bool {
        let n = self.occ.get(x).copied().unwrap_or(0);
        let take = self.cond_depth == 0 && n == 1 && !self.after.contains(x) && self.held.contains(x);
        if n > 0 {
            self.occ.insert(x.to_string(), n - 1);
        }
        take
    }

    fn set_ctx(&mut self, exprs: &[&Expr], after: &Set) {
        self.occ.clear();
        for e in exprs {
            count_vars(e, &mut self.occ);
        }
        self.after = after.clone();
    }

    /// A value to read: a local is borrowed, anything else is an owned temporary (`true`).
    fn borrow(&mut self, e: &Expr) -> R<(Value, NTy, bool)> {
        if let ExprKind::Var(x) = &e.kind {
            if let Some((var, t)) = self.vars.get(x).cloned() {
                self.visit(x);
                let v = self.b.use_var(var);
                return Ok((v, t, false));
            }
        }
        let (v, t) = self.expr(e)?;
        let owned = t.heap();
        Ok((v, t, owned))
    }

    fn release(&mut self, v: Value, owned: bool) {
        if owned {
            self.drop_val(v);
        }
    }

    fn is_local(&self, e: &Expr) -> bool {
        matches!(&e.kind, ExprKind::Var(x) if self.vars.contains_key(x))
    }

    /// Owned values of `args`, locals evaluated last (they cannot fail, and a local's last use
    /// can then take its reference after the other arguments have read from it).
    fn owned_args(&mut self, args: &[&Expr]) -> R<Vec<Value>> {
        let mut out: Vec<Option<Value>> = vec![None; args.len()];
        for pass in [false, true] {
            for (i, a) in args.iter().enumerate() {
                if self.is_local(a) == pass {
                    out[i] = Some(self.expr(a)?.0);
                }
            }
        }
        Ok(out.into_iter().flatten().collect())
    }

    /// Calls a runtime function that borrows every argument.
    fn rt_borrowed(&mut self, name: &'static str, args: &[&Expr]) -> R<Value> {
        self.rt_borrowed_with(name, args, &[])
    }

    /// `rt_borrowed` with `extra` values after the arguments.
    fn rt_borrowed_with(&mut self, name: &'static str, args: &[&Expr], extra: &[Value]) -> R<Value> {
        let mut vals = Vec::new();
        let mut temps = Vec::new();
        for a in args {
            let (v, _, owned) = self.borrow(a)?;
            vals.push(v);
            if owned {
                temps.push(v);
            }
        }
        vals.extend_from_slice(extra);
        let r = self.rt(name, &vals);
        for t in temps {
            self.drop_val(t);
        }
        Ok(r)
    }

    // ---------- panics and numbers ----------

    fn panic_if(&mut self, cond: Value, code: i64) {
        let pb = self.b.create_block();
        self.panics.push((pb, code));
        let cont = self.b.create_block();
        self.b.ins().brif(cond, pb, &[], cont, &[]);
        self.b.switch_to_block(cont);
        self.b.seal_block(cont);
    }

    /// An `int` result TS would round (beyond ±2^53 and not a double) stops the program: the
    /// fast check is one add and compare, the runtime decides only beyond 2^53.
    fn exact(&mut self, v: Value) {
        let shifted = self.b.ins().iadd_imm_s(v, 1 << 53);
        let far = self.b.ins().icmp_imm_u(IntCC::UnsignedGreaterThan, shifted, 1 << 54);
        let slow = self.b.create_block();
        let cont = self.b.create_block();
        self.b.ins().brif(far, slow, &[], cont, &[]);
        self.b.switch_to_block(slow);
        self.b.seal_block(slow);
        self.rt("marmot_int_exact", &[v]);
        self.b.ins().jump(cont, &[]);
        self.b.switch_to_block(cont);
        self.b.seal_block(cont);
    }

    fn panic_now(&mut self, code: i64) {
        let c = self.b.ins().iconst(I64, code);
        self.rt("marmot_panic", &[c]);
        self.b.ins().trap(TrapCode::unwrap_user(1));
    }

    fn panic_blocks(&mut self) {
        for (pb, code) in std::mem::take(&mut self.panics) {
            self.b.switch_to_block(pb);
            self.b.seal_block(pb);
            self.panic_now(code);
        }
    }

    fn as_float(&mut self, v: Value) -> Value {
        self.b.ins().bitcast(F64, MemFlagsData::new(), v)
    }

    fn float_bits(&mut self, v: Value) -> Value {
        self.b.ins().bitcast(I64, MemFlagsData::new(), v)
    }

    fn bool_of(&mut self, c: Value) -> Value {
        self.b.ins().uextend(I64, c)
    }

    // ---------- records ----------

    fn load(&mut self, p: Value, word: i32) -> Value {
        self.b.ins().load(I64, MemFlagsData::trusted(), p, word * 8)
    }

    fn alloc_rec(&mut self, layout: &[(String, NTy)], vals: &[Value]) -> Value {
        let (mask, wide) = rec_masks(layout);
        let names: Vec<&str> = layout.iter().map(|(n, _)| n.as_str()).collect();
        let n = self.b.ins().iconst(I64, layout.len() as i64);
        let mk = self.b.ins().iconst(I64, mask);
        let sh = self.b.ins().iconst(I64, shape(&names));
        let p = self.rt("marmot_alloc", &[n, mk, sh]);
        self.store_wide_mask(p, layout.len(), &wide);
        for (i, v) in vals.iter().enumerate() {
            self.b.ins().store(MemFlagsData::trusted(), *v, p, (HEADER + i as i32) * 8);
        }
        p
    }

    /// The mask words after the fields of a record wider than 64 fields (`rec_masks`).
    fn store_wide_mask(&mut self, p: Value, n: usize, wide: &[i64]) {
        for (k, w) in wide.iter().enumerate() {
            let v = self.b.ins().iconst(I64, *w);
            self.b.ins().store(MemFlagsData::trusted(), v, p, (HEADER + (n + k) as i32) * 8);
        }
    }

    /// A new record whose fields are already evaluated. When an owned local record of the same
    /// size dies here (no mention left in this statement, dead after it) and no one else holds
    /// it, its memory is reused: old heap fields are dropped and the header is rewritten.
    fn alloc_or_reuse(&mut self, layout: &[(String, NTy)], vals: &[Value]) -> Value {
        if self.cond_depth > 0 {
            return self.alloc_rec(layout, vals);
        }
        let dying = |g: &Self, x: &String| {
            g.occ.get(x).copied().unwrap_or(0) == 0
                && !g.after.contains(x)
                && matches!(g.res(&g.vars[x].1), NTy::Rec(fs) if fs.len() == layout.len())
        };
        let same = |g: &Self, x: &String| matches!(g.res(&g.vars[x].1), NTy::Rec(fs) if *fs == layout);
        let cands: Vec<String> = self.held.iter().filter(|x| dying(self, x)).cloned().collect();
        let Some(name) = cands.iter().find(|x| same(self, x)).or(cands.first()).cloned() else {
            return self.alloc_rec(layout, vals);
        };
        let NTy::Rec(old_layout) = self.res(&self.vars[&name].1) else { unreachable!() };
        self.held.remove(&name);
        let p = self.b.use_var(self.vars[&name].0);
        let one = self.rt("marmot_unique", &[p]);
        let unique = self.b.ins().icmp_imm_s(IntCC::NotEqual, one, 0);
        let (reuse, fresh, done) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
        self.b.append_block_param(done, I64);
        self.b.ins().brif(unique, reuse, &[], fresh, &[]);
        self.b.switch_to_block(reuse);
        self.b.seal_block(reuse);
        self.rt("marmot_note_reuse", &[]);
        for (i, (_, ft)) in old_layout.iter().enumerate() {
            if ft.heap() {
                let old = self.load(p, HEADER + i as i32);
                self.drop_val(old);
            }
        }
        if *old_layout != layout {
            // same field count, so the same words: rewrite mask and shape
            let (mask, wide) = rec_masks(layout);
            let names: Vec<&str> = layout.iter().map(|(n, _)| n.as_str()).collect();
            let mk = self.b.ins().iconst(I64, mask);
            let sh = self.b.ins().iconst(I64, shape(&names));
            self.b.ins().store(MemFlagsData::trusted(), mk, p, 8);
            self.b.ins().store(MemFlagsData::trusted(), sh, p, 2 * 8);
            self.store_wide_mask(p, layout.len(), &wide);
        }
        for (i, v) in vals.iter().enumerate() {
            self.b.ins().store(MemFlagsData::trusted(), *v, p, (HEADER + i as i32) * 8);
        }
        self.b.ins().jump(done, &[p.into()]);
        self.b.switch_to_block(fresh);
        self.b.seal_block(fresh);
        self.drop_val(p);
        let q = self.alloc_rec(layout, vals);
        self.b.ins().jump(done, &[q.into()]);
        self.b.switch_to_block(done);
        self.b.seal_block(done);
        self.b.block_params(done)[0]
    }

    /// `{ kind: tag, value: v }` / `{ kind: tag }` / `{ error: v, kind: "err" }`.
    fn variant(&mut self, tag: &str, v: Option<(Value, NTy)>) -> Value {
        let k = self.str_lit(tag);
        match v {
            None => self.alloc_rec(&[("kind".into(), NTy::Str)], &[k]),
            Some((v, t)) if tag == "err" => self.alloc_rec(&[("error".into(), t), ("kind".into(), NTy::Str)], &[v, k]),
            Some((v, t)) => self.alloc_rec(&[("kind".into(), NTy::Str), ("value".into(), t)], &[k, v]),
        }
    }

    /// Reads field `f` of a record or union value (borrowed result).
    fn read_field(&mut self, p: Value, t: &NTy, f: &str, span: Span) -> R<Value> {
        match self.res(t) {
            NTy::Rec(fs) => {
                let i =
                    fs.iter().position(|(n, _)| n == f).ok_or_else(|| self.err(span, &format!("the field `{f}`")))?;
                Ok(self.load(p, HEADER + i as i32))
            }
            NTy::Union(vs) => {
                let mut cands: Vec<(i64, usize)> = Vec::new();
                for v in vs.iter() {
                    if let NTy::Rec(fs) = self.res(v) {
                        if let Some(i) = fs.iter().position(|(n, _)| n == f) {
                            let names: Vec<&str> = fs.iter().map(|(n, _)| n.as_str()).collect();
                            cands.push((shape(&names), i));
                        }
                    }
                }
                let Some(&(_, first)) = cands.first() else {
                    return Err(self.err(span, &format!("the field `{f}`")));
                };
                if cands.iter().all(|c| c.1 == first) {
                    return Ok(self.load(p, HEADER + first as i32));
                }
                let sh = self.load(p, 2);
                let mut idx = self.b.ins().iconst(I64, first as i64);
                for (s, i) in cands.iter().skip(1) {
                    let hit = self.b.ins().icmp_imm_s(IntCC::Equal, sh, *s);
                    let iv = self.b.ins().iconst(I64, *i as i64);
                    idx = self.b.ins().select(hit, iv, idx);
                }
                let off = self.b.ins().ishl_imm_s(idx, 3);
                let addr = self.b.ins().iadd(p, off);
                Ok(self.b.ins().load(I64, MemFlagsData::trusted(), addr, HEADER * 8))
            }
            _ => Err(self.err(span, &format!("reading `.{f}`"))),
        }
    }

    /// `true` when a value is the `Option` variant `some` / `Result` variant `ok`.
    fn is_value_variant(&mut self, p: Value) -> Value {
        let sh = self.load(p, 2);
        let c = self.b.ins().icmp_imm_s(IntCC::Equal, sh, shape(&["kind", "value"]));
        self.bool_of(c)
    }

    // ---------- statements ----------

    fn jumps(&self) -> Jumps {
        let mut j = Jumps::default();
        for x in self.jumps.iter().rev() {
            match x {
                Jump::Loop { head, after, .. } => {
                    if j.brk.is_none() {
                        j.brk = Some(after.clone());
                    }
                    if j.cont.is_none() {
                        j.cont = Some(head.clone());
                    }
                }
                Jump::Switch { after, .. } => {
                    if j.brk.is_none() {
                        j.brk = Some(after.clone());
                    }
                }
                Jump::Try { live } => {
                    if j.exc.is_none() {
                        j.exc = Some(live.clone());
                    }
                }
            }
        }
        j
    }

    // ---------- exceptions ----------

    /// An exception is pending: free what this function owns and go to the innermost `catch`,
    /// or return (a value nobody reads) to the caller, which checks again.
    fn unwind(&mut self) {
        let held = self.held.clone();
        match self.handlers.last() {
            Some(h) => {
                let (blk, live, pinned) = (h.block, h.live.clone(), h.pinned);
                self.drop_dead(&live);
                self.drop_pinned_from(pinned);
                self.b.ins().jump(blk, &[]);
            }
            None => {
                self.drop_dead(&Set::new());
                self.drop_pinned_from(0);
                let zero = self.b.ins().iconst(I64, 0);
                self.b.ins().return_(&[zero]);
            }
        }
        self.held = held;
    }

    /// After a call that can throw: unwind when it did.
    fn check_exc(&mut self) {
        let pending = self.rt("marmot_exc_pending", &[]);
        let (unw, cont) = (self.b.create_block(), self.b.create_block());
        self.b.ins().brif(pending, unw, &[], cont, &[]);
        self.b.switch_to_block(unw);
        self.b.seal_block(unw);
        self.unwind();
        self.b.switch_to_block(cont);
        self.b.seal_block(cont);
    }

    /// `try { body } catch (e) { … }` (`finally` was made a `catch` that throws again).
    fn try_stmt(&mut self, body: &Block, c: &crate::ir::CatchClause, after: &Set) -> R<bool> {
        let j = self.jumps();
        let live = super::live::catch_live(c, after, &j);
        let cb = self.b.create_block();
        let mb = self.b.create_block();
        let held0 = self.held.clone();
        self.handlers.push(Handler { block: cb, live: live.clone(), pinned: self.pinned.len() });
        self.jumps.push(Jump::Try { live: live.clone() });
        let body_done = self.block(body, after);
        self.jumps.pop();
        self.handlers.pop();
        let body_done = body_done?;
        if !body_done {
            self.b.ins().jump(mb, &[]);
        }
        // the exception: every throw in the body dropped what is not live here
        self.b.switch_to_block(cb);
        self.b.seal_block(cb);
        self.held = held0.intersection(&live).cloned().collect();
        let v = self.rt("marmot_exc_take", &[]);
        let et = self.ty(&crate::errors::error_ty()).ok_or_else(|| self.err(c.span, "the type Error"))?;
        self.bind(&c.name, v, et, true);
        let lc = live_block(&c.body, after, &self.jumps());
        self.drop_dead(&lc);
        let catch_done = self.block(&c.body, after)?;
        if !catch_done {
            self.b.ins().jump(mb, &[]);
        }
        self.held = held0.intersection(after).cloned().collect();
        self.b.switch_to_block(mb);
        self.b.seal_block(mb);
        let done = body_done && catch_done;
        if done {
            self.b.ins().trap(TrapCode::unwrap_user(1));
        }
        Ok(done)
    }

    /// Compiles a block; `true` when it always ends in `return`/`break`/`continue`.
    fn block(&mut self, stmts: &[Stmt], after: &Set) -> R<bool> {
        let j = self.jumps();
        for (k, s) in stmts.iter().enumerate() {
            let live_after = live_block(&stmts[k + 1..], after, &j);
            if self.stmt(s, &live_after)? {
                return Ok(true);
            }
            self.drop_dead(&live_after);
        }
        Ok(false)
    }

    fn bind(&mut self, name: &str, v: Value, t: NTy, held: bool) {
        let var = self.b.declare_var(I64);
        self.b.def_var(var, v);
        if held && t.heap() {
            self.held.insert(name.to_string());
        }
        self.vars.insert(name.to_string(), (var, t));
    }

    fn stmt(&mut self, s: &Stmt, after: &Set) -> R<bool> {
        let j = self.jumps();
        match &s.kind {
            StmtKind::Let { name, value, .. } => {
                let mut a = after.clone();
                a.remove(name);
                self.set_ctx(&[value], &a);
                let (v, t) = self.expr(value)?;
                self.bind(name, v, t, true);
                Ok(false)
            }
            StmtKind::Assign { name, value, .. } => {
                let mut a = after.clone();
                a.remove(name);
                self.set_ctx(&[value], &a);
                let (v, _) = self.expr(value)?;
                let (var, t) = self.vars.get(name).cloned().ok_or_else(|| self.err(s.span, "this assignment"))?;
                if t.heap() {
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
                let lt = live_block(then, after, &j);
                let le = live_block(els, after, &j);
                let both: Set = lt.union(&le).cloned().collect();
                self.set_ctx(&[cond], &both);
                let (c, _) = self.expr(cond)?;
                let (tb, eb, mb) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
                self.b.ins().brif(c, tb, &[], eb, &[]);
                let held0 = self.held.clone();
                let mut done = true;
                // what the branches that go on own at their end (a variable both set, as
                // `errors::normalize` makes, is owned after the `if`)
                let mut ends: Option<Set> = None;
                for (blk, body, live) in [(tb, then, &lt), (eb, els, &le)] {
                    self.held = held0.clone();
                    self.b.switch_to_block(blk);
                    self.b.seal_block(blk);
                    self.drop_dead(live);
                    if !self.block(body, after)? {
                        self.b.ins().jump(mb, &[]);
                        done = false;
                        ends = Some(match ends {
                            None => self.held.clone(),
                            Some(h) => h.intersection(&self.held).cloned().collect(),
                        });
                    }
                }
                let mut held: Set = held0.intersection(after).cloned().collect();
                held.extend(ends.unwrap_or_default().into_iter().filter(|x| after.contains(x)));
                self.held = held;
                self.b.switch_to_block(mb);
                self.b.seal_block(mb);
                if done {
                    self.b.ins().trap(TrapCode::unwrap_user(1));
                }
                Ok(done)
            }
            StmtKind::ForRange { var, start, end, body } => {
                let head = loop_head(&[var.as_str()], Some(end), body, after, &j);
                self.set_ctx(&[start], &head);
                let (sv, _) = self.expr(start)?;
                let iv = self.b.declare_var(I64);
                self.b.def_var(iv, sv);
                self.vars.insert(var.clone(), (iv, NTy::Int));
                self.drop_dead(&head);
                let lb = live_block(body, &head, &super::live::loop_jumps(after, &head, &j));
                let end_after: Set = lb.union(after).cloned().collect();
                self.run_loop(
                    body,
                    after,
                    &head,
                    &lb,
                    None,
                    &mut |f: &mut Self| {
                        f.set_ctx(&[end], &end_after);
                        let (ev, _) = f.expr(end)?;
                        let i = f.b.use_var(iv);
                        Ok(f.b.ins().icmp(IntCC::SignedLessThan, i, ev))
                    },
                    &mut |f: &mut Self| {
                        let i = f.b.use_var(iv);
                        let next = f.b.ins().iadd_imm_s(i, 1);
                        // past 2^53 TS's `i++` stays put (the loop never ends): stop instead
                        f.exact(next);
                        f.b.def_var(iv, next);
                        Ok(())
                    },
                    &mut |_| Ok(()),
                )?;
                Ok(false)
            }
            StmtKind::ForOf { pat, iter, body } => {
                let names = pat_names(pat);
                let head = loop_head(&names, None, body, after, &j);
                self.set_ctx(&[iter], &head);
                let (it, t) = self.expr(iter)?;
                self.drop_dead(&head);
                let t = self.res(&t);
                let (n, map) = match &t {
                    NTy::Arr(_) => (self.rt("marmot_arr_len", &[it]), false),
                    NTy::Map(..) => (self.rt("marmot_map_len", &[it]), true),
                    _ => return Err(self.err(iter.span, "this for...of")),
                };
                self.pinned.push(it);
                let iv = self.b.declare_var(I64);
                let zero = self.b.ins().iconst(I64, 0);
                self.b.def_var(iv, zero);
                let lb = live_block(body, &head, &super::live::loop_jumps(after, &head, &j));
                let pat = pat.clone();
                self.run_loop(
                    body,
                    after,
                    &head,
                    &lb,
                    Some(it),
                    &mut |f: &mut Self| {
                        let i = f.b.use_var(iv);
                        Ok(f.b.ins().icmp(IntCC::SignedLessThan, i, n))
                    },
                    &mut |f: &mut Self| {
                        let i = f.b.use_var(iv);
                        let next = f.b.ins().iadd_imm_s(i, 1);
                        f.b.def_var(iv, next);
                        Ok(())
                    },
                    &mut |f: &mut Self| {
                        let i = f.b.use_var(iv);
                        match (&pat, &t) {
                            (ForPat::One(x), NTy::Arr(e)) if !map => {
                                let v = f.rt("marmot_arr_get", &[it, i]);
                                f.bind(x, v, (**e).clone(), false);
                            }
                            (ForPat::Pair(k, v), NTy::Map(kt, vt)) => {
                                let kv = f.rt("marmot_map_key", &[it, i]);
                                let vv = f.rt("marmot_map_val", &[it, i]);
                                f.bind(k, kv, (**kt).clone(), false);
                                f.bind(v, vv, (**vt).clone(), false);
                            }
                            _ => return Err(f.err(s.span, "this for...of shape")),
                        }
                        Ok(())
                    },
                )?;
                self.pinned.pop();
                Ok(false)
            }
            StmtKind::While { cond, body, do_while } => {
                // `head`: live at the test; `lb`: live where the body starts
                let head = loop_head(&[], Some(cond), body, after, &j);
                let lb = live_block(body, &head, &super::live::loop_jumps(after, &head, &j));
                let cond_after: Set = lb.union(after).cloned().collect();
                let mut test = |f: &mut Self| -> R<Value> {
                    f.set_ctx(&[cond], &cond_after);
                    Ok(f.expr(cond)?.0)
                };
                if *do_while {
                    self.drop_dead(&lb);
                    self.run_do(body, after, &head, &lb, &mut test)?;
                } else {
                    self.drop_dead(&head);
                    self.run_loop(body, after, &head, &lb, None, &mut test, &mut |_| Ok(()), &mut |_| Ok(()))?;
                }
                Ok(false)
            }
            StmtKind::Switch { on, cases, default } => self.switch(s, on, cases, default.as_ref(), after),
            StmtKind::Return(e) => {
                self.set_ctx(&[e], &Set::new());
                let (v, _) = self.expr(e)?;
                self.drop_dead(&Set::new());
                self.drop_pinned_from(0);
                match self.ret_target {
                    Some(t) => {
                        self.b.ins().jump(t, &[v.into()]);
                    }
                    None => {
                        self.b.ins().return_(&[v]);
                    }
                }
                Ok(true)
            }
            StmtKind::Break | StmtKind::Continue => {
                let brk = matches!(s.kind, StmtKind::Break);
                let target = self.jumps.iter().rev().find_map(|x| match x {
                    Jump::Loop { latch, exit, head, after, pinned } => {
                        Some(if brk { (*exit, after.clone(), Some(*pinned)) } else { (*latch, head.clone(), None) })
                    }
                    Jump::Switch { end, after } if brk => Some((*end, after.clone(), None)),
                    Jump::Switch { .. } | Jump::Try { .. } => None,
                });
                let Some((blk, live, pinned)) = target else {
                    return Err(self.err(s.span, "break or continue outside a loop"));
                };
                self.drop_dead(&live);
                if let Some(p) = pinned {
                    self.drop_pinned_from(p);
                }
                self.b.ins().jump(blk, &[]);
                Ok(true)
            }
            StmtKind::Throw(e) => {
                self.set_ctx(&[e], &Set::new());
                let (v, t) = self.expr(e)?;
                let name = self.read_field(v, &t, "name", e.span)?;
                let message = self.read_field(v, &t, "message", e.span)?;
                self.rt("marmot_throw", &[v, name, message]);
                self.unwind();
                Ok(true)
            }
            StmtKind::Try { body, catch: Some(c), finally: None } => self.try_stmt(body, c, after),
            StmtKind::Try { .. } => Err(self.err(s.span, "a try statement with finally (compiler bug)")),
            StmtKind::Expr(e) => {
                self.set_ctx(&[e], after);
                let (v, t) = self.expr(e)?;
                if t.heap() {
                    self.drop_val(v);
                }
                Ok(false)
            }
        }
    }

    /// A loop: `test` at the head, `elem` at the start of each iteration, `step` at the latch.
    /// `pinned` is the collection a `for...of` owns, dropped when the loop ends.
    #[allow(clippy::too_many_arguments)]
    fn run_loop(
        &mut self,
        body: &[Stmt],
        after: &Set,
        head: &Set,
        lb: &Set,
        pinned: Option<Value>,
        test: &mut dyn FnMut(&mut Self) -> R<Value>,
        step: &mut dyn FnMut(&mut Self) -> R<()>,
        elem: &mut dyn FnMut(&mut Self) -> R<()>,
    ) -> R<()> {
        let (header, body_b, latch, exit_hdr, exit) = (
            self.b.create_block(),
            self.b.create_block(),
            self.b.create_block(),
            self.b.create_block(),
            self.b.create_block(),
        );
        self.b.ins().jump(header, &[]);
        self.b.switch_to_block(header);
        let c = test(self)?;
        self.b.ins().brif(c, body_b, &[], exit_hdr, &[]);
        let held_hdr = self.held.clone();

        self.b.switch_to_block(body_b);
        self.b.seal_block(body_b);
        elem(self)?;
        self.drop_dead(lb);
        let pinned_base = self.pinned.len() - usize::from(pinned.is_some());
        self.jumps.push(Jump::Loop { latch, exit, head: head.clone(), after: after.clone(), pinned: pinned_base });
        let done = self.block(body, head)?;
        self.jumps.pop();
        if !done {
            self.b.ins().jump(latch, &[]);
        }
        self.b.switch_to_block(latch);
        self.b.seal_block(latch);
        step(self)?;
        self.b.ins().jump(header, &[]);
        self.b.seal_block(header);

        self.held = held_hdr.clone();
        self.b.switch_to_block(exit_hdr);
        self.b.seal_block(exit_hdr);
        self.drop_dead(after);
        if let Some(p) = pinned {
            self.drop_val(p);
        }
        self.b.ins().jump(exit, &[]);
        self.b.switch_to_block(exit);
        self.b.seal_block(exit);
        self.held = held_hdr.intersection(after).cloned().collect();
        Ok(())
    }

    /// `do body while (test)`: the body first, the test at the latch (where `continue` goes).
    /// The body is entered from before the loop and from a passed test, both owning exactly
    /// what is live in `lb`.
    fn run_do(
        &mut self,
        body: &[Stmt],
        after: &Set,
        head: &Set,
        lb: &Set,
        test: &mut dyn FnMut(&mut Self) -> R<Value>,
    ) -> R<()> {
        let (body_b, latch, again, exit_hdr, exit) = (
            self.b.create_block(),
            self.b.create_block(),
            self.b.create_block(),
            self.b.create_block(),
            self.b.create_block(),
        );
        self.b.ins().jump(body_b, &[]);
        let held_body = self.held.clone();
        self.b.switch_to_block(body_b);
        self.jumps.push(Jump::Loop {
            latch,
            exit,
            head: head.clone(),
            after: after.clone(),
            pinned: self.pinned.len(),
        });
        let done = self.block(body, head)?;
        self.jumps.pop();
        if !done {
            self.b.ins().jump(latch, &[]);
        }
        self.b.switch_to_block(latch);
        self.b.seal_block(latch);
        let c = test(self)?;
        self.b.ins().brif(c, again, &[], exit_hdr, &[]);
        let held_hdr = self.held.clone();

        self.b.switch_to_block(again);
        self.b.seal_block(again);
        self.drop_dead(lb);
        if self.held != held_body {
            return Err("do…while: owned values differ on the way back (compiler bug)".into());
        }
        self.b.ins().jump(body_b, &[]);
        self.b.seal_block(body_b);

        self.held = held_hdr;
        self.b.switch_to_block(exit_hdr);
        self.b.seal_block(exit_hdr);
        self.drop_dead(after);
        self.b.ins().jump(exit, &[]);
        self.b.switch_to_block(exit);
        self.b.seal_block(exit);
        self.held = self.held.intersection(after).cloned().collect();
        Ok(())
    }

    fn switch(
        &mut self,
        s: &Stmt,
        on: &Expr,
        cases: &[crate::ir::Case],
        default: Option<&Block>,
        after: &Set,
    ) -> R<bool> {
        let j = self.jumps();
        let inner = Jumps { brk: Some(after.clone()), cont: j.cont.clone(), exc: j.exc.clone() };
        let lives: Vec<Set> = cases.iter().map(|c| live_block(&c.body, after, &inner)).collect();
        let ldef = default.map(|d| live_block(d, after, &inner));
        let mut all: Set = lives.iter().flatten().cloned().collect();
        if let Some(l) = &ldef {
            all.extend(l.iter().cloned());
        }
        self.set_ctx(&[on], &all);
        let (v, _, owned) = self.borrow(on)?;
        // Pick the case index, then release the tested value.
        let chosen = self.b.create_block();
        self.b.append_block_param(chosen, I64);
        for (k, c) in cases.iter().enumerate() {
            for (label, _) in &c.labels {
                let l = self.str_lit(label);
                let hit = self.rt("marmot_str_eq", &[v, l]);
                let next = self.b.create_block();
                let kv = self.b.ins().iconst(I64, k as i64);
                self.b.ins().brif(hit, chosen, &[kv.into()], next, &[]);
                self.b.switch_to_block(next);
                self.b.seal_block(next);
            }
        }
        let none = self.b.ins().iconst(I64, -1);
        self.b.ins().jump(chosen, &[none.into()]);
        self.b.switch_to_block(chosen);
        self.b.seal_block(chosen);
        let idx = self.b.block_params(chosen)[0];
        self.release(v, owned);

        let end = self.b.create_block();
        let held0 = self.held.clone();
        let mut done = true;
        let mut bodies: Vec<(Option<i64>, &Block, &Set)> =
            cases.iter().enumerate().map(|(k, c)| (Some(k as i64), &c.body, &lives[k])).collect();
        let empty = Set::new();
        if let Some(d) = default {
            bodies.push((None, d, ldef.as_ref().unwrap_or(&empty)));
        }
        let has_default = default.is_some();
        for (k, body, live) in bodies {
            let blk = self.b.create_block();
            match k {
                Some(k) => {
                    let next = self.b.create_block();
                    let hit = self.b.ins().icmp_imm_s(IntCC::Equal, idx, k);
                    self.b.ins().brif(hit, blk, &[], next, &[]);
                    self.b.switch_to_block(blk);
                    self.b.seal_block(blk);
                    self.case_body(body, live, after, end, &held0, &mut done)?;
                    self.b.switch_to_block(next);
                    self.b.seal_block(next);
                }
                None => {
                    self.b.ins().jump(blk, &[]);
                    self.b.switch_to_block(blk);
                    self.b.seal_block(blk);
                    self.case_body(body, live, after, end, &held0, &mut done)?;
                }
            }
        }
        if !has_default {
            self.panic_now(P_SWITCH);
        }
        let _ = s;
        self.held = held0.intersection(after).cloned().collect();
        self.b.switch_to_block(end);
        self.b.seal_block(end);
        if done {
            self.b.ins().trap(TrapCode::unwrap_user(1));
        }
        Ok(done)
    }

    fn case_body(&mut self, body: &Block, live: &Set, after: &Set, end: CBlock, held0: &Set, done: &mut bool) -> R<()> {
        self.held = held0.clone();
        self.drop_dead(live);
        self.jumps.push(Jump::Switch { end, after: after.clone() });
        let d = self.block(body, after)?;
        self.jumps.pop();
        if !d {
            self.b.ins().jump(end, &[]);
            *done = false;
        }
        Ok(())
    }

    // ---------- expressions ----------

    fn expr(&mut self, e: &Expr) -> R<(Value, NTy)> {
        match &e.kind {
            ExprKind::Int(n) => {
                if self.ty_of(e)? == NTy::Float {
                    return Ok((self.b.ins().iconst(I64, (*n as f64).to_bits() as i64), NTy::Float));
                }
                Ok((self.b.ins().iconst(I64, *n), NTy::Int))
            }
            ExprKind::Float(x) => Ok((self.b.ins().iconst(I64, x.to_bits() as i64), NTy::Float)),
            ExprKind::Bool(x) => Ok((self.b.ins().iconst(I64, i64::from(*x)), NTy::Bool)),
            ExprKind::Str(s) => Ok((self.str_lit(s), NTy::Str)),
            ExprKind::Template { quasis, exprs } => self.template(quasis, exprs),
            ExprKind::Var(x) => {
                if let Some((var, t)) = self.vars.get(x).cloned() {
                    let take = self.visit(x);
                    let v = self.b.use_var(var);
                    if t.heap() {
                        if take {
                            self.held.remove(x);
                        } else {
                            self.dup(v);
                        }
                    }
                    return Ok((v, t));
                }
                let q = self.const_name(x).ok_or_else(|| self.err(e.span, &format!("the name `{x}`")))?;
                let t = self.ty_of(e)?;
                let id = self.g.instance(&q, &[], self.m, e.span)?;
                let r = self.fref(id);
                let call = self.b.ins().call(r, &[]);
                Ok((self.b.inst_results(call)[0], t))
            }
            ExprKind::Field(base, f) => {
                let t = self.ty_of(e)?;
                let (p, bt, owned) = self.borrow(base)?;
                let v = match self.res(&bt) {
                    NTy::Arr(_) if f == "length" => self.rt("marmot_arr_len", &[p]),
                    NTy::Str if f == "length" => self.rt("marmot_str_utf16_len", &[p]),
                    NTy::Map(..) if f == "size" => self.rt("marmot_map_len", &[p]),
                    _ => self.read_field(p, &bt, f, e.span)?,
                };
                if t.heap() {
                    self.dup(v);
                }
                self.release(p, owned);
                Ok((v, t))
            }
            ExprKind::Index(a, i) => {
                let t = self.ty_of(e)?;
                Ok((self.rt_borrowed("marmot_arr_at", &[a, i])?, t))
            }
            ExprKind::Call { name, args, targs } => self.call(e, name, args, targs),
            ExprKind::Method { recv, name, args, .. } => self.method(e, recv, name, args),
            ExprKind::StdCall { name, args, .. } => self.std_call(e, name, args),
            ExprKind::Record(fields) => self.record(e, fields),
            ExprKind::Array(items) => self.array(e, items),
            ExprKind::Binary(op, l, r) => self.binary(e, *op, l, r),
            ExprKind::Unary(op, x) => {
                let (v, t) = self.expr(x)?;
                Ok(match (op, &t) {
                    (UnOp::Neg, NTy::Float) => {
                        let f = self.as_float(v);
                        let n = self.b.ins().fneg(f);
                        (self.float_bits(n), NTy::Float)
                    }
                    (UnOp::Neg, _) => {
                        let min = self.b.ins().icmp_imm_s(IntCC::Equal, v, i64::MIN);
                        self.panic_if(min, P_OVERFLOW);
                        (self.b.ins().ineg(v), NTy::Int)
                    }
                    (UnOp::Not, _) => (self.b.ins().bxor_imm_s(v, 1), NTy::Bool),
                })
            }
            ExprKind::Cond(c, a, b) => {
                let t = self.ty_of(e)?;
                let (cv, _) = self.expr(c)?;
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
            ExprKind::Regex { .. } => Err(self.err(e.span, "a regular expression")),
            ExprKind::Lambda { .. } | ExprKind::FnValue { .. } => {
                Err(self.err(e.span, "an arrow function used as a value"))
            }
            ExprKind::Closure { func, captures, targs } => self.closure(e, func, captures, targs),
            ExprKind::Apply { callee, args } => self.apply(e, callee, args),
        }
    }

    /// A closure: a block `[#code, captured…]` whose code is the trampoline of `func` (its first
    /// parameters are the captured values).
    fn closure(&mut self, e: &Expr, func: &str, captures: &[Expr], targs: &[Ty]) -> R<(Value, NTy)> {
        let t = self.ty_of(e)?;
        let targs: Vec<Ty> = targs.iter().map(|x| subst_ty(x, &self.subst)).collect();
        let id = self.g.instance(func, &targs, self.m, e.span)?;
        let nparams = self.g.fns.get(func).map(|(_, f)| f.params.len()).unwrap_or(0) - captures.len();
        let mut layout = vec![("#code".to_string(), NTy::Int)];
        for (i, c) in captures.iter().enumerate() {
            layout.push((format!("#c{i:04}"), self.ty_of(c)?));
        }
        let heap: Vec<bool> = layout[1..].iter().map(|(_, t)| t.heap()).collect();
        let tramp = self.g.trampoline(id, &heap, nparams)?;
        let refs: Vec<&Expr> = captures.iter().collect();
        let mut vals = self.owned_args(&refs)?;
        let fr = self.fref(tramp);
        let code = self.b.ins().func_addr(I64, fr);
        vals.insert(0, code);
        Ok((self.alloc_rec(&layout, &vals), t))
    }

    /// `f(args)` on a function value: its code with the closure and the arguments.
    fn apply(&mut self, e: &Expr, callee: &Expr, args: &[Expr]) -> R<(Value, NTy)> {
        let t = self.ty_of(e)?;
        let (f, _, owned) = self.borrow(callee)?;
        let refs: Vec<&Expr> = args.iter().collect();
        let mut vals = self.owned_args(&refs)?;
        let code = self.load(f, HEADER);
        vals.insert(0, f);
        let sig = self.g.signature(vals.len());
        let sigref = self.b.import_signature(sig);
        let call = self.b.ins().call_indirect(sigref, code, &vals);
        let r = self.b.inst_results(call)[0];
        self.release(f, owned);
        if self.g.throws.closures {
            self.check_exc();
        }
        Ok((r, t))
    }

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

    fn template(&mut self, quasis: &[String], exprs: &[Expr]) -> R<(Value, NTy)> {
        let sb = self.rt("marmot_sb_new", &[]);
        for (i, q) in quasis.iter().enumerate() {
            if !q.is_empty() {
                let (addr, len) = self.blob(q);
                self.rt("marmot_sb_lit", &[sb, addr, len]);
            }
            if let Some(x) = exprs.get(i) {
                let (v, t, owned) = self.borrow(x)?;
                let f = match self.res(&t) {
                    NTy::Int => "marmot_sb_int",
                    NTy::Float => "marmot_sb_float",
                    NTy::Bool => "marmot_sb_bool",
                    NTy::Str => "marmot_sb_str",
                    NTy::Dec => "marmot_sb_dec",
                    _ => return Err(self.err(x.span, "this template value")),
                };
                self.rt(f, &[sb, v]);
                self.release(v, owned);
            }
        }
        Ok((sb, NTy::Str))
    }

    fn record(&mut self, e: &Expr, fields: &[RecField]) -> R<(Value, NTy)> {
        let t = self.res(&self.ty_of(e)?);
        let mut names: BTreeSet<String> = BTreeSet::new();
        for f in fields {
            match f {
                RecField::Field(n, _) => {
                    names.insert(n.clone());
                }
                RecField::Spread(x) => {
                    if let NTy::Rec(fs) = self.res(&self.ty_of(x)?) {
                        names.extend(fs.iter().map(|(n, _)| n.clone()));
                    }
                }
            }
        }
        let layout: Rc<Vec<(String, NTy)>> = match &t {
            NTy::Rec(fs) => fs.clone(),
            NTy::Union(vs) => vs
                .iter()
                .find_map(|v| match self.res(v) {
                    NTy::Rec(fs) if fs.iter().map(|(n, _)| n).eq(names.iter()) => Some(fs),
                    _ => None,
                })
                .ok_or_else(|| self.err(e.span, "this record"))?,
            _ => return Err(self.err(e.span, "this record")),
        };
        let pos = |n: &str| layout.iter().position(|(f, _)| f == n);
        // (value, source position) per field; a later source position wins.
        let mut slots: Vec<Option<(Value, usize)>> = vec![None; layout.len()];
        let mut deferred: Option<(usize, &Expr)> = None;
        for (k, f) in fields.iter().enumerate() {
            match f {
                RecField::Field(n, x) => {
                    let (v, _) = self.expr(x)?;
                    let i = pos(n).ok_or_else(|| self.err(x.span, "this field"))?;
                    if let Some((old, _)) = slots[i].replace((v, k)) {
                        if layout[i].1.heap() {
                            self.drop_val(old);
                        }
                    }
                }
                RecField::Spread(x) if self.is_local(x) && deferred.is_none() => deferred = Some((k, x)),
                RecField::Spread(x) => {
                    let (p, st, owned) = self.borrow(x)?;
                    let st = self.narrowed(x, st)?;
                    self.spread_into(p, &st, k, &layout, &mut slots, x.span)?;
                    self.release(p, owned);
                }
            }
        }
        let Some((k, x)) = deferred else {
            let vals = self.filled(&slots, e.span)?;
            return Ok((self.alloc_or_reuse(&layout, &vals), t));
        };
        // `{ ...local, f: x }`: when this is the local's last use and no one else holds the
        // record, update it in place.
        let ExprKind::Var(name) = &x.kind else { unreachable!() };
        let (var, st) = self.vars[name].clone();
        let st = self.narrowed(x, st)?;
        let take = self.visit(name);
        let p = self.b.use_var(var);
        let same = matches!(self.res(&st), NTy::Rec(fs) if *fs == *layout);
        if !(take && same) {
            self.spread_into(p, &st, k, &layout, &mut slots, x.span)?;
            if take {
                self.held.remove(name);
                self.drop_val(p);
            }
            let vals = self.filled(&slots, e.span)?;
            return Ok((self.alloc_rec(&layout, &vals), t));
        }
        self.held.remove(name);
        let one = self.rt("marmot_unique", &[p]);
        let unique = self.b.ins().icmp_imm_s(IntCC::NotEqual, one, 0);
        let (reuse, copy, done) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
        self.b.append_block_param(done, I64);
        self.b.ins().brif(unique, reuse, &[], copy, &[]);
        self.b.switch_to_block(reuse);
        self.b.seal_block(reuse);
        self.rt("marmot_note_reuse", &[]);
        for (i, slot) in slots.iter().enumerate() {
            if let Some((v, pos)) = slot {
                if *pos > k {
                    if layout[i].1.heap() {
                        let old = self.load(p, HEADER + i as i32);
                        self.drop_val(old);
                    }
                    self.b.ins().store(MemFlagsData::trusted(), *v, p, (HEADER + i as i32) * 8);
                }
            }
        }
        self.b.ins().jump(done, &[p.into()]);
        self.b.switch_to_block(copy);
        self.b.seal_block(copy);
        let mut copy_slots = slots.clone();
        self.spread_into(p, &st, k, &layout, &mut copy_slots, x.span)?;
        self.drop_val(p);
        let vals = self.filled(&copy_slots, e.span)?;
        let fresh = self.alloc_rec(&layout, &vals);
        self.b.ins().jump(done, &[fresh.into()]);
        self.b.switch_to_block(done);
        self.b.seal_block(done);
        Ok((self.b.block_params(done)[0], t))
    }

    /// The record type of spread source `x`: a union variable narrowed (`if (s.kind === …)`,
    /// `switch`) is the variant the checker narrowed it to, laid out as that record.
    fn narrowed(&self, x: &Expr, declared: NTy) -> R<NTy> {
        if matches!(self.res(&declared), NTy::Rec(_)) {
            return Ok(declared);
        }
        let t = self.ty_of(x)?;
        Ok(if matches!(self.res(&t), NTy::Rec(_)) { t } else { declared })
    }

    /// Copies (dup) the fields of record `p` into slots not set by a later source position.
    fn spread_into(
        &mut self,
        p: Value,
        st: &NTy,
        k: usize,
        layout: &[(String, NTy)],
        slots: &mut [Option<(Value, usize)>],
        span: Span,
    ) -> R<()> {
        let NTy::Rec(sf) = self.res(st) else {
            return Err(self.err(span, "this spread"));
        };
        for (j, (n, ft)) in sf.iter().enumerate() {
            let Some(i) = layout.iter().position(|(f, _)| f == n) else { continue };
            if matches!(slots[i], Some((_, pos)) if pos > k) {
                continue;
            }
            let v = self.load(p, HEADER + j as i32);
            if ft.heap() {
                self.dup(v);
            }
            if let Some((old, _)) = slots[i].replace((v, k)) {
                if layout[i].1.heap() {
                    self.drop_val(old);
                }
            }
        }
        Ok(())
    }

    fn filled(&self, slots: &[Option<(Value, usize)>], span: Span) -> R<Vec<Value>> {
        slots.iter().map(|s| s.map(|x| x.0).ok_or_else(|| self.err(span, "a missing field"))).collect()
    }

    fn array(&mut self, e: &Expr, items: &[ArrElem]) -> R<(Value, NTy)> {
        let t = self.res(&self.ty_of(e)?);
        let NTy::Arr(et) = &t else {
            return Err(self.err(e.span, "this array"));
        };
        let heap = self.b.ins().iconst(I64, i64::from(et.heap()));
        let (mut base, rest) = match items.first() {
            Some(ArrElem::Spread(x)) => (self.expr(x)?.0, &items[1..]),
            _ => (self.rt("marmot_arr_new", &[heap]), items),
        };
        for it in rest {
            match it {
                ArrElem::Item(x) => {
                    let (v, _) = self.expr(x)?;
                    base = self.rt("marmot_arr_push", &[base, v]);
                }
                ArrElem::Spread(x) => {
                    let (p, _, owned) = self.borrow(x)?;
                    base = self.rt("marmot_arr_extend", &[base, p]);
                    self.release(p, owned);
                }
            }
        }
        Ok((base, t))
    }

    fn binary(&mut self, e: &Expr, op: BinOp, l: &Expr, r: &Expr) -> R<(Value, NTy)> {
        if matches!(op, BinOp::And | BinOp::Or) {
            let (a, _) = self.expr(l)?;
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
            let (b, _) = self.expr(r)?;
            self.cond_depth -= 1;
            self.b.ins().jump(mb, &[b.into()]);
            self.b.switch_to_block(mb);
            self.b.seal_block(mb);
            return Ok((self.b.block_params(mb)[0], NTy::Bool));
        }
        let lt = self.res(&self.ty_of(l)?);
        if lt == NTy::Str {
            let v = match op {
                BinOp::Eq | BinOp::Ne => {
                    let eq = self.rt_borrowed("marmot_str_eq", &[l, r])?;
                    if op == BinOp::Ne {
                        self.b.ins().bxor_imm_s(eq, 1)
                    } else {
                        eq
                    }
                }
                BinOp::Add => return Ok((self.rt_borrowed("marmot_str_concat", &[l, r])?, NTy::Str)),
                _ => return Err(self.err(e.span, "this string operation")),
            };
            return Ok((v, NTy::Bool));
        }
        let (a, _) = self.expr(l)?;
        let (b, _) = self.expr(r)?;
        if lt == NTy::Float {
            let (x, y) = (self.as_float(a), self.as_float(b));
            let cc = match op {
                BinOp::Lt => Some(FloatCC::LessThan),
                BinOp::Le => Some(FloatCC::LessThanOrEqual),
                BinOp::Gt => Some(FloatCC::GreaterThan),
                BinOp::Ge => Some(FloatCC::GreaterThanOrEqual),
                BinOp::Eq => Some(FloatCC::Equal),
                BinOp::Ne => Some(FloatCC::NotEqual),
                _ => None,
            };
            if let Some(cc) = cc {
                let c = self.b.ins().fcmp(cc, x, y);
                return Ok((self.bool_of(c), NTy::Bool));
            }
            let v = match op {
                BinOp::Add => self.b.ins().fadd(x, y),
                BinOp::Sub => self.b.ins().fsub(x, y),
                BinOp::Mul => self.b.ins().fmul(x, y),
                BinOp::Div => self.b.ins().fdiv(x, y),
                BinOp::Rem => return Ok((self.rt("marmot_fmod", &[a, b]), NTy::Float)),
                _ => return Err(self.err(e.span, "this float operation")),
            };
            return Ok((self.float_bits(v), NTy::Float));
        }
        if !matches!(lt, NTy::Int | NTy::Bool) {
            return Err(self.err(e.span, "this operation"));
        }
        let cc = match op {
            BinOp::Lt => Some(IntCC::SignedLessThan),
            BinOp::Le => Some(IntCC::SignedLessThanOrEqual),
            BinOp::Gt => Some(IntCC::SignedGreaterThan),
            BinOp::Ge => Some(IntCC::SignedGreaterThanOrEqual),
            BinOp::Eq => Some(IntCC::Equal),
            BinOp::Ne => Some(IntCC::NotEqual),
            _ => None,
        };
        if let Some(cc) = cc {
            let c = self.b.ins().icmp(cc, a, b);
            return Ok((self.bool_of(c), NTy::Bool));
        }
        let v = match op {
            BinOp::Add => {
                let (v, of) = self.b.ins().sadd_overflow(a, b);
                self.panic_if(of, P_OVERFLOW);
                self.exact(v);
                v
            }
            BinOp::Sub => {
                let (v, of) = self.b.ins().ssub_overflow(a, b);
                self.panic_if(of, P_OVERFLOW);
                self.exact(v);
                v
            }
            BinOp::Mul => {
                let (v, of) = self.b.ins().smul_overflow(a, b);
                self.panic_if(of, P_OVERFLOW);
                self.exact(v);
                v
            }
            BinOp::Rem => {
                let zero = self.b.ins().icmp_imm_s(IntCC::Equal, b, 0);
                self.panic_if(zero, P_REM0);
                // `x % -1` is 0 (the machine instruction faults on i64::MIN % -1)
                let minus1 = self.b.ins().icmp_imm_s(IntCC::Equal, b, -1);
                let one = self.b.ins().iconst(I64, 1);
                let d = self.b.ins().select(minus1, one, b);
                let r = self.b.ins().srem(a, d);
                let zero = self.b.ins().iconst(I64, 0);
                self.b.ins().select(minus1, zero, r)
            }
            _ => return Err(self.err(e.span, "this operation")),
        };
        Ok((v, NTy::Int))
    }

    // ---------- calls ----------

    fn call(&mut self, e: &Expr, name: &str, args: &[Expr], targs: &[Ty]) -> R<(Value, NTy)> {
        let t = self.ty_of(e);
        if self.g.fns.contains_key(name) {
            let targs: Vec<Ty> = targs.iter().map(|x| subst_ty(x, &self.subst)).collect();
            let id = self.g.instance(name, &targs, self.m, e.span)?;
            let refs: Vec<&Expr> = args.iter().collect();
            let vals = self.owned_args(&refs)?;
            let r = self.fref(id);
            let call = self.b.ins().call(r, &vals);
            let v = self.b.inst_results(call)[0];
            if self.g.throws.fns.contains(name) {
                self.check_exc();
            }
            return Ok((v, t?));
        }
        let int = |f: &mut Self, x: &Expr| -> R<Value> { Ok(f.expr(x)?.0) };
        match (name, args) {
            ("intDiv", [a, b]) => {
                let (a, b) = (int(self, a)?, int(self, b)?);
                let zero = self.b.ins().icmp_imm_s(IntCC::Equal, b, 0);
                self.panic_if(zero, P_DIV0);
                // i64::MIN / -1 does not fit
                let minus1 = self.b.ins().icmp_imm_s(IntCC::Equal, b, -1);
                let min = self.b.ins().icmp_imm_s(IntCC::Equal, a, i64::MIN);
                let both = self.b.ins().band(minus1, min);
                self.panic_if(both, P_OVERFLOW);
                // TS's `Math.trunc(a / b)` in doubles (every int is an exact double): above 2^53
                // the double quotient can round to the next integer, which the integer one would not
                let (fa, fb) = (self.b.ins().fcvt_from_sint(F64, a), self.b.ins().fcvt_from_sint(F64, b));
                let fq = self.b.ins().fdiv(fa, fb);
                let t = self.b.ins().trunc(fq);
                let q = self.b.ins().fcvt_to_sint_sat(I64, t);
                Ok((q, NTy::Int))
            }
            ("some" | "ok", [x]) | ("err", [x]) => {
                let (v, vt) = self.expr(x)?;
                Ok((self.variant(name, Some((v, vt))), t?))
            }
            ("none", []) => Ok((self.variant("none", None), t?)),
            ("unwrapOr", [o, d]) => {
                let t = t?;
                let (p, _, owned) = self.borrow(o)?;
                let (dv, _) = self.expr(d)?;
                let is_some = self.is_value_variant(p);
                let (sb, nb, mb) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
                self.b.append_block_param(mb, I64);
                self.b.ins().brif(is_some, sb, &[], nb, &[]);
                self.b.switch_to_block(sb);
                self.b.seal_block(sb);
                let v = self.load(p, HEADER + 1);
                if t.heap() {
                    self.dup(v);
                    self.drop_val(dv);
                }
                self.b.ins().jump(mb, &[v.into()]);
                self.b.switch_to_block(nb);
                self.b.seal_block(nb);
                self.b.ins().jump(mb, &[dv.into()]);
                self.b.switch_to_block(mb);
                self.b.seal_block(mb);
                let v = self.b.block_params(mb)[0];
                self.release(p, owned);
                Ok((v, t))
            }
            ("equals", [a, b]) => {
                let bt = self.ty_of(b)?;
                let d = self.g.desc(&bt);
                let (x, _, ox) = self.borrow(a)?;
                let (y, _, oy) = self.borrow(b)?;
                let (addr, len) = self.blob(&d);
                let r = self.rt("marmot_equals", &[x, y, addr, len]);
                self.release(x, ox);
                self.release(y, oy);
                Ok((r, NTy::Bool))
            }
            ("assertEqual", [a, b]) => {
                let bt = self.ty_of(b)?;
                let d = self.g.desc(&bt);
                let at = self.at(e.span);
                let (x, _, ox) = self.borrow(a)?;
                let (y, _, oy) = self.borrow(b)?;
                let (addr, len) = self.blob(&d);
                let r = self.rt("marmot_assert_equal", &[x, y, addr, len, at]);
                self.release(x, ox);
                self.release(y, oy);
                Ok((r, t?))
            }
            ("assertTrue", [c]) => {
                let at = self.at(e.span);
                let v = int(self, c)?;
                Ok((self.rt("marmot_assert_true", &[v, at]), t?))
            }
            // a termination measure for the checker: nothing at run time (its argument is pure)
            ("decreases", [_]) => Ok((self.b.ins().iconst(I64, 0), t?)),
            ("range", [a, b]) => {
                let (a, b) = (int(self, a)?, int(self, b)?);
                Ok((self.rt("marmot_range", &[a, b]), t?))
            }
            ("toInt", [s]) => Ok((self.rt_borrowed("marmot_to_int", &[s])?, t?)),
            ("table", [n]) => Ok((self.rt_borrowed("marmot_table", &[n])?, NTy::Str)),
            ("toFloat", [x]) => {
                let v = int(self, x)?;
                let f = self.b.ins().fcvt_from_sint(F64, v);
                Ok((self.float_bits(f), NTy::Float))
            }
            ("floatToInt", [x]) => {
                let v = int(self, x)?;
                Ok((self.rt("marmot_float_to_int", &[v]), t?))
            }
            _ => Err(self.err(e.span, &format!("the standard function `{name}`"))),
        }
    }

    /// `workers.start(handler, …)` → the worker's number; `postMessage(w, msg)` copies `msg`
    /// to the worker; `receive(w)` waits for the next answer (`Result<Out, string>`).
    fn workers(&mut self, e: &Expr, name: &str, args: &[Expr]) -> R<(Value, NTy)> {
        let heap_of = |f: &Self, t: &Ty| -> R<bool> {
            Ok(f.ty(&subst_ty(t, &f.subst)).ok_or_else(|| f.err(e.span, "this worker message type"))?.heap())
        };
        match (name, args) {
            ("start", [Expr { kind: ExprKind::Var(q), .. }, ..]) => {
                let Some(&(_, f)) = self.g.fns.get(q.as_str()) else {
                    return Err(self.err(e.span, "this worker function"));
                };
                let (nparams, ret) = (f.params.len(), f.ret.clone());
                let handler = self.g.instance(q, &[], self.m, e.span)?;
                let wrapper = self.g.worker_wrapper(handler, nparams)?;
                let r = self.fref(wrapper);
                let addr = self.b.ins().func_addr(I64, r);
                let h = i64::from(heap_of(self, &ret)?);
                let out_heap = self.b.ins().iconst(I64, h);
                Ok((self.rt("marmot_worker_start", &[addr, out_heap]), NTy::Int))
            }
            ("postMessage", [w, msg]) => {
                let h = i64::from(heap_of(self, &msg.ty)?);
                let heap = self.b.ins().iconst(I64, h);
                let (wv, _, _) = self.borrow(w)?;
                let (mv, _, owned) = self.borrow(msg)?;
                let r = self.rt("marmot_worker_post", &[wv, mv, heap]);
                self.release(mv, owned);
                Ok((r, NTy::Int))
            }
            ("receive", [w]) => {
                let Ty::Worker(_, out) = subst_ty(&w.ty, &self.subst) else {
                    return Err(self.err(e.span, "this worker type"));
                };
                let h = i64::from(heap_of(self, &out)?);
                let heap = self.b.ins().iconst(I64, h);
                let (wv, _, _) = self.borrow(w)?;
                Ok((self.rt("marmot_worker_receive", &[wv, heap]), self.ty_of(e)?))
            }
            _ => Err(self.err(e.span, &format!("the method `workers.{name}`"))),
        }
    }

    fn method(&mut self, e: &Expr, recv: &Expr, name: &str, args: &[Expr]) -> R<(Value, NTy)> {
        // Regular expressions are literals where they are used: the pattern travels as bytes.
        if let (ExprKind::Regex { pattern }, "test", [x]) = (&recv.kind, name, args) {
            let (addr, len) = self.blob(pattern);
            let mut vals = vec![addr, len];
            let (v, _, owned) = self.borrow(x)?;
            vals.push(v);
            let r = self.rt("marmot_re_test", &vals);
            self.release(v, owned);
            return Ok((r, NTy::Bool));
        }
        if let ("split", [Expr { kind: ExprKind::Regex { pattern }, .. }]) = (name, args) {
            let (addr, len) = self.blob(pattern);
            let r = self.rt_borrowed_with("marmot_re_split", &[recv], &[addr, len])?;
            return Ok((r, self.ty_of(e)?));
        }
        let t = self.ty_of(e);
        let rt = self.res(&self.ty_of(recv)?);
        if rt == NTy::Cap(Cap::Workers) {
            return self.workers(e, name, args);
        }
        let all: Vec<&Expr> = std::iter::once(recv).chain(args.iter()).collect();
        if let (NTy::Arr(_), "slice", [_]) = (&rt, name, args) {
            // `xs.slice(start)`: to the end
            let end = self.b.ins().iconst(I64, i64::MAX);
            return Ok((self.rt_borrowed_with("marmot_arr_slice", &all, &[end])?, t?));
        }
        // TS methods with optional arguments: the runtime function takes them all
        let fill: Option<(&'static str, Vec<Value>)> = match (&rt, name, args.len()) {
            (NTy::Str, "slice", n) | (NTy::Str, "substring", n) => {
                let f = if name == "slice" { "marmot_str_slice16" } else { "marmot_str_substring" };
                Some((f, if n == 1 { vec![self.b.ins().iconst(I64, i64::MAX)] } else { Vec::new() }))
            }
            (NTy::Str, "padStart" | "padEnd", n) => {
                let mut extra = if n == 1 { vec![self.str_lit(" ")] } else { Vec::new() };
                extra.push(self.b.ins().iconst(I64, i64::from(name == "padStart")));
                Some(("marmot_str_pad", extra))
            }
            (NTy::Arr(_), "join", 0) => Some(("marmot_arr_join", vec![self.str_lit(",")])),
            (NTy::Int, "toString", 1) => Some(("marmot_int_to_radix", Vec::new())),
            (NTy::Float, "toString", 1) => Some(("marmot_float_to_radix", Vec::new())),
            (NTy::Float, "toPrecision" | "toExponential", n) => {
                let f = if name == "toPrecision" { "marmot_float_to_precision" } else { "marmot_float_to_exponential" };
                Some((f, if n == 0 { vec![self.b.ins().iconst(I64, -1)] } else { Vec::new() }))
            }
            // the position arguments (`s.indexOf(t, from)`): 0 left out, the end for `endsWith`/`lastIndexOf`
            (NTy::Str, "startsWith" | "includes" | "indexOf", 1) => {
                let f = match name {
                    "startsWith" => "marmot_str_starts",
                    "includes" => "marmot_str_includes",
                    _ => "marmot_str_index_of",
                };
                Some((f, vec![self.b.ins().iconst(I64, 0)]))
            }
            (NTy::Str, "endsWith" | "lastIndexOf", 1) => {
                let f = if name == "endsWith" { "marmot_str_ends" } else { "marmot_str_last_index_of" };
                Some((f, vec![self.b.ins().iconst(I64, i64::MAX)]))
            }
            _ => None,
        };
        if let Some((f, extra)) = fill {
            return Ok((self.rt_borrowed_with(f, &all, &extra)?, t?));
        }
        if let (NTy::Str, "concat") = (&rt, name) {
            let mut acc = self.rt_borrowed("marmot_str_same", &[recv])?;
            for a in args {
                let (v, _, o) = self.borrow(a)?;
                let next = self.rt("marmot_str_concat", &[acc, v]);
                self.drop_val(acc);
                self.release(v, o);
                acc = next;
            }
            return Ok((acc, NTy::Str));
        }
        let simple = |n: &'static str| Some(n);
        let f = match (&rt, name) {
            (NTy::Str, "trim") => simple("marmot_str_trim"),
            (NTy::Str, "toLowerCase") => simple("marmot_str_lower"),
            (NTy::Str, "toUpperCase") => simple("marmot_str_upper"),
            (NTy::Str, "startsWith") => simple("marmot_str_starts"),
            (NTy::Str, "endsWith") => simple("marmot_str_ends"),
            (NTy::Str, "includes") => simple("marmot_str_includes"),
            (NTy::Str, "replaceAll") => simple("marmot_str_replace_all"),
            (NTy::Str, "replace") => simple("marmot_str_replace"),
            (NTy::Str, "at") => simple("marmot_str_at"),
            (NTy::Str, "charAt") => simple("marmot_str_char_at"),
            (NTy::Str, "codePointAt") => simple("marmot_str_code_point_at"),
            (NTy::Str, "indexOf") => simple("marmot_str_index_of"),
            (NTy::Str, "lastIndexOf") => simple("marmot_str_last_index_of"),
            (NTy::Str, "repeat") => simple("marmot_str_repeat"),
            (NTy::Str, "trimStart") => simple("marmot_str_trim_start"),
            (NTy::Str, "trimEnd") => simple("marmot_str_trim_end"),
            (NTy::Str, "toString") => simple("marmot_str_same"),
            (NTy::Int, "toString") => simple("marmot_str_from_int"),
            (NTy::Float, "toString") => simple("marmot_str_from_float"),
            (NTy::Float, "toFixed") => simple("marmot_float_to_fixed"),
            (NTy::Str, "split") if args.first().is_some_and(|a| !matches!(a.ty, Ty::Regex)) => {
                simple("marmot_str_split")
            }
            (NTy::Arr(_), "join") => simple("marmot_arr_join"),
            (NTy::Arr(_), "slice") => simple("marmot_arr_slice"),
            (NTy::Map(..), "get") => simple("marmot_map_get"),
            (NTy::Map(..), "has") => simple("marmot_map_has"),
            (NTy::Cap(Cap::Fs), "readText") => simple("marmot_fs_read"),
            (NTy::Cap(Cap::Fs), "writeText") => simple("marmot_fs_write"),
            (NTy::Cap(Cap::Fs), "listFiles") => simple("marmot_fs_list"),
            (NTy::Cap(Cap::Clock), "nowMs") => simple("marmot_clock_now"),
            (NTy::Cap(Cap::Log), "info") => simple("marmot_log_info"),
            (NTy::Cap(Cap::Log), "warn") => simple("marmot_log_warn"),
            (NTy::Cap(Cap::Log), "error") => simple("marmot_log_error"),
            (NTy::Cap(Cap::Rand), "uuid") => simple("marmot_rand_uuid"),
            (NTy::Cap(Cap::Rand), "uuidV7") => simple("marmot_rand_uuid_v7"),
            (NTy::Cap(Cap::Net), "get") => simple("marmot_net_get"),
            (NTy::Cap(Cap::Db), "get" | "all" | "insert" | "update" | "delete" | "findBy") => {
                // The row type's description goes along, to write and read rows as JSON.
                let Some(Ty::Table(row)) = args.first().map(|a| subst_ty(&a.ty, &self.subst)) else {
                    return Err(self.err(e.span, &format!("the method `.{name}`")));
                };
                let rt_row = self.ty(&row).ok_or_else(|| self.err(e.span, "this table's row type"))?;
                let d = self.g.desc(&rt_row);
                let (addr, len) = self.blob(&d);
                let f = match name {
                    "get" => "marmot_db_get",
                    "all" => "marmot_db_all",
                    "insert" => "marmot_db_insert",
                    "delete" => "marmot_db_delete",
                    "findBy" => "marmot_db_find_by",
                    _ => "marmot_db_update",
                };
                let mut extra = vec![addr, len];
                if name == "findBy" {
                    // how to bind the value: 0 int, 1 float, 2 boolean, 3 string
                    let vt = args.get(2).map(|a| self.ty_of(a)).transpose()?;
                    let kind = match vt.map(|t| self.res(&t)) {
                        Some(NTy::Int) => 0,
                        Some(NTy::Float) => 1,
                        Some(NTy::Bool) => 2,
                        _ => 3,
                    };
                    extra.insert(0, self.b.ins().iconst(I64, kind));
                }
                let r = self.rt_borrowed_with(f, &all, &extra)?;
                return Ok((r, t?));
            }
            _ => None,
        };
        if let Some(f) = f {
            let t = t?;
            return Ok((self.rt_borrowed(f, &all)?, t));
        }
        let NTy::Arr(et) = &rt else {
            return Err(self.err(e.span, &format!("the method `.{name}`")));
        };
        let et = (**et).clone();
        match (name, args) {
            ("includes", [x, ..]) => {
                let kind = match self.res(&et) {
                    NTy::Float => 1,
                    NTy::Str => 2,
                    NTy::Int | NTy::Bool => 0,
                    _ => return Err(self.err(e.span, "this includes")),
                };
                let (a, _, oa) = self.borrow(recv)?;
                let (v, _, ov) = self.borrow(x)?;
                let k = self.b.ins().iconst(I64, kind);
                let from = match args.get(1) {
                    Some(f) => self.expr(f)?.0,
                    None => self.b.ins().iconst(I64, 0),
                };
                let r = self.rt("marmot_arr_includes", &[a, v, k, from]);
                self.release(a, oa);
                self.release(v, ov);
                Ok((r, NTy::Bool))
            }
            ("indexOf" | "lastIndexOf", [x, ..]) => {
                let kind = match self.res(&et) {
                    NTy::Float => 1,
                    NTy::Str => 2,
                    NTy::Int | NTy::Bool => 0,
                    _ => return Err(self.err(e.span, "this indexOf")),
                };
                let (a, _, oa) = self.borrow(recv)?;
                let (v, _, ov) = self.borrow(x)?;
                let k = self.b.ins().iconst(I64, kind);
                let last = self.b.ins().iconst(I64, i64::from(name == "lastIndexOf"));
                let from = match args.get(1) {
                    Some(f) => self.expr(f)?.0,
                    None => self.b.ins().iconst(I64, if name == "lastIndexOf" { i64::MAX } else { 0 }),
                };
                let r = self.rt("marmot_arr_index_of", &[a, v, k, last, from]);
                self.release(a, oa);
                self.release(v, ov);
                Ok((r, NTy::Int))
            }
            ("at", [_]) => Ok((self.rt_borrowed("marmot_arr_at_js", &all)?, self.ty_of(e)?)),
            ("toReversed", []) => Ok((self.rt_borrowed("marmot_arr_reversed", &all)?, self.ty_of(e)?)),
            ("with", [_, _]) => Ok((self.rt_borrowed("marmot_arr_with", &all)?, self.ty_of(e)?)),
            ("toSorted", []) => Ok((self.rt_borrowed("marmot_arr_sorted_str", &all)?, self.ty_of(e)?)),
            ("flat", []) => {
                let NTy::Arr(inner) = self.res(&et) else {
                    return Err(self.err(e.span, "this flat"));
                };
                let h = self.b.ins().iconst(I64, i64::from(inner.heap()));
                Ok((self.rt_borrowed_with("marmot_arr_flat", &all, &[h])?, self.ty_of(e)?))
            }
            ("concat", _) => {
                let mut acc = self.rt_borrowed("marmot_arr_copy", &[recv])?;
                for a in args {
                    let (v, _, o) = self.borrow(a)?;
                    acc = self.rt("marmot_arr_extend", &[acc, v]);
                    self.release(v, o);
                }
                Ok((acc, self.ty_of(e)?))
            }
            ("toSpliced", [start, rest @ ..]) => {
                let t = self.ty_of(e)?;
                let del = match rest.first() {
                    Some(d) => self.expr(d)?.0,
                    None => self.b.ins().iconst(I64, i64::MAX),
                };
                let h = self.b.ins().iconst(I64, i64::from(et.heap()));
                let mut items = self.rt("marmot_arr_new", &[h]);
                for x in rest.iter().skip(1) {
                    let (v, _) = self.expr(x)?;
                    items = self.rt("marmot_arr_push", &[items, v]);
                }
                let st = self.expr(start)?.0;
                let (a, _, oa) = self.borrow(recv)?;
                let r = self.rt("marmot_arr_spliced", &[a, st, del, items]);
                self.release(a, oa);
                self.drop_val(items);
                Ok((r, t))
            }
            ("find" | "findLast" | "findIndex" | "findLastIndex", [lam]) => self.find(e, name, recv, &et, lam),
            ("reduce" | "reduceRight", [lam, init]) => self.reduce(e, name == "reduceRight", recv, &et, lam, init),
            ("flatMap", [lam]) => self.flat_map(e, recv, &et, lam),
            ("map" | "filter", [lam]) => self.list_map(e, name == "map", recv, &et, lam, true),
            ("some" | "every", [lam]) => self.some_every(recv, &et, lam, name == "some"),
            ("toSorted", [_]) => {
                // V8's TimSort in the runtime, calling the compare function value
                let r = self.rt_borrowed("marmot_arr_sort_fn", &all)?;
                if self.g.throws.closures {
                    self.check_exc();
                }
                Ok((r, self.ty_of(e)?))
            }
            _ => Err(self.err(e.span, &format!("the method `.{name}`"))),
        }
    }

    fn std_call(&mut self, e: &Expr, name: &str, args: &[Expr]) -> R<(Value, NTy)> {
        let t = self.ty_of(e)?;
        // a variable every branch of the next `if` sets (errors::normalize): an immortal
        // placeholder, so dropping it is nothing
        if name == crate::errors::UNINIT {
            return Ok((self.str_lit(""), t));
        }
        if let (crate::syntax::INSTANCEOF, [x], ExprKind::StdCall { targs, .. }) = (name, args, &e.kind) {
            let ids = crate::errors::class_ids(&targs[0], &|n| self.g.aliases.get(n).map(|a| a.1.clone()));
            let (p, xt, owned) = self.borrow(x)?;
            let cls = self.read_field(p, &xt, crate::errors::CLASS_FIELD, x.span)?;
            let mut hit = self.b.ins().iconst(I64, 0);
            for id in ids {
                let lit = self.str_lit(&id);
                let eq = self.rt("marmot_str_eq", &[cls, lit]);
                hit = self.b.ins().bor(hit, eq);
            }
            self.release(p, owned);
            return Ok((hit, t));
        }
        if let ("#nil.text", [x, flag]) = (name, args) {
            // `${x}` of a value that may be missing: the value, or `undefined` / `null`
            let missing = if matches!(flag.kind, ExprKind::Bool(true)) { "null" } else { "undefined" };
            let (p, xt, owned) = self.borrow(x)?;
            let inner = match self.res(&xt) {
                NTy::Union(vs) => vs.iter().find_map(|v| match self.res(v) {
                    NTy::Rec(fs) => fs.iter().find(|(n, _)| n == "value").map(|(_, t)| t.clone()),
                    _ => None,
                }),
                _ => None,
            };
            let f = match inner.map(|i| self.res(&i)) {
                Some(NTy::Int) => "marmot_sb_int",
                Some(NTy::Float) => "marmot_sb_float",
                Some(NTy::Bool) => "marmot_sb_bool",
                Some(NTy::Str) => "marmot_sb_str",
                Some(NTy::Dec) => "marmot_sb_dec",
                _ => return Err(self.err(x.span, "this template value")),
            };
            let sb = self.rt("marmot_sb_new", &[]);
            let is_some = self.is_value_variant(p);
            let (some_b, none_b, join) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
            self.b.ins().brif(is_some, some_b, &[], none_b, &[]);
            self.b.switch_to_block(some_b);
            self.b.seal_block(some_b);
            let v = self.load(p, HEADER + 1);
            self.rt(f, &[sb, v]);
            self.b.ins().jump(join, &[]);
            self.b.switch_to_block(none_b);
            self.b.seal_block(none_b);
            let (addr, len) = self.blob(missing);
            self.rt("marmot_sb_lit", &[sb, addr, len]);
            self.b.ins().jump(join, &[]);
            self.b.switch_to_block(join);
            self.b.seal_block(join);
            self.release(p, owned);
            return Ok((sb, t));
        }
        if let (crate::cells::CELL_SET, [cell, v]) = (name, args) {
            // a captured variable's cell (`cells`): written in place, shared by its holders
            let (nv, vt) = self.expr(v)?;
            let (p, _, owned) = self.borrow(cell)?;
            let old = self.load(p, HEADER);
            self.b.ins().store(MemFlagsData::trusted(), nv, p, HEADER * 8);
            if vt.heap() {
                self.drop_val(old);
            }
            self.release(p, owned);
            return Ok((self.variant("none", None), t));
        }
        if let ("str.parseInt", [text, rest @ ..]) = (name, args) {
            // the radix is a double; NaN (as `undefined` converts) when the program gave none
            let radix = match rest {
                [r] => self.expr(r)?.0,
                _ => self.b.ins().iconst(I64, f64::NAN.to_bits() as i64),
            };
            return Ok((self.rt_borrowed_with("marmot_parse_int", &[text], &[radix])?, t));
        }
        let refs: Vec<&Expr> = args.iter().collect();
        let f = match name {
            "str.len" => Some("marmot_str_len"),
            "str.chars" => Some("marmot_str_chars"),
            "str.compare" => Some("marmot_str_compare"),
            "str.stripPrefix" => Some("marmot_str_strip_prefix"),
            "str.stripSuffix" => Some("marmot_str_strip_suffix"),
            "str.slice" => Some("marmot_str_slice"),
            "str.toFloat" => Some("marmot_str_to_float"),
            "str.parseNumber" => Some("marmot_str_to_number"),
            "str.parseFloat" => Some("marmot_parse_float"),
            "str.fromInt" => Some("marmot_str_from_int"),
            "str.fromFloat" => Some("marmot_str_from_float"),
            "dec.parse" => Some("marmot_dec_parse"),
            "dec.lit" => Some("marmot_dec_lit"),
            "dec.fromInt" => Some("marmot_dec_from_int"),
            "dec.add" => Some("marmot_dec_add"),
            "dec.sub" => Some("marmot_dec_sub"),
            "dec.mul" => Some("marmot_dec_mul"),
            "dec.cmp" => Some("marmot_dec_cmp"),
            "dec.round" => Some("marmot_dec_round"),
            "dec.toString" => Some("marmot_dec_to_string"),
            "json.parse" => Some("marmot_json_parse"),
            "json.stringify" => Some("marmot_json_stringify"),
            "json.get" => Some("marmot_json_get"),
            "map.keys" => Some("marmot_map_keys"),
            "map.values" => Some("marmot_map_values"),
            "map.get" => Some("marmot_map_get"),
            "list.get" => Some("marmot_arr_at"),
            "http.match" => Some("marmot_http_match"),
            "http.json" => Some("marmot_http_json"),
            "http.text" => Some("marmot_http_text"),
            "http.empty" => Some("marmot_http_empty"),
            "#num.toInteger" => Some("marmot_num_to_integer"),
            "#num.index" => Some("marmot_num_index"),
            "#num.ceil" => Some("marmot_num_ceil"),
            "#num.toFloats" => Some("marmot_arr_to_floats"),
            "#num.truthy" => Some("marmot_num_truthy"),
            "#arr.toStrings" => Some("marmot_arr_to_strings"),
            _ => None,
        };
        if let Some(f) = f {
            return Ok((self.rt_borrowed(f, &refs)?, t));
        }
        if let Some((ns, f)) = name.split_once('.') {
            if let Some(v) = stdlib::ns_const_value(ns, f) {
                return Ok((self.b.ins().iconst(I64, v), t));
            }
            if ns == "Math" || ns == "Number" {
                return self.math(e, f, args, t);
            }
        }
        match (name, args) {
            ("json.encode", [v]) => {
                let vt = self.ty_of(v)?;
                let d = self.g.desc(&vt);
                let (x, _, owned) = self.borrow(v)?;
                let (addr, len) = self.blob(&d);
                let r = self.rt("marmot_json_encode", &[x, addr, len]);
                self.release(x, owned);
                Ok((r, t))
            }
            ("json.decode", [text]) => {
                let Ty::Result(want, _) = subst_ty(&e.ty, &self.subst) else {
                    return Err(self.err(e.span, "this json.decode"));
                };
                let Some(d) = self.g.check_desc(&want) else {
                    return Err(self.err(e.span, &format!("the json.decode type `{}`", want.show())));
                };
                let (x, _, owned) = self.borrow(text)?;
                let (addr, len) = self.blob(&d);
                let r = self.rt("marmot_json_decode", &[x, addr, len]);
                self.release(x, owned);
                Ok((r, t))
            }
            ("map.empty" | "#set.new", []) => {
                let NTy::Map(k, v) = self.res(&t) else {
                    return Err(self.err(e.span, "this Map"));
                };
                let sk = self.b.ins().iconst(I64, key_kind(&k));
                let hv = self.b.ins().iconst(I64, i64::from(v.heap()));
                Ok((self.rt("marmot_map_new", &[sk, hv]), t))
            }
            ("map.set", [m, k, v]) => {
                let vals = self.owned_args(&[m, k, v])?;
                Ok((self.rt("marmot_map_set", &vals), t))
            }
            ("#set.add", [m, k]) => {
                let mut vals = self.owned_args(&[m, k])?;
                vals.push(self.b.ins().iconst(I64, 0));
                Ok((self.rt("marmot_map_set", &vals), t))
            }
            ("#set.from", [xs]) => {
                let NTy::Map(k, _) = self.res(&t) else {
                    return Err(self.err(e.span, "this Set"));
                };
                let kind = self.b.ins().iconst(I64, key_kind(&k));
                let (a, _, owned) = self.borrow(xs)?;
                let r = self.rt("marmot_set_from", &[a, kind]);
                self.release(a, owned);
                Ok((r, t))
            }
            ("#arr.assign", [xs, i, x]) => {
                let vals = self.owned_args(&[xs, i, x])?;
                Ok((self.rt("marmot_arr_assign", &vals), t))
            }
            ("#arr.pop" | "#arr.shift", [xs]) => {
                let a = self.owned_args(&[xs])?[0];
                let first = self.b.ins().iconst(I64, i64::from(name == "#arr.shift"));
                Ok((self.rt("marmot_arr_pop", &[a, first]), t))
            }
            ("#map.delete", [m, k]) => {
                let mv = self.owned_args(&[m])?[0];
                let (kv, _, owned) = self.borrow(k)?;
                let r = self.rt("marmot_map_delete", &[mv, kv]);
                self.release(kv, owned);
                Ok((r, t))
            }
            // value semantics: the copy is the same value (copied when one side changes it)
            ("#map.copy", [m]) => Ok((self.owned_args(&[m])?[0], t)),
            ("list.set", [xs, i, x]) => {
                let vals = self.owned_args(&[xs, i, x])?;
                Ok((self.rt("marmot_arr_set", &vals), t))
            }
            ("list.map" | "list.filter", [xs, lam]) => {
                let NTy::Arr(et) = self.res(&self.ty_of(xs)?) else {
                    return Err(self.err(e.span, name));
                };
                self.list_map(e, name == "list.map", xs, &et, lam, false)
            }
            ("list.fold", [xs, init, lam]) => self.list_fold(e, xs, init, lam),
            ("map.map" | "map.filter" | "map.fold", _) => self.map_hof(e, name, args),
            ("#bit.and" | "#bit.or" | "#bit.xor" | "#bit.shl" | "#bit.shr" | "#bit.ushr" | "#bit.not", _) => {
                let op = ["and", "or", "xor", "shl", "shr", "ushr", "not"]
                    .iter()
                    .position(|o| name.strip_prefix("#bit.") == Some(*o));
                let opv = self.b.ins().iconst(I64, op.unwrap_or(6) as i64);
                let a = self.expr(&args[0])?.0;
                let b = match args.get(1) {
                    Some(x) => self.expr(x)?.0,
                    None => self.b.ins().iconst(I64, 0),
                };
                Ok((self.rt("marmot_bit", &[opv, a, b]), t))
            }
            ("#rec.project", [x]) => {
                let NTy::Rec(layout) = self.res(&t) else {
                    return Err(self.err(e.span, "this record"));
                };
                let (p, xt, owned) = self.borrow(x)?;
                let mut vals = Vec::new();
                for (n, ft) in layout.iter() {
                    let v = self.read_field(p, &xt, n, e.span)?;
                    if ft.heap() {
                        self.dup(v);
                    }
                    vals.push(v);
                }
                let r = self.alloc_rec(&layout, &vals);
                self.release(p, owned);
                Ok((r, t))
            }
            ("#nil.null" | "#nil.undefined", []) => Ok((self.variant("none", None), t)),
            ("#nil.is" | "#nil.isNull" | "#nil.isUndefined", [x]) => {
                let (p, _, owned) = self.borrow(x)?;
                let v = self.is_value_variant(p);
                self.release(p, owned);
                Ok((v, t))
            }
            ("#nil.value", [x]) => {
                let (p, _, owned) = self.borrow(x)?;
                let v = self.load(p, HEADER + 1);
                if t.heap() {
                    self.dup(v);
                }
                self.release(p, owned);
                Ok((v, t))
            }
            ("#nil.or", [a, lam]) => {
                // `a ?? b`: the value in a, else b (evaluated only then)
                let (p, at, owned) = self.borrow(a)?;
                let keep = self.res(&at) == self.res(&t);
                let is_some = self.is_value_variant(p);
                let (sb, nb, mb) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
                self.b.append_block_param(mb, I64);
                self.b.ins().brif(is_some, sb, &[], nb, &[]);
                self.b.switch_to_block(sb);
                self.b.seal_block(sb);
                let v = if keep { p } else { self.load(p, HEADER + 1) };
                if t.heap() {
                    self.dup(v);
                }
                self.b.ins().jump(mb, &[v.into()]);
                self.b.switch_to_block(nb);
                self.b.seal_block(nb);
                self.cond_depth += 1;
                let d = self.lambda(lam, &[])?;
                self.cond_depth -= 1;
                self.b.ins().jump(mb, &[d.into()]);
                self.b.switch_to_block(mb);
                self.b.seal_block(mb);
                let v = self.b.block_params(mb)[0];
                self.release(p, owned);
                Ok((v, t))
            }
            ("#nil.chain", [a, lam]) => {
                // `a?.rest`: rest on the value in a, else undefined
                let (p, _, owned) = self.borrow(a)?;
                let ExprKind::Lambda { params, ret: Some(ret), .. } = &lam.kind else {
                    return Err(self.err(e.span, "this `?.`"));
                };
                let pt = params[0].ty.as_ref().and_then(|x| self.ty(x));
                let (Some(pt), Some(body)) = (pt, self.ty(ret)) else {
                    return Err(self.err(e.span, "this `?.`"));
                };
                let flat = self.res(&body) == self.res(&t);
                let is_some = self.is_value_variant(p);
                let (sb, nb, mb) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
                self.b.append_block_param(mb, I64);
                self.b.ins().brif(is_some, sb, &[], nb, &[]);
                self.b.switch_to_block(sb);
                self.b.seal_block(sb);
                let v = self.load(p, HEADER + 1);
                self.cond_depth += 1;
                let r = self.lambda(lam, &[(v, pt)])?;
                self.cond_depth -= 1;
                let r = if flat { r } else { self.variant("some", Some((r, body))) };
                self.b.ins().jump(mb, &[r.into()]);
                self.b.switch_to_block(nb);
                self.b.seal_block(nb);
                let none = self.variant("none", None);
                self.b.ins().jump(mb, &[none.into()]);
                self.b.switch_to_block(mb);
                self.b.seal_block(mb);
                let v = self.b.block_params(mb)[0];
                self.release(p, owned);
                Ok((v, t))
            }
            _ => Err(self.err(e.span, &format!("the standard function `{name}`"))),
        }
    }

    // ---------- arrow functions, inlined at their only call site ----------

    /// Evaluates arrow function `lam` with borrowed arguments; the result is owned.
    fn lambda(&mut self, lam: &Expr, args: &[(Value, NTy)]) -> R<Value> {
        let ExprKind::Lambda { params, body, .. } = &lam.kind else {
            return Err(self.err(lam.span, "a function value"));
        };
        let saved_held = std::mem::take(&mut self.held);
        let saved_occ = std::mem::take(&mut self.occ);
        let saved_after = std::mem::take(&mut self.after);
        let saved_jumps = std::mem::take(&mut self.jumps);
        let saved_pinned = std::mem::take(&mut self.pinned);
        let saved_ret = self.ret_target.take();
        let saved_depth = std::mem::replace(&mut self.cond_depth, 0);
        for (p, (v, t)) in params.iter().zip(args.iter()) {
            self.bind(&p.name, *v, t.clone(), false);
        }
        let r = match body {
            LambdaBody::Expr(x) => {
                self.set_ctx(&[x], &Set::new());
                self.expr(x).map(|(v, _)| v)
            }
            LambdaBody::Block(b) => {
                let target = self.b.create_block();
                self.b.append_block_param(target, I64);
                self.ret_target = Some(target);
                let r = self.block(b, &Set::new());
                match r {
                    Ok(done) => {
                        if !done {
                            self.b.ins().trap(TrapCode::unwrap_user(1));
                        }
                        self.b.switch_to_block(target);
                        self.b.seal_block(target);
                        Ok(self.b.block_params(target)[0])
                    }
                    Err(e) => Err(e),
                }
            }
        };
        self.held = saved_held;
        self.occ = saved_occ;
        self.after = saved_after;
        self.jumps = saved_jumps;
        self.pinned = saved_pinned;
        self.ret_target = saved_ret;
        self.cond_depth = saved_depth;
        r
    }

    /// `for (i = 0; i < n; i++) body(i)` in generated code; `body` returns `true` to stop early.
    fn counted(&mut self, n: Value, body: &mut dyn FnMut(&mut Self, Value) -> R<Option<Value>>) -> R<()> {
        let iv = self.b.declare_var(I64);
        let zero = self.b.ins().iconst(I64, 0);
        self.b.def_var(iv, zero);
        let (header, bb, exit) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
        self.b.ins().jump(header, &[]);
        self.b.switch_to_block(header);
        let i = self.b.use_var(iv);
        let c = self.b.ins().icmp(IntCC::SignedLessThan, i, n);
        self.b.ins().brif(c, bb, &[], exit, &[]);
        self.b.switch_to_block(bb);
        self.b.seal_block(bb);
        let i = self.b.use_var(iv);
        let stop = body(self, i)?;
        let next = self.b.ins().iadd_imm_s(i, 1);
        self.b.def_var(iv, next);
        match stop {
            Some(s) => {
                self.b.ins().brif(s, exit, &[], header, &[]);
            }
            None => {
                self.b.ins().jump(header, &[]);
            }
        }
        self.b.seal_block(header);
        self.b.switch_to_block(exit);
        self.b.seal_block(exit);
        Ok(())
    }

    /// `xs.map/filter((x, i) => ...)`, `list.map/filter(xs, (x) => ...)`.
    fn list_map(&mut self, e: &Expr, is_map: bool, xs: &Expr, et: &NTy, lam: &Expr, index: bool) -> R<(Value, NTy)> {
        let t = self.ty_of(e)?;
        let NTy::Arr(out_t) = self.res(&t) else {
            return Err(self.err(e.span, "this result"));
        };
        let (a, _, owned) = self.borrow(xs)?;
        let n = self.rt("marmot_arr_len", &[a]);
        let heap = self.b.ins().iconst(I64, i64::from(out_t.heap()));
        let out = self.b.declare_var(I64);
        let empty = self.rt("marmot_arr_new", &[heap]);
        self.b.def_var(out, empty);
        let et = et.clone();
        self.counted(n, &mut |f: &mut Self, i| {
            let x = f.rt("marmot_arr_get", &[a, i]);
            let mut args = vec![(x, et.clone())];
            if index {
                args.push((i, NTy::Int));
            }
            let v = f.lambda(lam, &args)?;
            if is_map {
                let o = f.b.use_var(out);
                let o = f.rt("marmot_arr_push", &[o, v]);
                f.b.def_var(out, o);
            } else {
                let (keep, skip, next) = (f.b.create_block(), f.b.create_block(), f.b.create_block());
                f.b.ins().brif(v, keep, &[], skip, &[]);
                f.b.switch_to_block(keep);
                f.b.seal_block(keep);
                if et.heap() {
                    f.dup(x);
                }
                let o = f.b.use_var(out);
                let o = f.rt("marmot_arr_push", &[o, x]);
                f.b.def_var(out, o);
                f.b.ins().jump(next, &[]);
                f.b.switch_to_block(skip);
                f.b.seal_block(skip);
                f.b.ins().jump(next, &[]);
                f.b.switch_to_block(next);
                f.b.seal_block(next);
            }
            Ok(None)
        })?;
        self.release(a, owned);
        Ok((self.b.use_var(out), t))
    }

    fn some_every(&mut self, xs: &Expr, et: &NTy, lam: &Expr, some: bool) -> R<(Value, NTy)> {
        let (a, _, owned) = self.borrow(xs)?;
        let n = self.rt("marmot_arr_len", &[a]);
        let res = self.b.declare_var(I64);
        let init = self.b.ins().iconst(I64, i64::from(!some));
        self.b.def_var(res, init);
        let et = et.clone();
        self.counted(n, &mut |f: &mut Self, i| {
            let x = f.rt("marmot_arr_get", &[a, i]);
            let v = f.lambda(lam, &[(x, et.clone()), (i, NTy::Int)])?;
            // some: stop at the first true; every: stop at the first false.
            let stop = if some { v } else { f.b.ins().bxor_imm_s(v, 1) };
            let found = f.b.ins().iconst(I64, i64::from(some));
            let cur = f.b.use_var(res);
            let r = f.b.ins().select(stop, found, cur);
            f.b.def_var(res, r);
            Ok(Some(stop))
        })?;
        self.release(a, owned);
        Ok((self.b.use_var(res), NTy::Bool))
    }

    /// `Math.*` and `Number.*` functions (ECMAScript meaning; see `docs/builtins.md`).
    fn math(&mut self, e: &Expr, f: &str, args: &[Expr], t: NTy) -> R<(Value, NTy)> {
        let mut vals = Vec::new();
        for a in args {
            vals.push(self.expr(a)?.0);
        }
        let int = matches!(self.res(&t), NTy::Int);
        let op = |code: i64, f: &mut Self| f.b.ins().iconst(I64, code);
        let r = match (f, vals.as_slice()) {
            ("abs", [x]) if int => self.rt("marmot_int_abs", &[*x]),
            ("sign", [x]) if int => self.rt("marmot_int_sign", &[*x]),
            ("min" | "max", [first, more @ ..]) if int => {
                let mut acc = *first;
                for x in more {
                    acc = if f == "min" { self.b.ins().smin(acc, *x) } else { self.b.ins().smax(acc, *x) };
                }
                acc
            }
            ("min" | "max", [first, more @ ..]) => {
                let code = if f == "min" { op(F2_MIN, self) } else { op(F2_MAX, self) };
                let mut acc = *first;
                for x in more {
                    acc = self.rt("marmot_math2", &[code, acc, *x]);
                }
                acc
            }
            ("abs", [x]) => {
                let c = op(F1_ABS, self);
                self.rt("marmot_math1", &[c, *x])
            }
            ("sign", [x]) => {
                let c = op(F1_SIGN, self);
                self.rt("marmot_math1", &[c, *x])
            }
            ("pow" | "atan2", [x, y]) => {
                let c = op(if f == "pow" { F2_POW } else { F2_ATAN2 }, self);
                self.rt("marmot_math2", &[c, *x, *y])
            }
            ("hypot", xs) => {
                let h = self.b.ins().iconst(I64, 0);
                let mut arr = self.rt("marmot_arr_new", &[h]);
                for x in xs {
                    arr = self.rt("marmot_arr_push", &[arr, *x]);
                }
                let r = self.rt("marmot_math_hypot", &[arr]);
                self.drop_val(arr);
                r
            }
            ("isInteger" | "isSafeInteger" | "isFinite" | "isNaN", [x]) => {
                let code =
                    ["isInteger", "isSafeInteger", "isFinite", "isNaN"].iter().position(|n| *n == f).unwrap_or(0);
                let c = op(code as i64, self);
                self.rt("marmot_num_is", &[c, *x])
            }
            (_, [x]) if stdlib::MATH_F1.contains(&f) => {
                let code = stdlib::MATH_F1.iter().position(|n| *n == f).unwrap_or(0);
                let c = op(code as i64, self);
                self.rt("marmot_math1", &[c, *x])
            }
            _ => return Err(self.err(e.span, &format!("the standard function `{f}`"))),
        };
        Ok((r, t))
    }

    /// `find`·`findLast` (`Option<T>`) and `findIndex`·`findLastIndex` (-1 when none).
    fn find(&mut self, e: &Expr, name: &str, xs: &Expr, et: &NTy, lam: &Expr) -> R<(Value, NTy)> {
        let t = self.ty_of(e)?;
        let last = name.starts_with("findLast");
        let (a, _, owned) = self.borrow(xs)?;
        let n = self.rt("marmot_arr_len", &[a]);
        let res = self.b.declare_var(I64);
        let none = self.b.ins().iconst(I64, -1);
        self.b.def_var(res, none);
        let et = et.clone();
        self.counted(n, &mut |f: &mut Self, i| {
            let j = if last {
                let k = f.b.ins().isub(n, i);
                f.b.ins().iadd_imm_s(k, -1)
            } else {
                i
            };
            let x = f.rt("marmot_arr_get", &[a, j]);
            let v = f.lambda(lam, &[(x, et.clone()), (j, NTy::Int)])?;
            let cur = f.b.use_var(res);
            let r = f.b.ins().select(v, j, cur);
            f.b.def_var(res, r);
            Ok(Some(v))
        })?;
        let idx = self.b.use_var(res);
        let out = if name.ends_with("Index") { idx } else { self.rt("marmot_arr_at", &[a, idx]) };
        self.release(a, owned);
        Ok((out, t))
    }

    /// `reduce((acc, x, i) => …, init)` and `reduceRight` (from the end).
    fn reduce(&mut self, e: &Expr, right: bool, xs: &Expr, et: &NTy, lam: &Expr, init: &Expr) -> R<(Value, NTy)> {
        let t = self.ty_of(e)?;
        let (a, _, owned) = self.borrow(xs)?;
        let (iv, _) = self.expr(init)?;
        let acc = self.b.declare_var(I64);
        self.b.def_var(acc, iv);
        let n = self.rt("marmot_arr_len", &[a]);
        let (tt, et) = (t.clone(), et.clone());
        self.counted(n, &mut |f: &mut Self, i| {
            let j = if right {
                let k = f.b.ins().isub(n, i);
                f.b.ins().iadd_imm_s(k, -1)
            } else {
                i
            };
            let x = f.rt("marmot_arr_get", &[a, j]);
            let cur = f.b.use_var(acc);
            let v = f.lambda(lam, &[(cur, tt.clone()), (x, et.clone()), (j, NTy::Int)])?;
            if tt.heap() {
                f.drop_val(cur);
            }
            f.b.def_var(acc, v);
            Ok(None)
        })?;
        self.release(a, owned);
        Ok((self.b.use_var(acc), t))
    }

    /// `flatMap((x, i) => U[])`.
    fn flat_map(&mut self, e: &Expr, xs: &Expr, et: &NTy, lam: &Expr) -> R<(Value, NTy)> {
        let t = self.ty_of(e)?;
        let NTy::Arr(ut) = self.res(&t) else {
            return Err(self.err(e.span, "this flatMap"));
        };
        let (a, _, owned) = self.borrow(xs)?;
        let h = self.b.ins().iconst(I64, i64::from(ut.heap()));
        let first = self.rt("marmot_arr_new", &[h]);
        let acc = self.b.declare_var(I64);
        self.b.def_var(acc, first);
        let n = self.rt("marmot_arr_len", &[a]);
        let et = et.clone();
        self.counted(n, &mut |f: &mut Self, i| {
            let x = f.rt("marmot_arr_get", &[a, i]);
            let v = f.lambda(lam, &[(x, et.clone()), (i, NTy::Int)])?;
            let cur = f.b.use_var(acc);
            let next = f.rt("marmot_arr_extend", &[cur, v]);
            f.drop_val(v);
            f.b.def_var(acc, next);
            Ok(None)
        })?;
        self.release(a, owned);
        Ok((self.b.use_var(acc), t))
    }

    fn list_fold(&mut self, e: &Expr, xs: &Expr, init: &Expr, lam: &Expr) -> R<(Value, NTy)> {
        let t = self.ty_of(e)?;
        let NTy::Arr(et) = self.res(&self.ty_of(xs)?) else {
            return Err(self.err(e.span, "list.fold"));
        };
        let (a, _, owned) = self.borrow(xs)?;
        let (iv, _) = self.expr(init)?;
        let acc = self.b.declare_var(I64);
        self.b.def_var(acc, iv);
        let n = self.rt("marmot_arr_len", &[a]);
        let tt = t.clone();
        self.counted(n, &mut |f: &mut Self, i| {
            let x = f.rt("marmot_arr_get", &[a, i]);
            let cur = f.b.use_var(acc);
            let v = f.lambda(lam, &[(cur, tt.clone()), (x, (*et).clone())])?;
            if tt.heap() {
                f.drop_val(cur);
            }
            f.b.def_var(acc, v);
            Ok(None)
        })?;
        self.release(a, owned);
        Ok((self.b.use_var(acc), t))
    }

    fn map_hof(&mut self, e: &Expr, name: &str, args: &[Expr]) -> R<(Value, NTy)> {
        let t = self.ty_of(e)?;
        let Some(m) = args.first() else {
            return Err(self.err(e.span, name));
        };
        let NTy::Map(kt, vt) = self.res(&self.ty_of(m)?) else {
            return Err(self.err(e.span, name));
        };
        let (mp, _, owned) = self.borrow(m)?;
        let n = self.rt("marmot_map_len", &[mp]);
        let acc = self.b.declare_var(I64);
        let lam = match (name, args) {
            ("map.fold", [_, init, lam]) => {
                let (v, _) = self.expr(init)?;
                self.b.def_var(acc, v);
                lam
            }
            (_, [_, lam]) => {
                let NTy::Map(_, ot) = self.res(&t) else {
                    return Err(self.err(e.span, name));
                };
                let sk = self.b.ins().iconst(I64, key_kind(&kt));
                let hv = self.b.ins().iconst(I64, i64::from(ot.heap()));
                let empty = self.rt("marmot_map_new", &[sk, hv]);
                self.b.def_var(acc, empty);
                lam
            }
            _ => return Err(self.err(e.span, name)),
        };
        let (kt, vt, tt) = ((*kt).clone(), (*vt).clone(), t.clone());
        let name = name.to_string();
        self.counted(n, &mut |f: &mut Self, i| {
            let k = f.rt("marmot_map_key", &[mp, i]);
            let v = f.rt("marmot_map_val", &[mp, i]);
            let cur = f.b.use_var(acc);
            match name.as_str() {
                "map.fold" => {
                    let r = f.lambda(lam, &[(cur, tt.clone()), (k, kt.clone()), (v, vt.clone())])?;
                    if tt.heap() {
                        f.drop_val(cur);
                    }
                    f.b.def_var(acc, r);
                }
                "map.map" => {
                    let r = f.lambda(lam, &[(k, kt.clone()), (v, vt.clone())])?;
                    if kt.heap() {
                        f.dup(k);
                    }
                    let o = f.rt("marmot_map_set", &[cur, k, r]);
                    f.b.def_var(acc, o);
                }
                _ => {
                    let keep = f.lambda(lam, &[(k, kt.clone()), (v, vt.clone())])?;
                    let (yes, no, next) = (f.b.create_block(), f.b.create_block(), f.b.create_block());
                    f.b.ins().brif(keep, yes, &[], no, &[]);
                    f.b.switch_to_block(yes);
                    f.b.seal_block(yes);
                    if kt.heap() {
                        f.dup(k);
                    }
                    if vt.heap() {
                        f.dup(v);
                    }
                    let o = f.rt("marmot_map_set", &[cur, k, v]);
                    f.b.def_var(acc, o);
                    f.b.ins().jump(next, &[]);
                    f.b.switch_to_block(no);
                    f.b.seal_block(no);
                    f.b.ins().jump(next, &[]);
                    f.b.switch_to_block(next);
                    f.b.seal_block(next);
                }
            }
            Ok(None)
        })?;
        self.release(mp, owned);
        Ok((self.b.use_var(acc), t))
    }
}

/// A record's heap-field mask: one header word up to 64 fields; past that the header word is 0
/// and one word per 64 fields follows the fields (the runtime's `heap_bit` reads them).
fn rec_masks(layout: &[(String, NTy)]) -> (i64, Vec<i64>) {
    let mut words = vec![0i64; layout.len().div_ceil(64).max(1)];
    for (i, (_, t)) in layout.iter().enumerate() {
        if t.heap() {
            words[i / 64] |= 1i64 << (i % 64);
        }
    }
    if layout.len() <= 64 {
        (words[0], Vec::new())
    } else {
        (0, words)
    }
}

/// How the runtime stores a Map's keys: 1 strings, 2 doubles (SameValueZero), 0 integers.
fn key_kind(k: &NTy) -> i64 {
    match k {
        NTy::Str => 1,
        NTy::Float => 2,
        _ => 0,
    }
}
