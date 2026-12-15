//! Function values (closures). The checker turns an arrow function used as a value into
//! `ExprKind::FnValue` with the enclosing locals it reads (`captures`). A closure holds the
//! values the captured variables had when it was made; TS reads the variables when it runs.
//! The two agree because a captured variable cannot change after that point (MARMOT-E218,
//! `capture_changes`) and the function itself cannot change it (E210). Before native code,
//! `lift` turns each `FnValue` into a top-level function whose first parameters are the
//! captured values, and a `Closure` expression that makes the value.

use std::collections::{BTreeMap, BTreeSet};

use crate::diag::{Diagnostic, Span};
use crate::ir::*;
use crate::program::Program;

// ---------- free variables ----------

/// Names a lambda reads from outside itself (its parameters and locals excluded).
pub fn free_vars(lambda: &Expr) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut scope = Scope::default();
    scope.expr(lambda, &mut out);
    out
}

#[derive(Default)]
struct Scope {
    bound: Vec<BTreeSet<String>>,
}

impl Scope {
    fn is_bound(&self, n: &str) -> bool {
        self.bound.iter().any(|s| s.contains(n))
    }
    fn bind(&mut self, n: &str) {
        if let Some(s) = self.bound.last_mut() {
            s.insert(n.to_string());
        }
    }
    fn use_name(&self, n: &str, out: &mut BTreeSet<String>) {
        if !self.is_bound(n) {
            out.insert(n.to_string());
        }
    }
    fn block(&mut self, b: &[Stmt], out: &mut BTreeSet<String>) {
        self.bound.push(BTreeSet::new());
        for s in b {
            self.stmt(s, out);
        }
        self.bound.pop();
    }
    fn stmt(&mut self, s: &Stmt, out: &mut BTreeSet<String>) {
        match &s.kind {
            StmtKind::Let { name, value, .. } => {
                // a `const f = (…) => … f(…)` names itself
                self.bind(name);
                self.expr(value, out);
            }
            StmtKind::Assign { name, value, .. } => {
                self.use_name(name, out);
                self.expr(value, out);
            }
            StmtKind::If { cond, then, els } => {
                self.expr(cond, out);
                self.block(then, out);
                if let Some(e) = els {
                    self.block(e, out);
                }
            }
            StmtKind::Switch { on, cases, default } => {
                self.expr(on, out);
                for c in cases {
                    self.block(&c.body, out);
                }
                if let Some(d) = default {
                    self.block(d, out);
                }
            }
            StmtKind::ForOf { pat, iter, body } => {
                self.expr(iter, out);
                self.bound.push(BTreeSet::new());
                match pat {
                    ForPat::One(n) => self.bind(n),
                    ForPat::Pair(k, v) => {
                        self.bind(k);
                        self.bind(v);
                    }
                }
                self.block(body, out);
                self.bound.pop();
            }
            StmtKind::ForRange { var, start, end, body } => {
                self.expr(start, out);
                self.bound.push(BTreeSet::new());
                self.bind(var);
                self.expr(end, out);
                self.block(body, out);
                self.bound.pop();
            }
            StmtKind::While { cond, body, .. } => {
                self.expr(cond, out);
                self.block(body, out);
            }
            StmtKind::Return(e) | StmtKind::Expr(e) | StmtKind::Throw(e) => self.expr(e, out),
            StmtKind::Try { body, catch, finally } => {
                self.block(body, out);
                if let Some(c) = catch {
                    self.bound.push(BTreeSet::new());
                    self.bind(&c.name);
                    self.block(&c.body, out);
                    self.bound.pop();
                }
                if let Some(f) = finally {
                    self.block(f, out);
                }
            }
            StmtKind::Break | StmtKind::Continue => {}
        }
    }
    fn expr(&mut self, e: &Expr, out: &mut BTreeSet<String>) {
        match &e.kind {
            ExprKind::Var(n) => self.use_name(n, out),
            ExprKind::Lambda { params, body, .. } => {
                self.bound.push(params.iter().map(|p| p.name.clone()).collect());
                match body {
                    LambdaBody::Expr(x) => self.expr(x, out),
                    LambdaBody::Block(b) => self.block(b, out),
                }
                self.bound.pop();
            }
            ExprKind::FnValue { lambda, .. } => self.expr(lambda, out),
            _ => each_child(e, &mut |c| self.expr(c, out)),
        }
    }
}

