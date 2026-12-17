//! Code generation for one function instance: statements, expressions, std functions.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use cranelift_codegen::ir::condcodes::{FloatCC, IntCC};
use cranelift_codegen::ir::types::{F64, I64, I8};
use cranelift_codegen::ir::{Block as CBlock, FuncRef, InstBuilder, MemFlagsData, SourceLoc, TrapCode, Value};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use cranelift_module::{DataId, FuncId, Module as _};

use super::live::{count_vars, live_block, loop_head, pat_names, Jumps, Renamer, Set};
use super::{shape, subst_ty, Gen, NTy};
use crate::diag::Span;
use crate::ir::{ArrElem, BinOp, Block, Cap, Expr, ExprKind, ForPat, LambdaBody, RecField, Stmt, StmtKind, Ty, UnOp};
use crate::program::NameKind;
use crate::std as stdlib;

mod arrays;
mod bits;
mod colls;
use arrays::{IMMORTAL, POISON, RC_STRONG};
mod calls;
mod expressions;
mod lambdas;
mod ranges;
mod statements;
mod typed;
mod values;
mod versions;
mod workers;

type R<T> = Result<T, String>;

/// Words before a record's fields: `[0 | n << 8, heap-field mask, shape]`.
const HEADER: i32 = 3;
// codes of `marmot_panic(code, a, b)`; `a` and `b` are the operands (the runtime's message)
const P_OVERFLOW: i64 = 1;
const P_SUB: i64 = 7;
const P_MUL: i64 = 8;
const P_NEG: i64 = 9;
const P_DIV_OVERFLOW: i64 = 10;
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
    "marmot_arr_unpack",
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
    "marmot_transfer_mark",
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
    // capability parameters (`ffi` and the declared effects) are not passed to C
    let to_c = |p: &&crate::ir::Param| !matches!(p.ty, Ty::Cap(_));
    csig.params.extend(f.params.iter().filter(to_c).map(|p| AbiParam::new(cty(&p.ty))));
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
        for (p, v) in f.params.iter().zip(&ps).filter(|(p, _)| to_c(p)) {
            args.push(match p.ty {
                Ty::Float => b.ins().bitcast(F64, MemFlagsData::new(), *v),
                Ty::Bool => b.ins().ireduce(I8, *v),
                Ty::Str => {
                    let ptr = call(g, &mut b, str_in, &[*v]).expect("pointer");
                    bufs.push(ptr);
                    ptr
                }
                // a typed array: a pointer to its elements (C reads them during the call)
                Ty::Typed(_) => b.ins().load(I64, MemFlagsData::trusted(), *v, 16),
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
            if matches!(p.ty, Ty::Str | Ty::Typed(_)) {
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
    let borrowed = g.borrowed.get(&q).cloned().unwrap_or_default();
    let mut rn = Renamer::new();
    let params: Vec<(String, Ty)> = params.into_iter().map(|(n, t)| (rn.bind(&n), t)).collect();
    let mut body = body;
    rn.block(&mut body);
    let exit_fn = q == g.prog.qualify(g.prog.entry, "main");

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
            loc: 0,
            occ: BTreeMap::new(),
            after: Set::new(),
            cond_depth: 0,
            jumps: Vec::new(),
            ret_target: None,
            ranges: BTreeMap::new(),
            known: Vec::new(),
            next_known: Vec::new(),
            hoists: BTreeMap::new(),
            exit_fn,
            lambda_depth: 0,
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
            // a borrowed parameter (`borrow.rs`) is the caller's: not dropped here
            if t.heap() && !borrowed.get(i).copied().unwrap_or(false) {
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
    g.module
        .define_function(id, &mut ctx)
        .map_err(|e| format!("native code generation failed (compiler bug): {e:?}"))?;
    g.note_frame(id, m, &q, &ctx);
    Ok(())
}

/// A run-time stop compiled at the end of the function: its block, code, operands and position.
struct Panic {
    block: CBlock,
    code: i64,
    a: Value,
    b: Value,
    loc: u32,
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
    panics: Vec<Panic>,
    /// Byte offset in the file of the expression or statement being compiled (`set_loc`).
    loc: u32,
    /// Mentions of each local not yet evaluated in the current statement, and what is live after it.
    occ: BTreeMap<String, usize>,
    after: Set,
    cond_depth: usize,
    jumps: Vec<Jump>,
    /// Inside an inlined arrow function with a block body: where `return` goes.
    ret_target: Option<CBlock>,
    /// What `int` locals hold here, where known (`ranges.rs`).
    ranges: BTreeMap<String, ranges::Rg>,
    /// `(xs, c)`: `0 <= c < xs.length` here (`versions.rs`).
    known: Vec<(String, String)>,
    /// The facts the next loop body starts with (`versions.rs`).
    next_known: Vec<(String, String)>,
    /// Arrays whose element pointer and length were loaded before the loop (`versions.rs`).
    hoists: BTreeMap<String, versions::Hoist>,
    /// The entry function `main`: what it still holds when it returns is left to the operating
    /// system (`marmot_drop_exit`), not freed value by value.
    exit_fn: bool,
    /// Inside an inlined arrow function (run once per element).
    lambda_depth: usize,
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
