//! Exceptions: `throw`, `try`/`catch`/`finally` and `class X extends Error`.
//!
//! Only errors are thrown: the built-in `Error` and the classes extending it. Each error class
//! `C` has a record type `C.obj` (its own fields, the inherited ones and a hidden `#class`
//! literal naming the class), and the type `C` is the union of the `.obj` types of `C` and
//! every class below it (the program is closed, so the union is known). `catch (e)` binds an
//! `Error`; `e instanceof C` reads `#class`.

use std::collections::{BTreeMap, BTreeSet};

use crate::diag::{Diagnostic, Span};
use crate::ir::*;
use crate::program::Program;

/// The name of the type of every value `throw` takes and `catch` binds.
pub const ERROR: &str = "Error";
/// The module of built-in declarations (`Error`): no source file has this id (they end in
/// `.marmot.ts`).
pub const STD_ID: &str = "std";
/// The hidden field naming the class of an error value.
pub const CLASS_FIELD: &str = "#class";

/// The program-wide name of the built-in `Error` type.
pub fn error_ty() -> Ty {
    Ty::Named(format!("{STD_ID}{QUAL}{ERROR}"))
}

/// The concrete record type of error class `q` (program-wide name).
pub fn obj_name(q: &str) -> String {
    format!("{q}.obj")
}

/// Whether the program uses errors (so the built-in `Error` is declared): `throw`, `try`,
/// `instanceof`, `new Error`, a class extending another, or the type `Error`.
pub fn needed(p: &Program) -> bool {
    fn ty(t: &Ty) -> bool {
        match t {
            Ty::Named(n) => n == ERROR,
            Ty::App(n, xs) => n == ERROR || xs.iter().any(ty),
            Ty::Array(x) | Ty::Option(x) | Ty::Null(x) | Ty::Table(x) | Ty::WorkerScope(x) => ty(x),
            Ty::Map(a, b) | Ty::Result(a, b) | Ty::Worker(a, b) | Ty::Coll(_, a, b) => ty(a) || ty(b),
            Ty::Record(fs) => fs.iter().any(|(_, x)| ty(x)),
            Ty::Union(xs) => xs.iter().any(ty),
            Ty::Fn(ps, r) => ps.iter().any(ty) || ty(r),
            _ => false,
        }
    }
    fn expr(e: &Expr) -> bool {
        let here = match &e.kind {
            ExprKind::Call { name, .. } => name == &member_name(ERROR, "new"),
            ExprKind::StdCall { name, targs, .. } => name == crate::syntax::INSTANCEOF || targs.iter().any(ty),
            ExprKind::Lambda { params, ret, body } => {
                params.iter().any(|p| p.ty.as_ref().is_some_and(ty))
                    || ret.as_ref().is_some_and(ty)
                    || match body {
                        LambdaBody::Expr(x) => expr(x),
                        LambdaBody::Block(b) => block(b),
                    }
            }
            _ => false,
        };
        let mut hit = here;
        crate::closures::each_child(e, &mut |c| hit |= expr(c));
        hit
    }
    fn block(b: &[Stmt]) -> bool {
        let mut hit = false;
        crate::closures::for_each_stmt_expr(b, &mut |e| hit |= expr(e));
        hit || b.iter().any(|s| match &s.kind {
            StmtKind::Throw(_) | StmtKind::Try { .. } => true,
            StmtKind::Let { ty: Some(t), .. } => ty(t),
            StmtKind::If { then, els, .. } => block(then) || els.as_ref().is_some_and(|e| block(e)),
            StmtKind::Switch { cases, default, .. } => {
                cases.iter().any(|c| block(&c.body)) || default.as_ref().is_some_and(|d| block(d))
            }
            StmtKind::ForOf { body, .. } | StmtKind::ForRange { body, .. } | StmtKind::While { body, .. } => {
                block(body)
            }
            _ => false,
        })
    }
    p.modules.iter().flat_map(|m| m.items.iter()).any(|it| match it {
        Item::Type(t) => ty(&t.ty) || t.class.as_ref().is_some_and(|c| c.parent.is_some()),
        Item::Fn(f) => f.params.iter().any(|x| ty(&x.ty)) || ty(&f.ret) || block(&f.body),
        Item::Const(c) => expr(&c.value),
    })
}