/// The direct sub-expressions of `e` (not lambda bodies).
pub fn each_child(e: &Expr, f: &mut dyn FnMut(&Expr)) {
    match &e.kind {
        ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Str(_) | ExprKind::Bool(_) | ExprKind::Regex { .. } => {}
        ExprKind::Var(_) | ExprKind::Lambda { .. } => {}
        ExprKind::Template { exprs, .. } => exprs.iter().for_each(f),
        ExprKind::Field(x, _) | ExprKind::Unary(_, x) => f(x),
        ExprKind::Index(a, b) | ExprKind::Binary(_, a, b) => {
            f(a);
            f(b);
        }
        ExprKind::Call { args, .. } | ExprKind::StdCall { args, .. } => args.iter().for_each(f),
        ExprKind::Method { recv, args, .. } => {
            f(recv);
            args.iter().for_each(f);
        }
        ExprKind::Record(fs) => fs.iter().for_each(|x| match x {
            RecField::Field(_, v) | RecField::Spread(v) => f(v),
        }),
        ExprKind::Array(xs) => xs.iter().for_each(|x| match x {
            ArrElem::Item(v) | ArrElem::Spread(v) => f(v),
        }),
        ExprKind::Cond(a, b, c) => {
            f(a);
            f(b);
            f(c);
        }
        ExprKind::Apply { callee, args } => {
            f(callee);
            args.iter().for_each(f);
        }
        ExprKind::FnValue { lambda, .. } => f(lambda),
        ExprKind::Closure { captures, .. } => captures.iter().for_each(f),
    }
}

/// Calls `f` on each expression written directly in a statement of `b`, at any depth of
/// blocks (not inside expressions).
pub fn for_each_stmt_expr<'a>(b: &'a [Stmt], f: &mut dyn FnMut(&'a Expr)) {
    for s in b {
        match &s.kind {
            StmtKind::Let { value, .. }
            | StmtKind::Assign { value, .. }
            | StmtKind::Return(value)
            | StmtKind::Expr(value)
            | StmtKind::Throw(value) => f(value),
            StmtKind::If { cond, then, els } => {
                f(cond);
                for_each_stmt_expr(then, f);
                if let Some(e) = els {
                    for_each_stmt_expr(e, f);
                }
            }
            StmtKind::Switch { on, cases, default } => {
                f(on);
                for c in cases {
                    for_each_stmt_expr(&c.body, f);
                }
                if let Some(d) = default {
                    for_each_stmt_expr(d, f);
                }
            }
            StmtKind::ForOf { iter, body, .. } => {
                f(iter);
                for_each_stmt_expr(body, f);
            }
            StmtKind::ForRange { start, end, body, .. } => {
                f(start);
                f(end);
                for_each_stmt_expr(body, f);
            }
            StmtKind::While { cond, body, .. } => {
                f(cond);
                for_each_stmt_expr(body, f);
            }
            StmtKind::Try { body, catch, finally } => {
                for_each_stmt_expr(body, f);
                if let Some(c) = catch {
                    for_each_stmt_expr(&c.body, f);
                }
                if let Some(x) = finally {
                    for_each_stmt_expr(x, f);
                }
            }
            StmtKind::Break | StmtKind::Continue => {}
        }
    }
}

/// Calls `f` on each statement of `b`, at any depth of blocks (not inside expressions).
pub fn for_each_stmt<'a>(b: &'a [Stmt], f: &mut dyn FnMut(&'a Stmt)) {
    for s in b {
        f(s);
        match &s.kind {
            StmtKind::If { then, els, .. } => {
                for_each_stmt(then, f);
                if let Some(e) = els {
                    for_each_stmt(e, f);
                }
            }
            StmtKind::Switch { cases, default, .. } => {
                for c in cases {
                    for_each_stmt(&c.body, f);
                }
                if let Some(d) = default {
                    for_each_stmt(d, f);
                }
            }
            StmtKind::ForOf { body, .. } | StmtKind::ForRange { body, .. } | StmtKind::While { body, .. } => {
                for_each_stmt(body, f)
            }
            StmtKind::Try { body, catch, finally } => {
                for_each_stmt(body, f);
                if let Some(c) = catch {
                    for_each_stmt(&c.body, f);
                }
                if let Some(x) = finally {
                    for_each_stmt(x, f);
                }
            }
            _ => {}
        }
    }
}

