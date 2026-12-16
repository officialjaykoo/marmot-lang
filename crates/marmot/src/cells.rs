//! Captured variables that change: a TS closure shares the variable itself with the function
//! around it, so a change on either side is seen by the other (`let count = 0; const inc = ()
//! => count++;`). A closure normally holds a copy of each value it captures (closures.rs);
//! a `let` that is rebound inside a function value, or after a function value captured it, is
//! instead kept in a *cell* that both share: a record `{ #v: T }` made where the variable is
//! declared, read as `cell.#v` and changed with `#cell.set(cell, value)`, which writes in
//! place (no copy on write, unlike every other value). The rewrite runs after checking, on the
//! checked program, before closures are lifted.
//!
//! A cell never holds a function value (MARMOT-E218): a closure stored in a cell it captures
//! would be a reference cycle, which reference counting never frees. Changing a cell's value
//! in place (`xs.push(x)` inside a function value, or after one captured `xs`) stays refused
//! (E210, E218): another name may hold the same array in TS.

use std::collections::{BTreeMap, BTreeSet};

use crate::closures::{each_child, free_vars};
use crate::ir::*;
use crate::program::Program;

/// The field of a cell record.
pub const CELL_FIELD: &str = "#v";
/// `#cell.set(cell, value)`: writes the value in place.
pub const CELL_SET: &str = "#cell.set";

pub fn cell_ty(t: &Ty) -> Ty {
    Ty::Record(vec![(CELL_FIELD.to_string(), t.clone())])
}

// ---------- before checking: which names may end up in a cell ----------

/// Names of `body` that may be kept in a cell (rebound inside an arrow function that reads
/// them, or rebound after an arrow function that reads them, or in a loop with one). The
/// checker does not narrow these (`x !== undefined`), as TS does not inside closures: a call
/// of the closure may change them at any time. A superset of what `rewrite` puts in cells.
pub fn shared_names(body: &[Stmt]) -> BTreeSet<String> {
    let mut w = Pre::default();
    w.block(body);
    let mut out = BTreeSet::new();
    for (fv, assigned, _, _) in &w.lambdas {
        out.extend(fv.intersection(assigned).cloned());
    }
    for (name, span, loops) in &w.assigns {
        let hit = w.lambdas.iter().any(|(fv, _, lspan, lloops)| {
            fv.contains(name) && (span.start >= lspan.start || lloops.iter().any(|l| loops.contains(l)))
        });
        if hit {
            out.insert(name.clone());
        }
    }
    out
}

type LambdaInfo = (BTreeSet<String>, BTreeSet<String>, crate::diag::Span, Vec<u32>);

#[derive(Default)]
struct Pre {
    /// (free variables, names rebound inside, span, loops around it) of every arrow function
    lambdas: Vec<LambdaInfo>,
    /// (name, span, loops around it) of every rebinding
    assigns: Vec<(String, crate::diag::Span, Vec<u32>)>,
    loops: Vec<u32>,
    next: u32,
}