/// The built-in module: `class Error { message: string; name: string; constructor(message?: string) }`.
pub fn std_module() -> Module {
    let at = Span::new(0, 0);
    let var = |n: &str| Expr::new(ExprKind::Var(n.into()), at);
    let empty = Expr::new(
        ExprKind::Lambda {
            params: Vec::new(),
            ret: None,
            body: LambdaBody::Expr(Box::new(Expr::new(ExprKind::Str(String::new()), at))),
        },
        at,
    );
    let message = Expr::new(
        ExprKind::StdCall { name: "#nil.or".into(), args: vec![var("message"), empty], targs: Vec::new() },
        at,
    );
    let rec = Expr::new(
        ExprKind::Record(vec![
            RecField::Field("message".into(), message),
            RecField::Field("name".into(), Expr::new(ExprKind::Str(ERROR.into()), at)),
        ]),
        at,
    );
    Module {
        file: STD_ID.into(),
        imports: Vec::new(),
        items: vec![
            Item::Type(TypeDef {
                name: ERROR.into(),
                params: Vec::new(),
                exported: true,
                ty: Ty::record(vec![("message".into(), Ty::Str), ("name".into(), Ty::Str)]),
                class: Some(ClassInfo { implements: Vec::new(), parent: None }),
                extends: Vec::new(),
                members: Vec::new(),
                span: at,
            }),
            Item::Fn(FnDef {
                name: member_name(ERROR, "new"),
                tparams: Vec::new(),
                exported: true,
                params: vec![Param { name: "message".into(), ty: Ty::opt(Ty::Str), span: at }],
                ret: Ty::Named(ERROR.into()),
                body: vec![Stmt { kind: StmtKind::Return(rec), span: at }],
                external: false,
                span: at,
            }),
        ],
    }
}

struct Class {
    m: usize,
    local: String,
    parent: Option<String>,
    own: Vec<(String, Ty)>,
    span: Span,
}