/// Every name bound in `b` (variables, loop variables, `catch` names, arrow function
/// parameters), at any depth.
pub fn bound_names(b: &[Stmt], out: &mut BTreeSet<String>) {
    fn expr(e: &Expr, out: &mut BTreeSet<String>) {
        if let ExprKind::Lambda { params, body, .. } = &e.kind {
            out.extend(params.iter().map(|p| p.name.clone()));
            match body {
                LambdaBody::Expr(x) => expr(x, out),
                LambdaBody::Block(b) => bound_names(b, out),
            }
        }
        each_child(e, &mut |c| expr(c, out));
    }
    for s in b {
        match &s.kind {
            StmtKind::Let { name, value, .. } => {
                out.insert(name.clone());
                expr(value, out);
            }
            StmtKind::Assign { value, .. }
            | StmtKind::Return(value)
            | StmtKind::Expr(value)
            | StmtKind::Throw(value) => expr(value, out),
            StmtKind::If { cond, then, els } => {
                expr(cond, out);
                bound_names(then, out);
                if let Some(e) = els {
                    bound_names(e, out);
                }
            }
            StmtKind::Switch { on, cases, default } => {
                expr(on, out);
                for c in cases {
                    bound_names(&c.body, out);
                }
                if let Some(d) = default {
                    bound_names(d, out);
                }
            }
            StmtKind::ForOf { pat, iter, body } => {
                match pat {
                    ForPat::One(n) => {
                        out.insert(n.clone());
                    }
                    ForPat::Pair(k, v) => {
                        out.insert(k.clone());
                        out.insert(v.clone());
                    }
                }
                expr(iter, out);
                bound_names(body, out);
            }
            StmtKind::ForRange { var, start, end, body } => {
                out.insert(var.clone());
                expr(start, out);
                expr(end, out);
                bound_names(body, out);
            }
            StmtKind::While { cond, body, .. } => {
                expr(cond, out);
                bound_names(body, out);
            }
            StmtKind::Try { body, catch, finally } => {
                bound_names(body, out);
                if let Some(c) = catch {
                    out.insert(c.name.clone());
                    bound_names(&c.body, out);
                }
                if let Some(f) = finally {
                    bound_names(f, out);
                }
            }
            StmtKind::Break | StmtKind::Continue => {}
        }
    }
}

/// `me(args)` inside a closure's own body as a call of the function `as_name` (for the
/// termination check, which follows calls by name).
pub fn calls_to_self(b: &mut Block, me: &str, as_name: &str) {
    let mut rw = SelfRef {
        me: me.to_string(),
        func: as_name,
        caps: Vec::new(),
        targs: &[],
        fn_ty: Ty::Unknown,
        shadow: Vec::new(),
    };
    rw.block(b);
}

// ---------- E218: a captured variable does not change afterwards ----------

struct Decl {
    name: String,
    /// Loops around the declaration.
    loops: Vec<u32>,
}

struct Use {
    decl: usize,
    span: Span,
    loops: Vec<u32>,
    /// a change in place (`xs.push(x)`), not a rebinding
    in_place: bool,
    /// the captured value may hold a function value
    holds_fn: bool,
}

#[derive(Default)]
struct Changes<'a> {
    has_fn: Option<&'a dyn Fn(&Ty) -> bool>,
    decls: Vec<Decl>,
    scopes: Vec<BTreeMap<String, usize>>,
    loops: Vec<u32>,
    next_loop: u32,
    captures: Vec<Use>,
    changes: Vec<Use>,
}

/// MARMOT-E218: a variable a closure captured is changed in place after the closure was made,
/// or in a loop that also makes the closure and that the variable lives outside of. TS's
/// closure would see the changed array, and so would any other name holding it. A rebinding
/// is fine: the variable is then kept in a cell both share (`cells`), unless it holds a
/// function value (`has_fn`).
pub fn capture_changes(f: &FnDef, has_fn: &dyn Fn(&Ty) -> bool) -> Vec<Diagnostic> {
    let mut c = Changes { has_fn: Some(has_fn), ..Changes::default() };
    c.scopes.push(BTreeMap::new());
    for p in &f.params {
        c.declare(&p.name);
    }
    c.block(&f.body);
    let mut out = Vec::new();
    for ch in &c.changes {
        let hit = c.captures.iter().find(|cap| {
            cap.decl == ch.decl
                && (ch.span.start >= cap.span.end
                    || cap.loops.iter().any(|l| ch.loops.contains(l) && !c.decls[cap.decl].loops.contains(l)))
        });
        let Some(hit) = hit else { continue };
        if !ch.in_place && !hit.holds_fn {
            continue;
        }
        let name = &c.decls[ch.decl].name;
        out.push(
            Diagnostic::new(
                "MARMOT-E218",
                ch.span,
                format!("`{name}` is changed here, but a function value captured it before; in TS that function would see the change"),
            )
            .ts("A closure reads the variable itself, so it sees every later change.")
            .hint("A function value keeps the value the variable had when the function was made. Copy it into a const and capture the copy, or make the function after the last change.")
            .fix(format!("const {name}Now = {name};  then use {name}Now inside the arrow function")),
        );
    }
    out.sort_by_key(|d| (d.span.start, d.span.end));
    out.dedup_by(|a, b| a.span == b.span);
    out
}

