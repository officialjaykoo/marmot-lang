//! Borrow inference (Perceus "borrowed parameters", as in Lean 4's *Counting Immutable Beans*
//! and Koka): a parameter is *borrowed* when every use in the function body only reads it — a
//! field read, `#nil.*`, an index, or an argument for a borrowed parameter of another function.
//! A caller then passes a view of its own value (no `dup`, and no `drop` in the callee), which
//! saves a reference-count round trip per call, most of all for recursion over a tree
//! (`sum(t.left)`).
//!
//! The analysis only decides performance: code generation already treats a local it does not
//! own (a loop element, a lambda parameter) correctly everywhere (a use that needs a value
//! `dup`s it), so a use missed here costs a `dup`, not a wrong program. What must agree is the
//! calling convention: the callee does not drop a borrowed parameter and the caller does not
//! give one away; both read the one table made here.
//!
//! Functions that something else calls with owned arguments keep owned parameters: entry points
//! (`main`, `handle`, tests, exported functions of the entry module), functions used as values
//! (closures, worker handlers) and C declarations.

use std::collections::{BTreeMap, BTreeSet};

use super::live::{children, count_vars, Renamer};
use crate::ir::{Block, Expr, ExprKind, FnDef, ForPat, LambdaBody, StmtKind, Ty};

/// Which parameters of each function (by qualified name) are borrowed.
pub type Table = BTreeMap<String, Vec<bool>>;

/// Std calls that only read their first argument (code generation `borrow`s it).
const READS_FIRST: &[&str] = &[
    "#nil.is",
    "#nil.isNull",
    "#nil.isUndefined",
    "#nil.value",
    "#nil.or",
    "#nil.chain",
    "#arr.get",
    "#arr.row",
    "str.charCount",
];

fn heap_param(t: &Ty) -> bool {
    !matches!(t, Ty::Int | Ty::Float | Ty::Bool | Ty::Cap(_) | Ty::Never)
}

struct Body<'a> {
    params: Vec<String>,
    body: Block,
    f: &'a FnDef,
}