/// Completes the error classes after linking (names are program-wide): their `.obj` record
/// types, the unions, and the constructors (`#super` → the parent's constructor, the
/// inherited fields and `#class` in the result).
pub fn prepare(p: &mut Program) {
    let std_m = p.files.iter().position(|f| f.id == STD_ID);
    let mut classes: BTreeMap<String, Class> = BTreeMap::new();
    for (m, module) in p.modules.iter().enumerate() {
        for it in &module.items {
            let Item::Type(t) = it else { continue };
            let Some(ci) = &t.class else { continue };
            let builtin = Some(m) == std_m && t.name == ERROR;
            if ci.parent.is_none() && !builtin {
                continue;
            }
            let parent = ci.parent.as_ref().map(|(pt, _)| match pt {
                Ty::Named(n) => n.clone(),
                other => other.show(),
            });
            let own = match &t.ty {
                Ty::Record(fs) => fs.clone(),
                _ => Vec::new(),
            };
            classes.insert(p.qualify(m, &t.name), Class { m, local: t.name.clone(), parent, own, span: t.span });
        }
    }
    if classes.is_empty() {
        return;
    }
    // parents must be error classes; no cycles
    let names: BTreeSet<String> = classes.keys().cloned().collect();
    let mut bad = Vec::new();
    for (q, c) in &classes {
        let Some(par) = &c.parent else { continue };
        if !names.contains(par) {
            bad.push((q.clone(), "a class extends only Error or a class that extends Error".to_string()));
            continue;
        }
        let mut at = par.clone();
        for _ in 0..=classes.len() {
            if at == *q {
                bad.push((q.clone(), "classes extend each other in a cycle".to_string()));
                break;
            }
            match classes.get(&at).and_then(|c| c.parent.clone()) {
                Some(next) => at = next,
                None => break,
            }
        }
    }
    let root = std_m.map(|m| p.qualify(m, ERROR));
    for (q, msg) in bad {
        let c = classes.get_mut(&q).expect("class");
        p.diags[c.m].push(Diagnostic::new("MARMOT-E119", c.span, msg).fix("class MyError extends Error { … }"));
        c.parent = root.clone().filter(|r| *r != q);
    }
    let ancestors = |q: &str| -> Vec<String> {
        let mut out = Vec::new();
        let mut at = classes.get(q).and_then(|c| c.parent.clone());
        while let Some(a) = at {
            if out.contains(&a) || !classes.contains_key(&a) {
                break;
            }
            at = classes.get(&a).and_then(|c| c.parent.clone());
            out.push(a);
        }
        out
    };
    // inherited fields first (the root's), then each class's own
    let mut flat: BTreeMap<String, Vec<(String, Ty)>> = BTreeMap::new();
    for q in classes.keys() {
        let mut chain = ancestors(q);
        chain.reverse();
        chain.push(q.clone());
        let mut fields: Vec<(String, Ty)> = Vec::new();
        for a in &chain {
            let c = &classes[a];
            for (f, t) in &c.own {
                if fields.iter().any(|(g, _)| g == f) {
                    if a == q {
                        p.diags[c.m].push(
                            Diagnostic::new(
                                "MARMOT-E214",
                                c.span,
                                format!("field `{f}` is already a field of the parent class"),
                            )
                            .hint("Set it in the constructor instead: this.name = \"MyError\";"),
                        );
                    }
                    continue;
                }
                fields.push((f.clone(), t.clone()));
            }
        }
        flat.insert(q.clone(), fields);
    }
    let descendants = |q: &str| -> Vec<String> {
        classes.keys().filter(|d| *d == q || ancestors(d).iter().any(|a| a == q)).cloned().collect()
    };
    // constructor parameters, parents first (a class without a constructor takes its parent's)
    let mut order: Vec<String> = classes.keys().cloned().collect();
    order.sort_by_key(|q| ancestors(q).len());
    let mut ctor_params: BTreeMap<String, Vec<Param>> = BTreeMap::new();
    for q in &order {
        let c = &classes[q];
        let fname = member_name(&c.local, "new");
        let parent_new = c.parent.as_ref().map(|par| member_name(par, "new"));
        let inherited = c.parent.as_ref().and_then(|par| ctor_params.get(par)).cloned().unwrap_or_default();
        let parent_fields: Vec<String> = c
            .parent
            .as_ref()
            .and_then(|par| flat.get(par))
            .map(|fs| fs.iter().map(|(f, _)| f.clone()).collect())
            .unwrap_or_default();
        let module = &mut p.modules[c.m];
        for it in module.items.iter_mut() {
            let Item::Fn(f) = it else { continue };
            if f.name != fname {
                continue;
            }
            f.ret = Ty::Named(obj_name(q));
            let mut default = false;
            if let Some(Stmt { kind: StmtKind::Let { value, .. }, .. }) = f.body.first_mut() {
                if let ExprKind::Call { name, args, .. } = &mut value.kind {
                    if name == crate::syntax::SUPER_DEFAULT {
                        default = true;
                        *args = inherited.iter().map(|ip| Expr::new(ExprKind::Var(ip.name.clone()), f.span)).collect();
                    }
                    if name == crate::syntax::SUPER || name == crate::syntax::SUPER_DEFAULT {
                        *name = parent_new.clone().unwrap_or_default();
                    }
                }
            }
            if default {
                f.params = inherited.clone();
            }
            if let Some(Stmt { kind: StmtKind::Return(Expr { kind: ExprKind::Record(fields), span, .. }), .. }) =
                f.body.last_mut()
            {
                let span = *span;
                for pf in &parent_fields {
                    if !fields.iter().any(|x| matches!(x, RecField::Field(n, _) if n == pf)) {
                        let sup = Expr::new(ExprKind::Var(crate::syntax::SUPER.into()), span);
                        fields.push(RecField::Field(
                            pf.clone(),
                            Expr::new(ExprKind::Field(Box::new(sup), pf.clone()), span),
                        ));
                    }
                }
                fields.push(RecField::Field(CLASS_FIELD.into(), Expr::new(ExprKind::Str(q.clone()), span)));
            }
            ctor_params.insert(q.clone(), f.params.clone());
        }
    }
    // the types: `C.obj` records and `C` unions
    for (q, c) in &classes {
        let mut fields = flat[q].clone();
        fields.push((CLASS_FIELD.into(), Ty::StrLit(q.clone())));
        let objs: Vec<Ty> = descendants(q).iter().map(|d| Ty::Named(obj_name(d))).collect();
        let module = &mut p.modules[c.m];
        let mut exported = false;
        for it in module.items.iter_mut() {
            if let Item::Type(t) = it {
                if t.name == c.local {
                    t.ty = if objs.len() == 1 { objs[0].clone() } else { Ty::Union(objs.clone()) };
                    exported = t.exported;
                }
            }
        }
        module.items.push(Item::Type(TypeDef {
            name: obj_name(&c.local),
            params: Vec::new(),
            exported,
            ty: Ty::record(fields),
            class: Some(ClassInfo { implements: Vec::new(), parent: None }),
            extends: Vec::new(),
            members: Vec::new(),
            span: c.span,
        }));
    }
}

