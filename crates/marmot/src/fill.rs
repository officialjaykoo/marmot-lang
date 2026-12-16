//! `for (let i = a; i < b; i++) xs.push(literal);` → one fill (native code generation only).
//!
//! The loop pushes the same scalar literal `b - a` times. Run as written it costs a length check
//! and a store per element; here it is one reservation and one `memset`/`fill`
//! (`#arr.pushN(xs, literal, count)`, runtime `marmot_arr_push_n`). The result is the same array
//! (the literal has no effect and the bounds cannot change, since the body is the push alone).

use crate::ir::*;
use crate::program::Program;

pub fn rewrite(prog: &mut Program) {
    for m in &mut prog.modules {
        for it in &mut m.items {
            if let Item::Fn(f) = it {
                block(&mut f.body);
            }
        }
    }
}

fn block(b: &mut Block) {
    for s in b.iter_mut() {
        match &mut s.kind {
            StmtKind::If { then, els, .. } => {
                block(then);
                if let Some(e) = els {
                    block(e);
                }
            }
            StmtKind::Switch { cases, default, .. } => {
                for c in cases {
                    block(&mut c.body);
                }
                if let Some(d) = default {
                    block(d);
                }
            }
            StmtKind::ForOf { body, .. } | StmtKind::While { body, .. } => block(body),
            StmtKind::Try { body, catch, finally } => {
                block(body);
                if let Some(c) = catch {
                    block(&mut c.body);
                }
                if let Some(f) = finally {
                    block(f);
                }
            }
            StmtKind::ForRange { .. } => {
                if let Some(k) = fill(s) {
                    s.kind = k;
                } else if let StmtKind::ForRange { body, .. } = &mut s.kind {
                    block(body);
                }
            }
            _ => {}
        }
    }
}

/// An expression with no effect that does not read `skip` or the loop variable.
fn plain(e: &Expr, skip: &str, var: &str) -> bool {
    match &e.kind {
        ExprKind::Int(_) => true,
        ExprKind::Var(n) => n != skip && n != var,
        ExprKind::Binary(BinOp::Add | BinOp::Sub, a, b) => plain(a, skip, var) && plain(b, skip, var),
        _ => false,
    }
}

fn fill(s: &Stmt) -> Option<StmtKind> {
    let StmtKind::ForRange { var, start, end, body } = &s.kind else { return None };
    let [only] = body.as_slice() else { return None };
    let StmtKind::Assign { name, value, mutation: true } = &only.kind else { return None };
    let ExprKind::Array(items) = &value.kind else { return None };
    let [ArrElem::Spread(xs), ArrElem::Item(lit)] = items.as_slice() else { return None };
    if !matches!(&xs.kind, ExprKind::Var(n) if n == name) {
        return None;
    }
    if !matches!(lit.kind, ExprKind::Bool(_) | ExprKind::Int(_) | ExprKind::Float(_)) {
        return None;
    }
    if !plain(start, name, var) || !plain(end, name, var) {
        return None;
    }
    let count = Expr {
        kind: ExprKind::Binary(BinOp::Sub, Box::new(end.clone()), Box::new(start.clone())),
        span: s.span,
        ty: Ty::Int,
    };
    let call = Expr {
        kind: ExprKind::StdCall {
            name: "#arr.pushN".into(),
            args: vec![xs.clone(), lit.clone(), count],
            targs: Vec::new(),
        },
        span: value.span,
        ty: value.ty.clone(),
    };
    Some(StmtKind::Assign { name: name.clone(), value: call, mutation: true })
}