impl Pre {
    fn block(&mut self, b: &[Stmt]) {
        for s in b {
            self.stmt(s);
        }
    }
    fn in_loop(&mut self, f: impl FnOnce(&mut Self)) {
        self.next += 1;
        self.loops.push(self.next);
        f(self);
        self.loops.pop();
    }
    fn stmt(&mut self, s: &Stmt) {
        match &s.kind {
            StmtKind::Let { value, .. } | StmtKind::Return(value) | StmtKind::Expr(value) | StmtKind::Throw(value) => {
                self.expr(value)
            }
            StmtKind::Assign { name, value, mutation } => {
                self.expr(value);
                if !mutation {
                    self.assigns.push((name.clone(), s.span, self.loops.clone()));
                }
            }
            StmtKind::If { cond, then, els } => {
                self.expr(cond);
                self.block(then);
                if let Some(e) = els {
                    self.block(e);
                }
            }
            StmtKind::Switch { on, cases, default } => {
                self.expr(on);
                for c in cases {
                    self.block(&c.body);
                }
                if let Some(d) = default {
                    self.block(d);
                }
            }
            StmtKind::ForOf { iter, body, .. } => {
                self.expr(iter);
                self.in_loop(|w| w.block(body));
            }
            StmtKind::ForRange { start, end, body, .. } => {
                self.expr(start);
                self.in_loop(|w| {
                    w.expr(end);
                    w.block(body);
                });
            }
            StmtKind::While { cond, body, .. } => self.in_loop(|w| {
                w.expr(cond);
                w.block(body);
            }),
            StmtKind::Try { body, catch, finally } => {
                self.block(body);
                if let Some(c) = catch {
                    self.block(&c.body);
                }
                if let Some(f) = finally {
                    self.block(f);
                }
            }
            StmtKind::Break | StmtKind::Continue => {}
        }
    }
    fn expr(&mut self, e: &Expr) {
        match &e.kind {
            ExprKind::Lambda { body, .. } => {
                let mut assigned = BTreeSet::new();
                if let LambdaBody::Block(b) = body {
                    crate::closures::for_each_stmt(b, &mut |s| {
                        if let StmtKind::Assign { name, mutation: false, .. } = &s.kind {
                            assigned.insert(name.clone());
                        }
                    });
                }
                self.lambdas.push((free_vars(e), assigned, e.span, self.loops.clone()));
                match body {
                    LambdaBody::Expr(x) => self.expr(x),
                    LambdaBody::Block(b) => self.block(b),
                }
            }
            ExprKind::FnValue { lambda, .. } => self.expr(lambda),
            _ => each_child(e, &mut |x| self.expr(x)),
        }
    }
}

// ---------- after checking: the variables in cells, and the rewrite ----------

/// Puts the captured variables that change into cells, in every function of the program.
pub fn rewrite(p: &mut Program) {
    let mut aliases = BTreeMap::new();
    for (m, module) in p.modules.iter().enumerate() {
        for it in &module.items {
            if let Item::Type(t) = it {
                aliases.insert(p.qualify(m, &t.name), t.ty.clone());
            }
        }
    }
    let alias = |n: &str| aliases.get(n).cloned().or_else(|| crate::std::std_type(n));
    for m in p.modules.iter_mut() {
        for it in m.items.iter_mut() {
            if let Item::Fn(f) = it {
                rewrite_fn(f, &alias);
            }
        }
    }
}

fn rewrite_fn(f: &mut FnDef, alias: &dyn Fn(&str) -> Option<Ty>) {
    let mut a = Walk::default();
    a.scopes.push(BTreeMap::new());
    for p in &f.params {
        a.declare(&p.name, false, None);
    }
    a.block(&mut f.body);
    let boxed = a.boxed(alias);
    if boxed.is_empty() {
        return;
    }
    let mut w = Walk { boxed, rewrite: true, ..Walk::default() };
    w.scopes.push(BTreeMap::new());
    for p in &f.params {
        w.declare(&p.name, false, None);
    }
    w.block(&mut f.body);
}

struct Decl {
    rebindable: bool,
    ty: Option<Ty>,
    loops: Vec<u32>,
    lambda: u32,
}

struct Use {
    decl: usize,
    span: crate::diag::Span,
    loops: Vec<u32>,
    lambda: u32,
}

#[derive(Default)]
struct Walk {
    decls: Vec<Decl>,
    scopes: Vec<BTreeMap<String, usize>>,
    loops: Vec<u32>,
    next_loop: u32,
    lambda: u32,
    captures: Vec<Use>,
    rebinds: Vec<Use>,
    /// in the second walk: the declarations kept in cells
    boxed: BTreeSet<usize>,
    rewrite: bool,
}