// ---------- which functions can throw ----------

/// What can throw: user functions (program-wide names), and whether some function value
/// (closure) can, so that calling any function value may.
#[derive(Default, Debug)]
pub struct Throws {
    pub fns: BTreeSet<String>,
    pub closures: bool,
}

impl Throws {
    pub fn any(&self) -> bool {
        self.closures || !self.fns.is_empty()
    }

    /// Can evaluating `e` throw (not counting function values it only makes)?
    pub fn expr(&self, e: &Expr) -> bool {
        match &e.kind {
            ExprKind::Call { name, args, .. } => self.fns.contains(name) || args.iter().any(|a| self.expr(a)),
            ExprKind::Apply { .. } if self.closures => true,
            ExprKind::FnValue { .. } | ExprKind::Closure { .. } => false,
            ExprKind::Lambda { body, .. } => match body {
                LambdaBody::Expr(x) => self.expr(x),
                LambdaBody::Block(b) => self.block(b),
            },
            _ => {
                let mut hit = false;
                crate::closures::each_child(e, &mut |c| hit |= self.expr(c));
                hit
            }
        }
    }

    /// Can running `b` throw out of it?
    pub fn block(&self, b: &[Stmt]) -> bool {
        b.iter().any(|s| match &s.kind {
            StmtKind::Throw(_) => true,
            StmtKind::Let { value, .. }
            | StmtKind::Assign { value, .. }
            | StmtKind::Return(value)
            | StmtKind::Expr(value) => self.expr(value),
            StmtKind::If { cond, then, els } => {
                self.expr(cond) || self.block(then) || els.as_ref().is_some_and(|e| self.block(e))
            }
            StmtKind::Switch { on, cases, default } => {
                self.expr(on)
                    || cases.iter().any(|c| self.block(&c.body))
                    || default.as_ref().is_some_and(|d| self.block(d))
            }
            StmtKind::ForOf { iter, body, .. } => self.expr(iter) || self.block(body),
            StmtKind::ForRange { start, end, body, .. } => self.expr(start) || self.expr(end) || self.block(body),
            StmtKind::While { cond, body, .. } => self.expr(cond) || self.block(body),
            StmtKind::Try { body, catch, finally } => {
                (catch.is_none() && self.block(body))
                    || catch.as_ref().is_some_and(|c| self.block(&c.body))
                    || finally.as_ref().is_some_and(|f| self.block(f))
            }
            StmtKind::Break | StmtKind::Continue => false,
        })
    }
}

/// The bodies of the function values written in `b` (arrow functions used as values).
fn closure_bodies(b: &[Stmt], out: &mut Vec<Expr>) {
    fn expr(e: &Expr, out: &mut Vec<Expr>) {
        if let ExprKind::FnValue { lambda, .. } = &e.kind {
            out.push((**lambda).clone());
        }
        crate::closures::each_child(e, &mut |c| expr(c, out));
        match &e.kind {
            ExprKind::Lambda { body: LambdaBody::Block(b), .. } => closure_bodies(b, out),
            ExprKind::Lambda { body: LambdaBody::Expr(x), .. } => expr(x, out),
            _ => {}
        }
    }
    crate::closures::for_each_stmt_expr(b, &mut |e| expr(e, out));
}

/// Finds what can throw, to a fixed point over calls.
pub fn analyze(p: &Program) -> Throws {
    let mut t = Throws::default();
    let mut fns: Vec<(String, &FnDef)> = Vec::new();
    let mut closures: Vec<Expr> = Vec::new();
    for (m, module) in p.modules.iter().enumerate() {
        for it in &module.items {
            if let Item::Fn(f) = it {
                fns.push((p.qualify(m, &f.name), f));
                closure_bodies(&f.body, &mut closures);
                // a lifted arrow function (`enclosing@n`) is a function value
            }
        }
    }
    loop {
        let mut changed = false;
        for (q, f) in &fns {
            if !t.fns.contains(q) && t.block(&f.body) {
                t.fns.insert(q.clone());
                if q.contains('@') {
                    t.closures = true;
                }
                changed = true;
            }
        }
        if !t.closures && closures.iter().any(|l| t.expr(l)) {
            t.closures = true;
            changed = true;
        }
        if !changed {
            return t;
        }
    }
}