pub fn infer(fns: &BTreeMap<String, (usize, &FnDef)>, entry_fns: &BTreeSet<String>) -> Table {
    // names used as values (`Var` of a function: a worker handler, a closure's function)
    let mut as_value: BTreeSet<String> = BTreeSet::new();
    let mut bodies: BTreeMap<String, Body> = BTreeMap::new();
    for (q, (_, f)) in fns {
        if f.external {
            continue;
        }
        let mut rn = Renamer::new();
        let params: Vec<String> = f.params.iter().map(|p| rn.bind(&p.name)).collect();
        let mut body = f.body.clone();
        rn.block(&mut body);
        visit_block(&body, &mut |e| {
            match &e.kind {
                ExprKind::Var(n) if fns.contains_key(n) => {
                    as_value.insert(n.clone());
                }
                ExprKind::Closure { func, .. } => {
                    as_value.insert(func.clone());
                }
                _ => {}
            };
        });
        bodies.insert(q.clone(), Body { params, body, f });
    }
    let mut table: Table = BTreeMap::new();
    for (q, b) in &bodies {
        let fixed = entry_fns.contains(q) || as_value.contains(q);
        // A record parameter of a function that builds records stays owned: code generation
        // reuses the memory of a record that dies where a new one is made (`p = add(p, q)`
        // updates `p` in place when `add` holds the only reference), which a borrower cannot.
        let mut builds = false;
        visit_block(&b.body, &mut |e| builds |= matches!(e.kind, ExprKind::Record(_)));
        let record = |t: &Ty| matches!(t, Ty::Named(_) | Ty::App(..) | Ty::Record(_));
        table.insert(
            q.clone(),
            b.f.params.iter().map(|p| !fixed && heap_param(&p.ty) && !(builds && record(&p.ty))).collect(),
        );
    }
    loop {
        let mut changed = false;
        for (q, b) in &bodies {
            for i in 0..b.params.len() {
                if table[q][i] && consumed(&b.body, &b.params[i], &table) {
                    table.get_mut(q).expect("function")[i] = false;
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    table.retain(|_, v| v.iter().any(|b| *b));
    table
}

/// Whether every mention of local `p` in `body` is the base of a field read (`p.f`), none inside
/// an arrow function: `p` is then never copied, compared, passed or stored, so code generation can
/// stand a pointer at the fields of an inline array element in for it (`arrays.rs`).
pub fn only_field_reads(body: &Block, p: &str) -> bool {
    only_field_reads_in(&mut |f| visit_block(body, f), p)
}

/// `only_field_reads` for parameter `idx` of an arrow function.
pub fn lambda_param_only_field_reads(lam: &Expr, idx: usize) -> bool {
    let ExprKind::Lambda { params, body, .. } = &lam.kind else { return false };
    let Some(p) = params.get(idx) else { return false };
    match body {
        LambdaBody::Expr(x) => only_field_reads_in(&mut |f| visit_expr(x, f), &p.name),
        LambdaBody::Block(b) => only_field_reads(b, &p.name),
    }
}

/// Calls its argument with a visitor of every expression of the code to look at.
type Visit<'a> = &'a mut dyn FnMut(&mut dyn FnMut(&Expr));

fn only_field_reads_in(visit: Visit, p: &str) -> bool {
    let (mut all, mut fields) = (0usize, 0usize);
    let mut in_lambda = false;
    visit(&mut |e: &Expr| match &e.kind {
        ExprKind::Var(x) if x == p => all += 1,
        ExprKind::Field(b, _) if matches!(&b.kind, ExprKind::Var(x) if x == p) => fields += 1,
        ExprKind::Lambda { .. } => {
            let mut m = BTreeMap::new();
            count_vars(e, &mut m);
            in_lambda |= m.contains_key(p);
        }
        _ => {}
    });
    !in_lambda && all == fields
}

/// Every expression of a block (nested ones too), outermost first.
fn visit_block(b: &Block, f: &mut dyn FnMut(&Expr)) {
    for s in b {
        match &s.kind {
            StmtKind::Let { value, .. } | StmtKind::Assign { value, .. } => visit_expr(value, f),
            StmtKind::If { cond, then, els } => {
                visit_expr(cond, f);
                visit_block(then, f);
                if let Some(e) = els {
                    visit_block(e, f);
                }
            }
            StmtKind::Switch { on, cases, default } => {
                visit_expr(on, f);
                cases.iter().for_each(|c| visit_block(&c.body, f));
                if let Some(d) = default {
                    visit_block(d, f);
                }
            }
            StmtKind::ForOf { iter, body, .. } => {
                visit_expr(iter, f);
                visit_block(body, f);
            }
            StmtKind::ForRange { start, end, body, .. } => {
                visit_expr(start, f);
                visit_expr(end, f);
                visit_block(body, f);
            }
            StmtKind::While { cond, body, .. } => {
                visit_expr(cond, f);
                visit_block(body, f);
            }
            StmtKind::Return(e) | StmtKind::Expr(e) | StmtKind::Throw(e) => visit_expr(e, f),
            StmtKind::Try { body, catch, finally } => {
                visit_block(body, f);
                if let Some(c) = catch {
                    visit_block(&c.body, f);
                }
                if let Some(x) = finally {
                    visit_block(x, f);
                }
            }
            StmtKind::Break | StmtKind::Continue => {}
        }
    }
}

fn visit_expr(e: &Expr, f: &mut dyn FnMut(&Expr)) {
    f(e);
    if let ExprKind::Lambda { body, .. } = &e.kind {
        match body {
            LambdaBody::Expr(x) => visit_expr(x, f),
            LambdaBody::Block(b) => visit_block(b, f),
        }
        return;
    }
    let mut kids = Vec::new();
    children(e, &mut kids);
    for k in kids {
        visit_expr(k, f);
    }
}

/// Whether the function body uses `p` in a way that keeps or gives away the value.
fn consumed(body: &Block, p: &str, table: &Table) -> bool {
    for s in body {
        let hit = match &s.kind {
            StmtKind::Let { value, .. } => uses_owned(value, p, false, table),
            StmtKind::Assign { name, value, .. } => name == p || uses_owned(value, p, false, table),
            StmtKind::If { cond, then, els } => {
                uses_owned(cond, p, false, table)
                    || consumed(then, p, table)
                    || els.as_ref().is_some_and(|e| consumed(e, p, table))
            }
            // `switch` borrows the tested value
            StmtKind::Switch { on, cases, default } => {
                uses_owned(on, p, true, table)
                    || cases.iter().any(|c| consumed(&c.body, p, table))
                    || default.as_ref().is_some_and(|d| consumed(d, p, table))
            }
            StmtKind::ForOf { pat, iter, body } => {
                let shadow = match pat {
                    ForPat::One(n) => n == p,
                    ForPat::Pair(k, v) => k == p || v == p,
                };
                shadow || uses_owned(iter, p, false, table) || consumed(body, p, table)
            }
            StmtKind::ForRange { start, end, body, .. } => {
                uses_owned(start, p, false, table) || uses_owned(end, p, false, table) || consumed(body, p, table)
            }
            StmtKind::While { cond, body, .. } => uses_owned(cond, p, false, table) || consumed(body, p, table),
            StmtKind::Return(e) | StmtKind::Expr(e) | StmtKind::Throw(e) => uses_owned(e, p, false, table),
            StmtKind::Try { body, catch, finally } => {
                consumed(body, p, table)
                    || catch.as_ref().is_some_and(|c| consumed(&c.body, p, table))
                    || finally.as_ref().is_some_and(|f| consumed(f, p, table))
            }
            StmtKind::Break | StmtKind::Continue => false,
        };
        if hit {
            return true;
        }
    }
    false
}

/// Whether `e` uses `p` as an owned value. `borrowed` says the parent only reads `e`'s value.
fn uses_owned(e: &Expr, p: &str, borrowed: bool, table: &Table) -> bool {
    let any = |xs: &[Expr]| xs.iter().any(|x| uses_owned(x, p, false, table));
    match &e.kind {
        ExprKind::Var(x) => x == p && !borrowed,
        // a field read borrows its base
        ExprKind::Field(b, _) => uses_owned(b, p, true, table),
        ExprKind::Index(a, i) => uses_owned(a, p, true, table) || uses_owned(i, p, false, table),
        ExprKind::StdCall { name, args, .. } if READS_FIRST.contains(&name.as_str()) => {
            args.first().is_some_and(|a| uses_owned(a, p, true, table)) || any(&args[args.len().min(1)..])
        }
        ExprKind::Call { name, args, .. } => match table.get(name) {
            Some(flags) => {
                args.iter().enumerate().any(|(i, a)| uses_owned(a, p, flags.get(i).copied().unwrap_or(false), table))
            }
            None => any(args),
        },
        // an arrow function is inlined where it is used: any mention of `p` in it is a use
        ExprKind::Lambda { .. } => {
            let mut m = BTreeMap::new();
            count_vars(e, &mut m);
            m.contains_key(p)
        }
        _ => {
            let mut kids = Vec::new();
            children(e, &mut kids);
            kids.into_iter().any(|k| uses_owned(k, p, false, table))
        }
    }
}