impl Walk {
    /// The `let`s captured by a function value and rebound inside one, or after one captured
    /// them (or in a loop that also makes the function value), whose type holds no function.
    fn boxed(&self, alias: &dyn Fn(&str) -> Option<Ty>) -> BTreeSet<usize> {
        let mut out = BTreeSet::new();
        for r in &self.rebinds {
            let d = &self.decls[r.decl];
            if !d.rebindable || d.ty.as_ref().is_none_or(|t| has_fn(t, alias)) {
                continue;
            }
            let inside = r.lambda > d.lambda;
            let after = self.captures.iter().any(|c| {
                c.decl == r.decl
                    && (r.span.start >= c.span.end
                        || c.loops.iter().any(|l| r.loops.contains(l) && !d.loops.contains(l)))
            });
            if inside || after {
                out.insert(r.decl);
            }
        }
        out
    }

    fn declare(&mut self, name: &str, rebindable: bool, ty: Option<Ty>) -> usize {
        self.decls.push(Decl { rebindable, ty, loops: self.loops.clone(), lambda: self.lambda });
        let id = self.decls.len() - 1;
        if let Some(s) = self.scopes.last_mut() {
            s.insert(name.to_string(), id);
        }
        id
    }
    fn find(&self, name: &str) -> Option<usize> {
        self.scopes.iter().rev().find_map(|s| s.get(name).copied())
    }
    fn cell_of(&self, name: &str) -> Option<Ty> {
        let d = self.find(name)?;
        if !self.boxed.contains(&d) {
            return None;
        }
        self.decls[d].ty.clone()
    }
    fn in_scope(&mut self, f: impl FnOnce(&mut Self)) {
        self.scopes.push(BTreeMap::new());
        f(self);
        self.scopes.pop();
    }
    fn in_loop(&mut self, f: impl FnOnce(&mut Self)) {
        self.next_loop += 1;
        self.loops.push(self.next_loop);
        f(self);
        self.loops.pop();
    }
    fn block(&mut self, b: &mut Block) {
        self.in_scope(|w| {
            for s in b.iter_mut() {
                w.stmt(s);
            }
        });
    }
    fn stmt(&mut self, s: &mut Stmt) {
        let span = s.span;
        match &mut s.kind {
            StmtKind::Let { name, rebindable, ty, value } => {
                self.expr(value);
                let id = self.declare(name, *rebindable, ty.clone());
                if self.rewrite && self.boxed.contains(&id) {
                    let t = ty.clone().unwrap_or(Ty::Unknown);
                    let inner = std::mem::replace(value, Expr::new(ExprKind::Bool(false), span));
                    let vspan = inner.span;
                    *value = Expr {
                        kind: ExprKind::Record(vec![RecField::Field(CELL_FIELD.to_string(), inner)]),
                        span: vspan,
                        ty: cell_ty(&t),
                    };
                    *ty = Some(cell_ty(&t));
                }
            }
            StmtKind::Assign { name, value, mutation } => {
                self.expr(value);
                if let Some(d) = self.find(name) {
                    if !*mutation {
                        self.rebinds.push(Use { decl: d, span, loops: self.loops.clone(), lambda: self.lambda });
                    }
                }
                if self.rewrite {
                    if let Some(t) = self.cell_of(name) {
                        let cell = Expr { kind: ExprKind::Var(name.clone()), span, ty: cell_ty(&t) };
                        let v = std::mem::replace(value, Expr::new(ExprKind::Bool(false), span));
                        let call =
                            ExprKind::StdCall { name: CELL_SET.to_string(), args: vec![cell, v], targs: Vec::new() };
                        s.kind = StmtKind::Expr(Expr { kind: call, span, ty: Ty::void() });
                    }
                }
            }
            StmtKind::If { cond, then, els } => {
                self.expr(cond);
                self.block(then);
                if let Some(e) = els {
                    self.block(e);
                }
            }
            StmtKind::Switch { on, cases, default } => {
                self.expr(on);
                for c in cases.iter_mut() {
                    self.block(&mut c.body);
                }
                if let Some(d) = default {
                    self.block(d);
                }
            }
            StmtKind::ForOf { pat, iter, body } => {
                self.expr(iter);
                self.in_loop(|w| {
                    w.in_scope(|w| {
                        match pat {
                            ForPat::One(n) => {
                                w.declare(n, false, None);
                            }
                            ForPat::Pair(k, v) => {
                                w.declare(k, false, None);
                                w.declare(v, false, None);
                            }
                        }
                        w.block(body);
                    })
                });
            }
            StmtKind::ForRange { var, start, end, body } => {
                self.expr(start);
                self.in_loop(|w| {
                    w.in_scope(|w| {
                        w.declare(var, false, None);
                        w.expr(end);
                        w.block(body);
                    })
                });
            }
            StmtKind::While { cond, body, .. } => self.in_loop(|w| {
                w.expr(cond);
                w.block(body);
            }),
            StmtKind::Return(e) | StmtKind::Expr(e) | StmtKind::Throw(e) => self.expr(e),
            StmtKind::Try { body, catch, finally } => {
                self.block(body);
                if let Some(cl) = catch {
                    let name = cl.name.clone();
                    let cb = &mut cl.body;
                    self.in_scope(|w| {
                        w.declare(&name, false, None);
                        w.block(cb);
                    });
                }
                if let Some(f) = finally {
                    self.block(f);
                }
            }
            StmtKind::Break | StmtKind::Continue => {}
        }
    }
    fn expr(&mut self, e: &mut Expr) {
        let span = e.span;
        match &mut e.kind {
            ExprKind::Var(n) => {
                if self.rewrite {
                    if let Some(t) = self.cell_of(n) {
                        let cell = Expr { kind: ExprKind::Var(n.clone()), span, ty: cell_ty(&t) };
                        e.kind = ExprKind::Field(Box::new(cell), CELL_FIELD.to_string());
                    }
                }
            }
            ExprKind::FnValue { lambda, captures, .. } => {
                for (n, t) in captures.iter_mut() {
                    if let Some(d) = self.find(n) {
                        self.captures.push(Use { decl: d, span, loops: self.loops.clone(), lambda: self.lambda });
                    }
                    if self.rewrite {
                        if let Some(ct) = self.cell_of(n) {
                            *t = cell_ty(&ct);
                        }
                    }
                }
                self.expr(lambda);
            }
            // an arrow function's body may run many times (a loop of its own)
            ExprKind::Lambda { params, body, .. } => {
                self.lambda += 1;
                self.in_loop(|w| {
                    w.in_scope(|w| {
                        for p in params.iter() {
                            w.declare(&p.name, false, None);
                        }
                        match body {
                            LambdaBody::Expr(x) => w.expr(x),
                            LambdaBody::Block(b) => w.block(b),
                        }
                    })
                });
                self.lambda -= 1;
            }
            _ => crate::check::for_each_child(e, &mut |x| self.expr(x)),
        }
    }
}