/// An arrow function given to a standard function runs in place, inside the standard
/// function's own work: it may not throw (MARMOT-E102).
pub fn inline_throws(p: &Program, t: &Throws) -> Vec<(usize, Diagnostic)> {
    fn expr(e: &Expr, t: &Throws, out: &mut Vec<Diagnostic>) {
        let (name, args) = match &e.kind {
            ExprKind::StdCall { name, args, .. } => (name.as_str(), args),
            ExprKind::Method { name, args, .. } => (name.as_str(), args),
            _ => ("", &Vec::new()),
        };
        let mut seen = false;
        for a in args.iter() {
            // a sort's compare function is a function value the runtime calls
            let a = match &a.kind {
                ExprKind::FnValue { lambda, .. } if name == "toSorted" => &**lambda,
                _ => a,
            };
            if let ExprKind::Lambda { .. } = &a.kind {
                if !seen && t.expr(a) {
                    seen = true;
                    let shown = name.trim_start_matches('#');
                    out.push(
                        Diagnostic::new(
                            "MARMOT-E102",
                            a.span,
                            format!("this arrow function can throw, but `{shown}` runs it in place"),
                        )
                        .ts("An exception leaves the callback and the call around it.")
                        .hint("Arrow functions given to standard functions (map, filter, ??, ?. …) cannot throw. Write the loop or the condition as statements.")
                        .fix("for (const x of xs) { out.push(f(x)); }  or  const v = m.get(k); const r = v !== undefined ? v : f(k);"),
                    );
                }
            }
        }
        crate::closures::each_child(e, &mut |c| expr(c, t, out));
        match &e.kind {
            ExprKind::Lambda { body: LambdaBody::Block(b), .. } => {
                crate::closures::for_each_stmt_expr(b, &mut |x| expr(x, t, out))
            }
            ExprKind::Lambda { body: LambdaBody::Expr(x), .. } => expr(x, t, out),
            _ => {}
        }
    }
    let mut out = Vec::new();
    if !t.any() {
        return out;
    }
    for (m, module) in p.modules.iter().enumerate() {
        for it in &module.items {
            if let Item::Fn(f) = it {
                let mut ds = Vec::new();
                crate::closures::for_each_stmt_expr(&f.body, &mut |e| expr(e, t, &mut ds));
                out.extend(ds.into_iter().map(|d| (m, d)));
            }
        }
    }
    out
}

// ---------- calls that can throw, at statement level ----------

/// Rewrites each function so that a call that can throw is evaluated only where no value
/// computed for the statement is waiting: as the whole value of a statement, or of a `const`
/// put before it (`f(g(x), h(y))` → `const #t0 = g(x); const #t1 = h(y); f(#t0, #t1)`).
/// Then, when the call throws, the only values to free are local variables. Conditional
/// parts (`&&`, `||`, `?:`) become `if` statements when they need such constants.
pub fn normalize(p: &mut Program, t: &Throws) -> Result<(), String> {
    if !t.any() {
        return Ok(());
    }
    for module in p.modules.iter_mut() {
        for it in module.items.iter_mut() {
            if let Item::Fn(f) = it {
                let mut locals: BTreeSet<String> = f.params.iter().map(|x| x.name.clone()).collect();
                crate::closures::bound_names(&f.body, &mut locals);
                let mut n = Norm { t, n: 0, locals };
                let body = std::mem::take(&mut f.body);
                f.body = n.block(body)?;
            }
        }
    }
    Ok(())
}

struct Norm<'t> {
    t: &'t Throws,
    n: usize,
    locals: BTreeSet<String>,
}

/// `#uninit`: a variable that every branch of the following `if` sets.
pub const UNINIT: &str = "#uninit";