impl Changes<'_> {
    fn declare(&mut self, name: &str) {
        self.decls.push(Decl { name: name.to_string(), loops: self.loops.clone() });
        let id = self.decls.len() - 1;
        if let Some(s) = self.scopes.last_mut() {
            s.insert(name.to_string(), id);
        }
    }
    fn find(&self, name: &str) -> Option<usize> {
        self.scopes.iter().rev().find_map(|s| s.get(name).copied())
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
    fn block(&mut self, b: &[Stmt]) {
        self.in_scope(|c| {
            for s in b {
                c.stmt(s);
            }
        });
    }
    fn stmt(&mut self, s: &Stmt) {
        match &s.kind {
            StmtKind::Let { name, value, .. } => {
                self.declare(name);
                self.expr(value);
            }
            StmtKind::Assign { name, value, mutation } => {
                self.expr(value);
                if let Some(d) = self.find(name) {
                    let loops = self.loops.clone();
                    self.changes.push(Use { decl: d, span: s.span, loops, in_place: *mutation, holds_fn: false });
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
            StmtKind::ForOf { pat, iter, body } => {
                self.expr(iter);
                self.in_loop(|c| {
                    c.in_scope(|c| {
                        match pat {
                            ForPat::One(n) => c.declare(n),
                            ForPat::Pair(k, v) => {
                                c.declare(k);
                                c.declare(v);
                            }
                        }
                        c.block(body);
                    })
                });
            }
            StmtKind::ForRange { var, start, end, body } => {
                self.expr(start);
                self.in_loop(|c| {
                    c.in_scope(|c| {
                        c.declare(var);
                        c.expr(end);
                        c.block(body);
                    })
                });
            }
            StmtKind::While { cond, body, .. } => self.in_loop(|c| {
                c.expr(cond);
                c.block(body);
            }),
            StmtKind::Return(e) | StmtKind::Expr(e) | StmtKind::Throw(e) => self.expr(e),
            StmtKind::Try { body, catch, finally } => {
                self.block(body);
                if let Some(cl) = catch {
                    self.in_scope(|c| {
                        c.declare(&cl.name);
                        c.block(&cl.body);
                    });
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
            ExprKind::FnValue { lambda, captures, .. } => {
                for (n, t) in captures {
                    if let Some(d) = self.find(n) {
                        let holds_fn = self.has_fn.is_none_or(|h| h(t));
                        let loops = self.loops.clone();
                        self.captures.push(Use { decl: d, span: e.span, loops, in_place: false, holds_fn });
                    }
                }
                self.expr(lambda);
            }
            // an arrow function's body may run many times (a loop of its own)
            ExprKind::Lambda { params, body, .. } => self.in_loop(|c| {
                c.in_scope(|c| {
                    for p in params {
                        c.declare(&p.name);
                    }
                    match body {
                        LambdaBody::Expr(x) => c.expr(x),
                        LambdaBody::Block(b) => c.block(b),
                    }
                })
            }),
            _ => each_child(e, &mut |x| self.expr(x)),
        }
    }
}

// ---------- lifting closures to top-level functions ----------

/// The program as native code wants it: each `FnValue` becomes a top-level function (named
/// `enclosing@n`) taking the captured values first and a `Closure` that makes the value, and
/// `try … finally` becomes `try … catch` (see `split_finally`).
pub fn lift(prog: &Program) -> Program {
    let mut p = prog.clone();
    crate::cells::rewrite(&mut p);
    for m in 0..p.modules.len() {
        let file = p.files[m].id.clone();
        let mut lifted = Vec::new();
        let mut items = std::mem::take(&mut p.modules[m].items);
        for it in items.iter_mut() {
            match it {
                Item::Fn(f) => {
                    let mut cx = Lifter {
                        file: &file,
                        enclosing: f.name.clone(),
                        tparams: f.tparams.clone(),
                        n: 0,
                        out: &mut lifted,
                    };
                    cx.block(&mut f.body);
                }
                Item::Const(c) => {
                    let mut cx =
                        Lifter { file: &file, enclosing: c.name.clone(), tparams: Vec::new(), n: 0, out: &mut lifted };
                    cx.expr(&mut c.value);
                }
                Item::Type(_) => {}
            }
        }
        items.extend(lifted.into_iter().map(Item::Fn));
        p.modules[m].items = items;
    }
    p
}

struct Lifter<'a> {
    file: &'a str,
    enclosing: String,
    tparams: Vec<String>,
    n: usize,
    out: &'a mut Vec<FnDef>,
}

impl Lifter<'_> {
    fn block(&mut self, b: &mut Block) {
        let mut i = 0;
        while i < b.len() {
            self.stmt(&mut b[i]);
            if let Some(more) = split_finally(&mut b[i]) {
                let n = more.len();
                for (k, s) in more.into_iter().enumerate() {
                    b.insert(i + 1 + k, s);
                }
                i += n;
            }
            i += 1;
        }
    }

    fn stmt(&mut self, s: &mut Stmt) {
        match &mut s.kind {
            StmtKind::Let { value, .. }
            | StmtKind::Assign { value, .. }
            | StmtKind::Return(value)
            | StmtKind::Expr(value)
            | StmtKind::Throw(value) => self.expr(value),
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
            StmtKind::ForOf { iter, body, .. } => {
                self.expr(iter);
                self.block(body);
            }
            StmtKind::ForRange { start, end, body, .. } => {
                self.expr(start);
                self.expr(end);
                self.block(body);
            }
            StmtKind::While { cond, body, .. } => {
                self.expr(cond);
                self.block(body);
            }
            StmtKind::Try { body, catch, finally } => {
                self.block(body);
                if let Some(c) = catch {
                    self.block(&mut c.body);
                }
                if let Some(f) = finally {
                    self.block(f);
                }
            }
            StmtKind::Break | StmtKind::Continue => {}
        }
    }

    fn expr(&mut self, e: &mut Expr) {
        // inner closures first: their captures are plain variables here
        crate::check::for_each_child(e, &mut |c| self.expr(c));
        if let ExprKind::Lambda { body: LambdaBody::Block(b), .. } = &mut e.kind {
            self.block(b);
        }
        let ExprKind::FnValue { lambda, captures, self_name } = &mut e.kind else { return };
        let ExprKind::Lambda { params, ret, body } = &mut lambda.kind else { return };
        let local = format!("{}@{}", self.enclosing, self.n);
        self.n += 1;
        let func = format!("{}{QUAL}{local}", self.file);
        let targs: Vec<Ty> = self.tparams.iter().map(|t| Ty::Param(t.clone())).collect();
        let cap_vars = |span: Span| -> Vec<Expr> {
            captures.iter().map(|(n, t)| Expr { kind: ExprKind::Var(n.clone()), span, ty: t.clone() }).collect()
        };
        let mut fbody = match std::mem::replace(body, LambdaBody::Block(Vec::new())) {
            LambdaBody::Block(b) => b,
            LambdaBody::Expr(x) => {
                let span = x.span;
                vec![Stmt { kind: StmtKind::Return(*x), span }]
            }
        };
        if let Some(me) = self_name.clone() {
            let span = lambda.span;
            let fn_ty = lambda.ty.clone();
            let mut rw = SelfRef { me, func: &func, caps: cap_vars(span), targs: &targs, fn_ty, shadow: Vec::new() };
            rw.block(&mut fbody);
        }
        let mut ps: Vec<Param> =
            captures.iter().map(|(n, t)| Param { name: n.clone(), ty: t.clone(), span: lambda.span }).collect();
        ps.extend(params.iter().map(|p| Param {
            name: p.name.clone(),
            ty: p.ty.clone().unwrap_or(Ty::Unknown),
            span: p.span,
        }));
        self.out.push(FnDef {
            name: local,
            tparams: self.tparams.clone(),
            exported: false,
            params: ps,
            ret: ret.clone().unwrap_or(Ty::Unknown),
            body: fbody,
            external: false,
            span: lambda.span,
        });
        e.kind = ExprKind::Closure { func, captures: cap_vars(e.span), targs };
    }
}

/// Inside a lifted `const f = (…) => …` that names itself: `f(x)` calls the lifted function
/// directly (with the captured values), and `f` as a value is a new closure of it.
struct SelfRef<'a> {
    me: String,
    func: &'a str,
    caps: Vec<Expr>,
    targs: &'a [Ty],
    fn_ty: Ty,
    /// Scopes where a local of the same name hides it.
    shadow: Vec<bool>,
}

impl SelfRef<'_> {
    fn hidden(&self) -> bool {
        self.shadow.iter().any(|x| *x)
    }
    fn block(&mut self, b: &mut Block) {
        self.shadow.push(false);
        for s in b.iter_mut() {
            if let StmtKind::Let { name, .. } = &s.kind {
                if *name == self.me {
                    *self.shadow.last_mut().expect("scope") = true;
                }
            }
            self.stmt(s);
        }
        self.shadow.pop();
    }
    fn stmt(&mut self, s: &mut Stmt) {
        match &mut s.kind {
            StmtKind::Let { value, .. }
            | StmtKind::Assign { value, .. }
            | StmtKind::Return(value)
            | StmtKind::Expr(value)
            | StmtKind::Throw(value) => self.expr(value),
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
                let hides = match pat {
                    ForPat::One(n) => *n == self.me,
                    ForPat::Pair(k, v) => *k == self.me || *v == self.me,
                };
                self.shadow.push(hides);
                self.block(body);
                self.shadow.pop();
            }
            StmtKind::ForRange { var, start, end, body } => {
                self.expr(start);
                self.shadow.push(*var == self.me);
                self.expr(end);
                self.block(body);
                self.shadow.pop();
            }
            StmtKind::While { cond, body, .. } => {
                self.expr(cond);
                self.block(body);
            }
            StmtKind::Try { body, catch, finally } => {
                self.block(body);
                if let Some(c) = catch {
                    self.shadow.push(c.name == self.me);
                    self.block(&mut c.body);
                    self.shadow.pop();
                }
                if let Some(f) = finally {
                    self.block(f);
                }
            }
            StmtKind::Break | StmtKind::Continue => {}
        }
    }
    fn expr(&mut self, e: &mut Expr) {
        let at = e.span;
        let mine = |x: &Expr, me: &str| matches!(&x.kind, ExprKind::Var(n) if n == me);
        if !self.hidden() {
            if let ExprKind::Apply { callee, args } = &mut e.kind {
                if mine(callee, &self.me) {
                    let mut all: Vec<Expr> = self.caps.iter().map(|c| Expr { span: at, ..c.clone() }).collect();
                    all.append(args);
                    for a in all.iter_mut() {
                        self.expr(a);
                    }
                    e.kind = ExprKind::Call { name: self.func.to_string(), args: all, targs: self.targs.to_vec() };
                    return;
                }
            }
            if mine(e, &self.me) {
                let captures = self.caps.iter().map(|c| Expr { span: at, ..c.clone() }).collect();
                e.kind = ExprKind::Closure { func: self.func.to_string(), captures, targs: self.targs.to_vec() };
                e.ty = self.fn_ty.clone();
                return;
            }
        }
        match &mut e.kind {
            ExprKind::Lambda { params, body, .. } => {
                let hides = params.iter().any(|p| p.name == self.me);
                self.shadow.push(hides);
                match body {
                    LambdaBody::Expr(x) => self.expr(x),
                    LambdaBody::Block(b) => self.block(b),
                }
                self.shadow.pop();
            }
            _ => crate::check::for_each_child(e, &mut |c| self.expr(c)),
        }
    }
}

/// `try { A } catch (e) { B } finally { C }` → `try { try { A } catch (e) { B } } catch (#f) {
/// C; throw #f; }` followed by `C` (returned, to put after the statement). `return`, `break`
/// and `continue` cannot leave a `try` with `finally` (MARMOT-E102), so the two agree.
fn split_finally(s: &mut Stmt) -> Option<Vec<Stmt>> {
    let StmtKind::Try { body, catch, finally } = &mut s.kind else { return None };
    let fin = finally.take()?;
    let span = s.span;
    let inner = match catch.take() {
        Some(c) => {
            vec![Stmt { kind: StmtKind::Try { body: std::mem::take(body), catch: Some(c), finally: None }, span }]
        }
        None => std::mem::take(body),
    };
    let name = format!("#finally{}", span.start);
    let err_ty = crate::errors::error_ty();
    let mut handler = fin.clone();
    handler.push(Stmt { kind: StmtKind::Throw(Expr { kind: ExprKind::Var(name.clone()), span, ty: err_ty }), span });
    s.kind = StmtKind::Try { body: inner, catch: Some(CatchClause { name, body: handler, span }), finally: None };
    Some(fin)
}