/// Whether a value of type `t` may hold a function value. `alias` gives the body of a named
/// type; generic types and type parameters are assumed to.
pub fn has_fn(t: &Ty, alias: &dyn Fn(&str) -> Option<Ty>) -> bool {
    fn go(t: &Ty, alias: &dyn Fn(&str) -> Option<Ty>, seen: &mut BTreeSet<String>) -> bool {
        match t {
            Ty::Fn(..) | Ty::App(..) | Ty::Param(_) | Ty::Unknown => true,
            Ty::Named(n) => {
                if !seen.insert(n.clone()) {
                    return false;
                }
                alias(n).is_none_or(|b| go(&b, alias, seen))
            }
            Ty::Array(x) | Ty::Option(x) | Ty::Null(x) | Ty::Table(x) | Ty::WorkerScope(x) => go(x, alias, seen),
            Ty::Map(a, b) | Ty::Result(a, b) | Ty::Worker(a, b) | Ty::Coll(_, a, b) => {
                go(a, alias, seen) || go(b, alias, seen)
            }
            Ty::Record(fs) => fs.iter().any(|(_, t)| go(t, alias, seen)),
            Ty::Union(ts) => ts.iter().any(|t| go(t, alias, seen)),
            _ => false,
        }
    }
    go(t, alias, &mut BTreeSet::new())
}