impl Norm<'_> {
    fn fresh(&mut self) -> String {
        self.n += 1;
        let name = format!("#t{}", self.n);
        self.locals.insert(name.clone());
        name
    }

    fn atom(&self, e: &Expr) -> bool {
        match &e.kind {
            ExprKind::Var(x) => self.locals.contains(x),
            ExprKind::Int(_)
            | ExprKind::Float(_)
            | ExprKind::Bool(_)
            | ExprKind::Str(_)
            | ExprKind::Regex { .. }
            | ExprKind::Lambda { .. } => true,
            _ => false,
        }
    }

    /// `const #tN = e;` before, and `#tN` in its place.
    fn hoist(&mut self, e: Expr, pre: &mut Block) -> Expr {
        let name = self.fresh();
        let (span, ty) = (e.span, e.ty.clone());
        pre.push(Stmt {
            kind: StmtKind::Let { name: name.clone(), rebindable: false, ty: Some(ty.clone()), value: e },
            span,
        });
        Expr { kind: ExprKind::Var(name), span, ty }
    }

    fn block(&mut self, b: Block) -> Result<Block, String> {
        let mut out = Vec::with_capacity(b.len());
        for mut s in b {
            let mut pre = Vec::new();
            match &mut s.kind {
                StmtKind::Let { value, .. }
                | StmtKind::Assign { value, .. }
                | StmtKind::Return(value)
                | StmtKind::Expr(value)
                | StmtKind::Throw(value) => self.top(value, &mut pre)?,
                StmtKind::If { cond, then, els } => {
                    self.top(cond, &mut pre)?;
                    *then = self.block(std::mem::take(then))?;
                    if let Some(e) = els {
                        *e = self.block(std::mem::take(e))?;
                    }
                }
                StmtKind::Switch { on, cases, default } => {
                    self.top(on, &mut pre)?;
                    for c in cases.iter_mut() {
                        c.body = self.block(std::mem::take(&mut c.body))?;
                    }
                    if let Some(d) = default {
                        *d = self.block(std::mem::take(d))?;
                    }
                }
                StmtKind::ForOf { iter, body, .. } => {
                    self.top(iter, &mut pre)?;
                    *body = self.block(std::mem::take(body))?;
                }
                StmtKind::ForRange { start, end, body, .. } => {
                    if self.t.expr(end) && !self.atom(start) {
                        let st = std::mem::replace(start, Expr::new(ExprKind::Int(0), s.span));
                        let mut st = st;
                        self.top(&mut st, &mut pre)?;
                        *start = self.hoist(st, &mut pre);
                    } else {
                        self.top(start, &mut pre)?;
                    }
                    self.top(end, &mut pre)?;
                    *body = self.block(std::mem::take(body))?;
                }
                StmtKind::While { cond, body, do_while } => {
                    let mut cpre = Vec::new();
                    self.top(cond, &mut cpre)?;
                    let mut nb = self.block(std::mem::take(body))?;
                    if !cpre.is_empty() {
                        if *do_while {
                            return Err("a do...while condition with several calls that can throw".into());
                        }
                        // `while (c) B` → `while (true) { pre; if (!c) break; B }`
                        let c = std::mem::replace(cond, Expr::new(ExprKind::Bool(true), s.span));
                        let span = c.span;
                        let not = Expr { kind: ExprKind::Unary(UnOp::Not, Box::new(c)), span, ty: Ty::Bool };
                        cpre.push(Stmt {
                            kind: StmtKind::If {
                                cond: not,
                                then: vec![Stmt { kind: StmtKind::Break, span }],
                                els: None,
                            },
                            span,
                        });
                        cpre.extend(nb);
                        nb = cpre;
                        cond.ty = Ty::Bool;
                    }
                    *body = nb;
                }
                StmtKind::Try { body, catch, finally } => {
                    *body = self.block(std::mem::take(body))?;
                    if let Some(c) = catch {
                        c.body = self.block(std::mem::take(&mut c.body))?;
                    }
                    if let Some(f) = finally {
                        *f = self.block(std::mem::take(f))?;
                    }
                }
                StmtKind::Break | StmtKind::Continue => {}
            }
            out.extend(pre);
            out.push(s);
        }
        Ok(out)
    }

    /// `e` is evaluated with no other value of its statement waiting.
    fn top(&mut self, e: &mut Expr, pre: &mut Block) -> Result<(), String> {
        if !self.t.expr(e) {
            return Ok(());
        }
        let span = e.span;
        match &mut e.kind {
            ExprKind::Binary(op @ (BinOp::And | BinOp::Or), a, b) => {
                let and = *op == BinOp::And;
                self.top(a, pre)?;
                let mut bpre = Vec::new();
                self.top(b, &mut bpre)?;
                if bpre.is_empty() {
                    return Ok(());
                }
                // `let #t = a; if (#t) { …; #t = b; }` (`!#t` for `||`)
                let name = self.fresh();
                let a = std::mem::replace(&mut **a, Expr::new(ExprKind::Bool(false), span));
                let b = std::mem::replace(&mut **b, Expr::new(ExprKind::Bool(false), span));
                pre.push(Stmt {
                    kind: StmtKind::Let { name: name.clone(), rebindable: true, ty: Some(Ty::Bool), value: a },
                    span,
                });
                let var = Expr { kind: ExprKind::Var(name.clone()), span, ty: Ty::Bool };
                let cond = if and {
                    var.clone()
                } else {
                    Expr { kind: ExprKind::Unary(UnOp::Not, Box::new(var.clone())), span, ty: Ty::Bool }
                };
                bpre.push(Stmt { kind: StmtKind::Assign { name, value: b, mutation: false }, span });
                pre.push(Stmt { kind: StmtKind::If { cond, then: bpre, els: None }, span });
                *e = var;
            }
            ExprKind::Cond(c, a, b) => {
                self.top(c, pre)?;
                let (mut apre, mut bpre) = (Vec::new(), Vec::new());
                self.top(a, &mut apre)?;
                self.top(b, &mut bpre)?;
                if apre.is_empty() && bpre.is_empty() {
                    return Ok(());
                }
                // `let #t = #uninit; if (c) { …; #t = a; } else { …; #t = b; }`
                let ty = e.ty.clone();
                let ExprKind::Cond(c, a, b) = std::mem::replace(&mut e.kind, ExprKind::Bool(false)) else {
                    unreachable!()
                };
                let name = self.fresh();
                let uninit = Expr {
                    kind: ExprKind::StdCall { name: UNINIT.into(), args: Vec::new(), targs: Vec::new() },
                    span,
                    ty: ty.clone(),
                };
                pre.push(Stmt {
                    kind: StmtKind::Let { name: name.clone(), rebindable: true, ty: Some(ty.clone()), value: uninit },
                    span,
                });
                apre.push(Stmt { kind: StmtKind::Assign { name: name.clone(), value: *a, mutation: false }, span });
                bpre.push(Stmt { kind: StmtKind::Assign { name: name.clone(), value: *b, mutation: false }, span });
                pre.push(Stmt { kind: StmtKind::If { cond: *c, then: apre, els: Some(bpre) }, span });
                *e = Expr { kind: ExprKind::Var(name), span, ty };
            }
            ExprKind::Lambda { .. } => {}
            _ => self.children(e, pre)?,
        }
        Ok(())
    }

    /// The parts of `e`, in order: every part up to the last one that can throw becomes a
    /// local (unless it already is one or a literal).
    fn children(&mut self, e: &mut Expr, pre: &mut Block) -> Result<(), String> {
        let mut flags = Vec::new();
        crate::closures::each_child(e, &mut |c| flags.push(self.t.expr(c)));
        let Some(last) = flags.iter().rposition(|x| *x) else { return Ok(()) };
        let mut i = 0;
        let mut res = Ok(());
        crate::check::for_each_child(e, &mut |c| {
            if i <= last && !self.atom(c) && res.is_ok() {
                let mut x = std::mem::replace(c, Expr::new(ExprKind::Bool(false), c.span));
                res = self.top(&mut x, pre);
                *c = self.hoist(x, pre);
            }
            i += 1;
        });
        res
    }
}

/// The `#class` values of the error class type `t` and the classes below it (`alias` gives
/// the declared type of a name).
pub fn class_ids(t: &Ty, alias: &dyn Fn(&str) -> Option<Ty>) -> Vec<String> {
    fn go(t: &Ty, alias: &dyn Fn(&str) -> Option<Ty>, out: &mut Vec<String>, depth: u32) {
        if depth > 16 {
            return;
        }
        match t {
            Ty::Named(n) => {
                if let Some(b) = alias(n) {
                    go(&b, alias, out, depth + 1);
                }
            }
            Ty::Union(items) => items.iter().for_each(|i| go(i, alias, out, depth + 1)),
            Ty::Record(fs) => {
                if let Some((_, Ty::StrLit(s))) = fs.iter().find(|(n, _)| n == CLASS_FIELD) {
                    out.push(s.clone());
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    go(t, alias, &mut out, 0);
    out.sort();
    out.dedup();
    out
}
