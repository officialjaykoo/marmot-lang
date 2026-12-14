//! Verification on Marmot IR: names and types, Option/Result opening, exhaustive switch, immutability.
//! Fills `Expr::ty`, final `let` types and lambda parameter types for the backend.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::diag::{Diagnostic, Edit, Span};
use crate::ir::*;
use crate::program::{NameKind, Program};
use crate::std::{self as stdlib, Sig};
use crate::syntax::FORBIDDEN_GLOBALS;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VarKind {
    Const,
    Let,
    Param,
    Loop,
    Global,
}

#[derive(Clone, Debug)]
struct VarInfo {
    ty: Ty,
    kind: VarKind,
}

#[derive(Clone, Debug)]
pub struct FnSig {
    pub tparams: Vec<String>,
    pub params: Vec<Ty>,
    pub ret: Ty,
    pub span: Span,
}

/// Facts the later stages (effects, termination, backend) need.
#[derive(Default, Debug)]
pub struct Facts {
    /// caller → (callee, call span), user functions only.
    pub calls: BTreeMap<String, Vec<(String, Span)>>,
    /// Spans of `switch` statements that cover every case (or have `default`).
    pub complete_switches: HashSet<Span>,
}

pub struct Checker {
    /// (module index, diagnostic)
    pub diags: Vec<(usize, Diagnostic)>,
    cur: usize,
    local_fns: HashSet<String>,
    /// Spans of `workers.start(f, …)`: an edge to `f` that is not a call, so a function that
    /// starts itself is not a self-call `decreases` can check (E401 even for itself).
    worker_starts: HashSet<Span>,
    /// Statements to put after the one being checked (`const x = xs.pop();` then the pop).
    pending: Vec<Stmt>,
    /// The statement being checked when it is a call `recv.forEach(…);`: (call span, statement
    /// span), so the error can offer the `for...of` that replaces the statement.
    for_each_stmt: Option<(Span, Span)>,
    types: HashMap<String, Ty>,
    /// Qualified names of class types: their values come only from `new` (nominal).
    classes: HashSet<String>,
    /// Type parameters of generic aliases.
    type_params: HashMap<String, Vec<String>>,
    /// Substitution found by the last `apply_sig` (type arguments of that call).
    last_subst: Vec<Option<Ty>>,
    fns: HashMap<String, FnSig>,
    scopes: Vec<HashMap<String, VarInfo>>,
    /// Return type of the innermost function or lambda; `None` while inferring a lambda.
    ret_stack: Vec<Option<Ty>>,
    lambda_returns: Vec<Vec<Ty>>,
    /// Scope depth where each enclosing arrow function starts.
    lambda_floors: Vec<usize>,
    current_fn: String,
    allowed_cap: Option<Span>,
    in_const_init: bool,
    pub facts: Facts,
}

const MAX_DEPTH: u32 = 64;

/// Variables narrowed to a more precise type.
type Narrows = Vec<(String, Ty)>;

fn is_data_lit(e: &Expr) -> Option<&str> {
    match &e.kind {
        ExprKind::Str(s) => Some(s),
        _ => None,
    }
}

/// A union whose members are all strings (string literals): it has the string methods.
fn is_str_union(t: &Ty) -> bool {
    matches!(t, Ty::Union(items) if items.iter().all(|i| matches!(i, Ty::StrLit(_) | Ty::Str)))
}

pub fn widen(t: &Ty) -> Ty {
    match t {
        Ty::StrLit(_) => Ty::Str,
        Ty::Union(items) if items.iter().all(|i| matches!(i, Ty::StrLit(_) | Ty::Str)) => Ty::Str,
        Ty::Array(inner) => Ty::arr(widen(inner)),
        other => other.clone(),
    }
}

/// Replaces type parameters `names[i]` with `args[i]`.
pub fn subst_params(t: &Ty, names: &[String], args: &[Ty]) -> Ty {
    match t {
        Ty::Param(n) => match names.iter().position(|x| x == n) {
            Some(i) => args.get(i).cloned().unwrap_or(Ty::Unknown),
            None => t.clone(),
        },
        Ty::App(n, xs) => Ty::App(n.clone(), xs.iter().map(|x| subst_params(x, names, args)).collect()),
        Ty::Array(x) => Ty::arr(subst_params(x, names, args)),
        Ty::Option(x) => Ty::opt(subst_params(x, names, args)),
        Ty::Table(x) => Ty::Table(Box::new(subst_params(x, names, args))),
        Ty::Worker(a, b) => Ty::Worker(Box::new(subst_params(a, names, args)), Box::new(subst_params(b, names, args))),
        Ty::Map(a, b) => Ty::map(subst_params(a, names, args), subst_params(b, names, args)),
        Ty::Result(a, b) => Ty::res(subst_params(a, names, args), subst_params(b, names, args)),
        Ty::Record(fs) => Ty::Record(fs.iter().map(|(n, t)| (n.clone(), subst_params(t, names, args))).collect()),
        Ty::Union(ts) => Ty::union(ts.iter().map(|t| subst_params(t, names, args)).collect()),
        Ty::Fn(ps, r) => {
            Ty::fun(ps.iter().map(|p| subst_params(p, names, args)).collect(), subst_params(r, names, args))
        }
        other => other.clone(),
    }
}

/// `x.a.b` as (`x`, [`a`, `b`]).
fn ref_path(e: &Expr) -> Option<(String, Vec<String>)> {
    match &e.kind {
        ExprKind::Var(n) => Some((n.clone(), Vec::new())),
        ExprKind::Field(x, f) => {
            let (n, mut path) = ref_path(x)?;
            path.push(f.clone());
            Some((n, path))
        }
        _ => None,
    }
}

pub fn contains_param(t: &Ty) -> bool {
    match t {
        Ty::Param(_) => true,
        Ty::App(_, xs) | Ty::Union(xs) => xs.iter().any(contains_param),
        Ty::Array(x) | Ty::Option(x) | Ty::Table(x) => contains_param(x),
        Ty::Worker(a, b) => contains_param(a) || contains_param(b),
        Ty::Map(a, b) | Ty::Result(a, b) => contains_param(a) || contains_param(b),
        Ty::Record(fs) => fs.iter().any(|(_, t)| contains_param(t)),
        Ty::Fn(ps, r) => ps.iter().any(contains_param) || contains_param(r),
        _ => false,
    }
}

fn contains_var(t: &Ty) -> bool {
    match t {
        Ty::Var(_) => true,
        Ty::App(_, xs) => xs.iter().any(contains_var),
        Ty::Array(x) | Ty::Option(x) | Ty::Table(x) => contains_var(x),
        Ty::Worker(a, b) => contains_var(a) || contains_var(b),
        Ty::Map(a, b) | Ty::Result(a, b) => contains_var(a) || contains_var(b),
        Ty::Record(fs) => fs.iter().any(|(_, t)| contains_var(t)),
        Ty::Union(ts) => ts.iter().any(contains_var),
        Ty::Fn(ps, r) => ps.iter().any(contains_var) || contains_var(r),
        _ => false,
    }
}

pub fn contains_cap(t: &Ty) -> bool {
    match t {
        Ty::Cap(_) => true,
        Ty::App(_, xs) => xs.iter().any(contains_cap),
        Ty::Array(x) | Ty::Option(x) | Ty::Table(x) => contains_cap(x),
        Ty::Worker(a, b) => contains_cap(a) || contains_cap(b),
        Ty::Map(a, b) | Ty::Result(a, b) => contains_cap(a) || contains_cap(b),
        Ty::Record(fs) => fs.iter().any(|(_, t)| contains_cap(t)),
        Ty::Union(ts) => ts.iter().any(contains_cap),
        Ty::Fn(ps, r) => ps.iter().any(contains_cap) || contains_cap(r),
        _ => false,
    }
}

fn subst(t: &Ty, s: &[Option<Ty>]) -> Ty {
    match t {
        Ty::Var(i) => s.get(*i as usize).cloned().flatten().unwrap_or(Ty::Var(*i)),
        Ty::App(n, xs) => Ty::App(n.clone(), xs.iter().map(|x| subst(x, s)).collect()),
        Ty::Array(x) => Ty::arr(subst(x, s)),
        Ty::Option(x) => Ty::opt(subst(x, s)),
        Ty::Table(x) => Ty::Table(Box::new(subst(x, s))),
        Ty::Worker(a, b) => Ty::Worker(Box::new(subst(a, s)), Box::new(subst(b, s))),
        Ty::Map(a, b) => Ty::map(subst(a, s), subst(b, s)),
        Ty::Result(a, b) => Ty::res(subst(a, s), subst(b, s)),
        Ty::Record(fs) => Ty::Record(fs.iter().map(|(n, t)| (n.clone(), subst(t, s))).collect()),
        Ty::Union(ts) => Ty::union(ts.iter().map(|t| subst(t, s)).collect()),
        Ty::Fn(ps, r) => Ty::fun(ps.iter().map(|p| subst(p, s)).collect(), subst(r, s)),
        other => other.clone(),
    }
}

impl Checker {
    pub fn new() -> Self {
        Checker {
            diags: Vec::new(),
            cur: 0,
            local_fns: HashSet::new(),
            worker_starts: HashSet::new(),
            pending: Vec::new(),
            for_each_stmt: None,
            types: HashMap::new(),
            classes: HashSet::new(),
            type_params: HashMap::new(),
            last_subst: Vec::new(),
            fns: HashMap::new(),
            scopes: Vec::new(),
            ret_stack: Vec::new(),
            lambda_returns: Vec::new(),
            lambda_floors: Vec::new(),
            current_fn: String::new(),
            allowed_cap: None,
            in_const_init: false,
            facts: Facts::default(),
        }
    }

    /// `file#P.m` where `P` is a class and `m` is not the constructor.
    fn is_method(&self, name: &str) -> bool {
        name.rsplit_once('.').is_some_and(|(c, m)| m != "new" && self.classes.contains(c))
    }

    fn err(&mut self, d: Diagnostic) {
        self.diags.push((self.cur, d));
    }

    // ---------- types ----------

    /// Expands a named alias one level.
    pub fn resolve(&self, t: &Ty) -> Ty {
        let mut cur = t.clone();
        for _ in 0..MAX_DEPTH {
            match &cur {
                Ty::Named(n) => {
                    if self.type_params.get(n).is_some_and(|p| !p.is_empty()) {
                        return Ty::Unknown;
                    }
                    match self.types.get(n).cloned().or_else(|| stdlib::std_type(n)) {
                        Some(d) => cur = d,
                        None => return Ty::Unknown,
                    }
                }
                Ty::App(n, args) => match (self.types.get(n), self.type_params.get(n)) {
                    (Some(body), Some(ps)) if ps.len() == args.len() => cur = subst_params(body, ps, args),
                    _ => return Ty::Unknown,
                },
                _ => return cur,
            }
        }
        Ty::Unknown
    }

    /// Resolves aliases and turns Option/Result into their union of records.
    pub fn expand(&self, t: &Ty) -> Ty {
        match self.resolve(t) {
            Ty::Option(x) => Ty::Union(vec![
                Ty::record(vec![("kind".into(), Ty::lit("some")), ("value".into(), (*x).clone())]),
                Ty::record(vec![("kind".into(), Ty::lit("none"))]),
            ]),
            Ty::Result(x, e) => Ty::Union(vec![
                Ty::record(vec![("kind".into(), Ty::lit("ok")), ("value".into(), (*x).clone())]),
                Ty::record(vec![("kind".into(), Ty::lit("err")), ("error".into(), (*e).clone())]),
            ]),
            other => other,
        }
    }

    /// Like `variants`, but each paired with what to keep after narrowing: a class variant
    /// keeps its name (its methods), others their expansion.
    fn variants_kept(&self, t: &Ty) -> Vec<(Ty, Ty)> {
        if let Ty::Named(c) | Ty::App(c, _) = t {
            if self.classes.contains(c) {
                return vec![(t.clone(), self.resolve(t))];
            }
        }
        match self.resolve(t) {
            Ty::Union(items) => items.iter().flat_map(|i| self.variants_kept(i)).collect(),
            Ty::Option(_) | Ty::Result(..) => self.variants(t).into_iter().map(|v| (v.clone(), v)).collect(),
            other => vec![(other.clone(), other)],
        }
    }

    fn variants(&self, t: &Ty) -> Vec<Ty> {
        match self.expand(t) {
            Ty::Union(items) => items.into_iter().flat_map(|i| self.variants(&i)).collect(),
            other => vec![other],
        }
    }

    pub fn sub(&self, a: &Ty, b: &Ty) -> bool {
        self.sub_d(a, b, 0)
    }

    fn sub_d(&self, a: &Ty, b: &Ty, d: u32) -> bool {
        if d > MAX_DEPTH {
            return true;
        }
        let d = d + 1;
        if a == b || matches!(a, Ty::Unknown | Ty::Never) || matches!(b, Ty::Unknown) {
            return true;
        }
        if let (Ty::Named(x), Ty::Named(y)) = (a, b) {
            if x == y {
                return true;
            }
        }
        if let (Ty::App(x, xa), Ty::App(y, ya)) = (a, b) {
            if x == y && xa.len() == ya.len() {
                return xa.iter().zip(ya.iter()).all(|(p, q)| self.sub_d(p, q, d) && self.sub_d(q, p, d));
            }
        }
        // A class type takes only its own instances (made by `new`), as in TS where a plain
        // object lacks the methods.
        if let Ty::Named(y) | Ty::App(y, _) = b {
            if self.classes.contains(y) {
                return false;
            }
        }
        // a class value keeps its name until it meets a union (which may list the class)
        let a_class = matches!(a, Ty::Named(x) | Ty::App(x, _) if self.classes.contains(x));
        if matches!(a, Ty::Named(_) | Ty::App(..)) && !a_class {
            return self.sub_d(&self.resolve(a), b, d);
        }
        if matches!(b, Ty::Named(_) | Ty::App(..)) {
            return self.sub_d(a, &self.resolve(b), d);
        }
        if a_class && !matches!(b, Ty::Union(_) | Ty::Option(_) | Ty::Result(..)) {
            return self.sub_d(&self.resolve(a), b, d);
        }
        if let Ty::Union(items) = a {
            return items.iter().all(|i| self.sub_d(i, b, d));
        }
        match (a, b) {
            (Ty::Option(x), Ty::Option(y)) => return self.sub_d(x, y, d),
            (Ty::Result(x1, e1), Ty::Result(x2, e2)) => return self.sub_d(x1, x2, d) && self.sub_d(e1, e2, d),
            _ => {}
        }
        if matches!(b, Ty::Union(_) | Ty::Option(_) | Ty::Result(..)) {
            if matches!(a, Ty::Option(_) | Ty::Result(..)) {
                return self.sub_d(&self.expand(a), b, d);
            }
            let bv = match self.expand(b) {
                Ty::Union(items) => items,
                other => vec![other],
            };
            return bv.iter().any(|v| self.sub_d(a, v, d));
        }
        if matches!(a, Ty::Option(_) | Ty::Result(..)) {
            return self.sub_d(&self.expand(a), b, d);
        }
        match (a, b) {
            (Ty::StrLit(_), Ty::Str) => true,
            (Ty::Array(x), Ty::Array(y)) => self.sub_d(x, y, d),
            (Ty::Table(x), Ty::Table(y)) => self.sub_d(x, y, d) && self.sub_d(y, x, d),
            (Ty::Worker(a1, b1), Ty::Worker(a2, b2)) => {
                self.sub_d(a1, a2, d) && self.sub_d(a2, a1, d) && self.sub_d(b1, b2, d) && self.sub_d(b2, b1, d)
            }
            (Ty::Map(k1, v1), Ty::Map(k2, v2)) => {
                self.sub_d(k1, k2, d) && self.sub_d(k2, k1, d) && self.sub_d(v1, v2, d)
            }
            (Ty::Record(f1), Ty::Record(f2)) => {
                f1.len() == f2.len()
                    && f1.iter().zip(f2.iter()).all(|((n1, t1), (n2, t2))| n1 == n2 && self.sub_d(t1, t2, d))
            }
            (Ty::Fn(p1, r1), Ty::Fn(p2, r2)) => {
                p1.len() <= p2.len()
                    && p1.iter().zip(p2.iter()).all(|(x, y)| self.sub_d(y, x, d))
                    && self.sub_d(r1, r2, d)
            }
            _ => false,
        }
    }

    /// Validates a type written in source: names exist, no capability inside data.
    fn validate_ty(&mut self, t: &Ty, span: Span, cap_ok: bool) {
        match t {
            Ty::App(n, args) => {
                match self.type_params.get(n).map(|p| p.len()) {
                    Some(k) if k == args.len() && k > 0 => {}
                    Some(k) => self.err(
                        Diagnostic::new(
                            "MARMOT-E212",
                            span,
                            format!("`{}`에는 타입 인자가 {k}개 필요합니다 (지금 {})", local_name(n), args.len()),
                        )
                        .fix(format!("{}<...>", local_name(n))),
                    ),
                    None => self.err(
                        Diagnostic::new("MARMOT-E200", span, format!("없는 제네릭 타입 이름: {}", local_name(n)))
                            .fix(format!("type {}<T> = {{ ... }};", local_name(n))),
                    ),
                }
                for a in args.clone() {
                    self.validate_ty(&a, span, false);
                }
            }
            Ty::Named(n) if self.type_params.get(n).is_some_and(|p| !p.is_empty()) => {
                let k = self.type_params.get(n).map(|p| p.len()).unwrap_or(0);
                self.err(
                    Diagnostic::new(
                        "MARMOT-E212",
                        span,
                        format!("제네릭 타입 `{}`에는 타입 인자가 {k}개 필요합니다", local_name(n)),
                    )
                    .fix(format!("{}<int>", local_name(n))),
                );
            }
            Ty::Named(n) => {
                if !self.types.contains_key(n) && stdlib::std_type(n).is_none() {
                    self.err(
                        Diagnostic::new("MARMOT-E200", span, format!("없는 타입 이름: {n}"))
                            .hint("타입은 모듈 맨 위에 type으로 선언하거나 표준 타입(Json, Cli, Exit, HttpRequest ...)을 씁니다.")
                            .fix(format!("type {n} = {{ ... }};")),
                    );
                }
            }
            Ty::Regex => self.err(regex_pos(span)),
            Ty::Cap(c) if !cap_ok => self.err(
                Diagnostic::new("MARMOT-E302", span, format!("능력 타입 {}은 함수 매개변수에만 씁니다", c.name()))
                    .ts("의존성을 객체에 담아 넘깁니다.")
                    .hint("능력은 함수 매개변수로만 받습니다. 그래야 시그니처만 보고 부작용을 알 수 있습니다.")
                    .fix(format!("function save({}: {}, ...): ...", c.name().to_lowercase(), c.name())),
            ),
            Ty::Array(x) | Ty::Option(x) | Ty::Table(x) => self.validate_ty(x, span, false),
            Ty::Worker(a, b) => {
                self.validate_ty(a, span, false);
                self.validate_ty(b, span, false);
            }
            Ty::Map(a, b) => {
                let ra = self.resolve(a);
                if !matches!(ra, Ty::Str | Ty::Int | Ty::StrLit(_) | Ty::Unknown)
                    && !matches!(&ra, Ty::Union(items) if items.iter().all(|i| matches!(i, Ty::StrLit(_))))
                {
                    self.err(
                        Diagnostic::new(
                            "MARMOT-E201",
                            span,
                            format!("Map의 키는 string이나 int입니다 (지금 {})", a.show()),
                        )
                        .fix("Map<string, V>"),
                    );
                }
                self.validate_ty(a, span, false);
                self.validate_ty(b, span, false);
            }
            Ty::Result(a, b) => {
                self.validate_ty(a, span, false);
                self.validate_ty(b, span, false);
            }
            Ty::Record(fs) => {
                for (_, t) in fs.clone() {
                    self.validate_ty(&t, span, false);
                }
            }
            Ty::Union(items) => {
                for t in items.clone() {
                    self.validate_ty(&t, span, false);
                }
            }
            _ => {}
        }
    }

    // ---------- scopes ----------

    fn push(&mut self) {
        self.scopes.push(HashMap::new());
    }
    fn pop(&mut self) {
        self.scopes.pop();
    }
    fn lookup(&self, name: &str) -> Option<&VarInfo> {
        self.scopes.iter().rev().find_map(|s| s.get(name))
    }
    fn declare(&mut self, name: &str, ty: Ty, kind: VarKind, span: Span) {
        let dup = self.scopes.last().is_some_and(|s| s.contains_key(name));
        if dup {
            self.err(
                Diagnostic::new("MARMOT-E214", span, format!("`{name}`가 이 범위에 이미 있습니다"))
                    .hint("다시 묶으려면 처음 선언을 let으로 하고 `name = 값;`으로 씁니다.")
                    .fix(format!("{name} = ...;")),
            );
            return;
        }
        if let Some(s) = self.scopes.last_mut() {
            s.insert(name.to_string(), VarInfo { ty, kind });
        }
    }
    /// Shadows `name` with a narrowed type in a new frame (caller pops).
    fn narrow_frame(&mut self, narrows: &[(String, Ty)]) {
        self.push();
        for (n, t) in narrows {
            let kind = self.lookup(n).map(|v| v.kind).unwrap_or(VarKind::Const);
            if let Some(s) = self.scopes.last_mut() {
                s.insert(n.clone(), VarInfo { ty: t.clone(), kind });
            }
        }
    }

    // ---------- module ----------

    pub fn check_program(&mut self, p: &mut Program) {
        let n = p.modules.len();
        let quals: Vec<String> = p.files.iter().map(|f| f.id.clone()).collect();
        let q = |m: usize, name: &str| format!("{}{QUAL}{name}", quals[m]);
        // 1. type aliases of every module
        for (m, module) in p.modules.iter().enumerate() {
            self.cur = m;
            for it in &module.items {
                if let Item::Type(t) = it {
                    if stdlib::STD_TYPE_NAMES.contains(&t.name.as_str())
                        || matches!(t.name.as_str(), "int" | "float" | "decimal" | "Map" | "RegExp")
                        || Cap::from_name(&t.name).is_some()
                    {
                        self.err(
                            Diagnostic::new("MARMOT-E214", t.span, format!("`{}`는 표준 타입 이름입니다", t.name))
                                .fix("다른 이름을 고르세요."),
                        );
                        continue;
                    }
                    self.type_params.insert(q(m, &t.name), t.params.clone());
                    if t.class.is_some() {
                        self.classes.insert(q(m, &t.name));
                    }
                    if self.types.insert(q(m, &t.name), t.ty.clone()).is_some() {
                        self.err(Diagnostic::new("MARMOT-E214", t.span, format!("type `{}`가 두 번 있습니다", t.name)));
                    }
                }
            }
        }
        for (m, module) in p.modules.iter().enumerate() {
            self.cur = m;
            for it in &module.items {
                if let Item::Type(t) = it {
                    let ty = t.ty.clone();
                    self.validate_ty(&ty, t.span, false);
                    for (i, span) in t.class.iter().flat_map(|c| c.implements.iter()) {
                        self.validate_ty(i, *span, false);
                        let me = if t.params.is_empty() {
                            Ty::Named(q(m, &t.name))
                        } else {
                            Ty::App(q(m, &t.name), t.params.iter().map(|p| Ty::Param(p.clone())).collect())
                        };
                        let ok = self.sub(&self.resolve(&me), i);
                        if !ok {
                            self.err(
                                Diagnostic::new(
                                    "MARMOT-E201",
                                    *span,
                                    format!("class {}의 필드 {}가 {}와 맞지 않습니다", t.name, ty.show(), i.show()),
                                )
                                .ts("implements는 그 모양을 갖췄는지 봅니다.")
                                .hint("레코드 타입은 필드가 정확히 같아야 합니다. 메서드는 필드가 아니라서 implements로 요구할 수 없습니다.")
                                .fix(format!("type {} = {};", i.show(), ty.show())),
                            );
                        }
                    }
                }
            }
        }
        // 2. function signatures of every module
        for m in 0..n {
            self.cur = m;
            for it in &p.modules[m].items {
                if let Item::Fn(f) = it {
                    let qn = q(m, &f.name);
                    // A function may share a std namespace name: `list.map(...)` always means the
                    // namespace, because a function value has no members.
                    if self.fns.contains_key(&qn) || stdlib::global_fn(&f.name).is_some() {
                        self.err(
                            Diagnostic::new(
                                "MARMOT-E214",
                                f.span,
                                format!("함수 이름 `{}`가 이미 있습니다 (표준 함수 포함)", f.name),
                            )
                            .fix("다른 이름을 고르세요."),
                        );
                        continue;
                    }
                    self.fns.insert(
                        qn,
                        FnSig {
                            tparams: f.tparams.clone(),
                            params: f.params.iter().map(|p| p.ty.clone()).collect(),
                            ret: f.ret.clone(),
                            span: f.span,
                        },
                    );
                }
            }
        }
        // 3. module constants, imports first
        let mut globals: Vec<HashMap<String, VarInfo>> = vec![HashMap::new(); n];
        for &m in &p.order.clone() {
            self.cur = m;
            self.scopes.clear();
            self.push();
            for (name, (t, kind)) in &p.imports[m] {
                if *kind == NameKind::Const {
                    if let Some(v) = globals[*t].get(name).cloned() {
                        self.scopes[0].insert(name.clone(), v);
                    }
                }
            }
            self.local_fns = self.module_fns(p, m);
            for it in p.modules[m].items.iter_mut() {
                if let Item::Const(c) = it {
                    if self.local_fns.contains(&c.name) {
                        self.err(Diagnostic::new(
                            "MARMOT-E214",
                            c.span,
                            format!("`{}`가 함수 이름과 겹칩니다", c.name),
                        ));
                    }
                    if let Some(t) = &c.ty {
                        let t = t.clone();
                        self.validate_ty(&t, c.span, false);
                    }
                    self.in_const_init = true;
                    let ty = match c.ty.clone() {
                        Some(t) => {
                            self.expect(&mut c.value, &t);
                            t
                        }
                        None => {
                            let t = self.infer(&mut c.value, None);
                            self.final_let_ty(&t, false, c.value.span)
                        }
                    };
                    self.in_const_init = false;
                    c.ty = Some(ty.clone());
                    self.declare(&c.name.clone(), ty.clone(), VarKind::Global, c.span);
                    globals[m].insert(c.name.clone(), VarInfo { ty, kind: VarKind::Global });
                }
            }
            // 4. function bodies
            for it in p.modules[m].items.iter_mut() {
                if let Item::Fn(f) = it {
                    self.current_fn = q(m, &f.name);
                    self.check_fn(f);
                }
            }
            self.pop();
            // 5. entry shapes
            let test_file = p.files[m].id.ends_with(".test.marmot.ts");
            for it in &p.modules[m].items {
                if let Item::Fn(f) = it {
                    self.check_entry(f);
                    if test_file && f.name.starts_with("test") {
                        self.check_test_fn(f);
                    }
                }
            }
        }
        // 6. no recursion, across files
        self.check_recursion(&quals);
        // changes in place must give what TS gives (after every body: a call's result counts as
        // new when the function always returns a new value)
        let fns: Vec<(usize, String, &FnDef)> = p
            .modules
            .iter()
            .enumerate()
            .flat_map(|(m, module)| {
                module.items.iter().filter_map(move |it| match it {
                    Item::Fn(f) if !f.external => Some((m, f)),
                    _ => None,
                })
            })
            .map(|(m, f)| (m, q(m, &f.name), f))
            .collect();
        let fresh = crate::mutation::fresh_functions(fns.iter().map(|(_, n, f)| (n.as_str(), *f)));
        let mut found = Vec::new();
        for (m, _, f) in &fns {
            for d in crate::mutation::check(f, &|t| self.resolve(t), &fresh) {
                found.push((*m, d));
            }
        }
        for (m, d) in found {
            self.cur = m;
            self.err(d);
        }
    }

    /// Local names of the functions visible in module `m` (its own and imported ones).
    fn module_fns(&self, p: &Program, m: usize) -> HashSet<String> {
        let mut out: HashSet<String> = p.modules[m]
            .items
            .iter()
            .filter_map(|it| match it {
                Item::Fn(f) => Some(f.name.clone()),
                _ => None,
            })
            .collect();
        for (name, (_, kind)) in &p.imports[m] {
            if *kind == NameKind::Fn {
                out.insert(name.clone());
            }
        }
        out
    }

    /// In `*.test.marmot.ts`, functions named `test...` are tests: `function testName(): Check[]`.
    fn check_test_fn(&mut self, f: &FnDef) {
        let ret_ok = matches!(&f.ret, Ty::Array(x) if matches!(&**x, Ty::Named(n) if n == "Check"));
        // The only capability a test may take is `db: Db`: a fresh in-memory database per test.
        let params_ok = f.params.iter().all(|p| matches!(p.ty, Ty::Cap(Cap::Db)));
        if !params_ok || !ret_ok {
            self.err(
                Diagnostic::new(
                    "MARMOT-E215",
                    f.span,
                    format!("테스트 함수 `{}`는 매개변수가 없거나 `db: Db` 하나이고 Check[]를 돌려줘야 합니다", f.name),
                )
                .ts("테스트 함수가 expect(...)로 예외를 던집니다.")
                .hint("검사는 assertEqual(실제, 기대)·assertTrue(조건)이 돌려주는 Check를 배열로 모아 돌려줍니다. DB가 필요하면 `db: Db`를 받습니다(테스트마다 새 메모리 DB). test로 시작하지 않는 함수는 도우미입니다.")
                .fix(format!("function {}(): Check[] {{ return [assertEqual(add(1, 2), 3)]; }}", f.name)),
            );
        }
    }

    /// `main(cli: Cli, caps...): Exit` and the HTTP server `handle(req: HttpRequest, caps...): HttpResponse`.
    fn check_entry(&mut self, f: &FnDef) {
        let (first, ret, example) = match (f.exported, f.name.as_str()) {
            (true, "main") => ("Cli", "Exit", "export function main(cli: Cli, fs: Fs): Exit"),
            (true, "handle") => {
                ("HttpRequest", "HttpResponse", "export function handle(req: HttpRequest, db: Db): HttpResponse")
            }
            _ => return,
        };
        // `export function main(): int` (or boolean): prints the value.
        if f.name == "main" && f.params.is_empty() && matches!(f.ret, Ty::Int | Ty::Bool) {
            return;
        }
        let first_ok = matches!(f.params.first().map(|p| &p.ty), Some(Ty::Named(n)) if n == first);
        let rest_ok = f.params.iter().skip(1).all(|p| matches!(p.ty, Ty::Cap(_)));
        let ret_ok = matches!(&f.ret, Ty::Named(n) if n == ret);
        if !(first_ok && rest_ok && ret_ok) {
            self.err(
                Diagnostic::new(
                    "MARMOT-E215",
                    f.span,
                    format!(
                        "진입 함수 `{}`는 첫 매개변수가 `{first}`, 나머지는 능력, 반환은 `{ret}`여야 합니다",
                        f.name
                    ),
                )
                .hint("능력 매개변수(Fs, Db, Net, Rand, Clock, Log)는 필요한 것만, 순서 자유. 값만 내는 프로그램은 `export function main(): int`(또는 boolean)도 됩니다.")
                .fix(example),
            );
        }
    }

    /// E401: a cycle in the call graph through other functions (mutual recursion). A function
    /// calling itself (directly or in its own arrow functions) is checked by E405 instead.
    fn check_recursion(&mut self, modules: &[String]) {
        let graph: BTreeMap<String, Vec<(String, Span)>> = self
            .facts
            .calls
            .iter()
            .map(|(k, v)| (k.clone(), v.iter().filter(|(c, _)| self.fns.contains_key(c)).cloned().collect()))
            .collect();
        let mut found = Vec::new();
        for (caller, edges) in &graph {
            // a direct self-call is checked by `decreases` (E405)
            for (callee, span) in edges.iter().filter(|(c, s)| c != caller || self.worker_starts.contains(s)) {
                // a path callee → ... → caller closes the cycle
                if let Some(path) = shortest_path(&graph, callee, caller) {
                    let mut cycle = vec![caller.clone()];
                    cycle.extend(path);
                    found.push((*span, cycle));
                }
            }
        }
        for (span, cycle) in found {
            let caller_mod = cycle[0].rsplit_once(QUAL).map(|(m, _)| m).unwrap_or("");
            self.cur = modules.iter().position(|m| m == caller_mod).unwrap_or(0);
            let shown = cycle.iter().map(|n| local_name(n)).collect::<Vec<_>>().join(" → ");
            self.err(
                Diagnostic::new("MARMOT-E401", span, format!("재귀 호출입니다: {shown}"))
                    .ts("함수들이 서로를 돌고 돌아 부를 수 있습니다.")
                    .hint("서로 부르는 재귀(상호 재귀)는 없습니다: 모든 함수가 끝남을 보이기 위해서입니다. 한 함수 안의 자기 호출(줄어드는 인자가 있으면 됨)로 합치거나 범위가 정해진 for로 바꿉니다.")
                    .fix("function walk(t: Tree): int { … walk(t.left) … }  또는  for (const x of items) { ... }"),
            );
        }
    }

    fn check_fn(&mut self, f: &mut FnDef) {
        self.facts.calls.entry(f.name.clone()).or_default();
        if f.external {
            self.check_external(f);
            return;
        }
        self.push();
        for p in &f.params {
            self.validate_ty(&p.ty, p.span, true);
            if matches!(p.ty, Ty::Fn(..)) {
                self.err(Diagnostic::new("MARMOT-E113", p.span, "함수를 매개변수로 받을 수 없습니다"));
            }
            self.declare(&p.name, p.ty.clone(), VarKind::Param, p.span);
        }
        let ret = f.ret.clone();
        self.validate_ty(&ret, f.span, false);
        if contains_cap(&ret) {
            self.err(cap_leak(f.span, "돌려줄"));
        }
        // a class constructor builds the record of its fields
        let is_ctor = self.current_fn.strip_suffix(".new").is_some_and(|c| self.classes.contains(c));
        let ret = if is_ctor { self.resolve(&ret) } else { ret };
        self.ret_stack.push(Some(ret));
        let exits = self.check_block(&mut f.body);
        self.ret_stack.pop();
        self.pop();
        if !exits && f.ret != Ty::Unknown {
            let end = Span::new(f.span.end.saturating_sub(1), f.span.end);
            self.err(missing_return(end, &f.name));
        }
        // E405: every call of `f` to itself must make a measure smaller
        for d in crate::decreases::check(f, &self.current_fn.clone()) {
            self.err(d);
        }
    }

    /// `declare function name(ffi: Ffi, a: int, …): T;` — a C function: the `Ffi` capability
    /// first (calling C is a side effect), then values C understands (`int` = int64_t, `float`
    /// = double, `boolean` = bool, `string` = const char* UTF-8), and such a result.
    fn check_external(&mut self, f: &FnDef) {
        let c_value = |t: &Ty| matches!(t, Ty::Int | Ty::Float | Ty::Bool | Ty::Str);
        let first_ffi = matches!(f.params.first().map(|p| &p.ty), Some(Ty::Cap(Cap::Ffi)));
        let rest_ok = f.params.iter().skip(1).all(|p| c_value(&p.ty));
        let ok = first_ffi && rest_ok && c_value(&f.ret) && f.tparams.is_empty();
        if !ok {
            self.err(
                Diagnostic::new(
                    "MARMOT-E303",
                    f.span,
                    format!("C 함수 선언 `{}`의 모양이 맞지 않습니다", f.name),
                )
                .ts("declare function은 다른 곳에 있는 함수의 타입만 알립니다.")
                .hint("첫 매개변수는 능력 `ffi: Ffi`(C 호출은 부작용), 나머지와 반환은 int(int64_t)·float(double)·boolean(bool)·string(const char*)입니다. 제네릭은 안 됩니다.")
                .fix(format!("declare function {}(ffi: Ffi, x: float): float;", f.name)),
            );
        }
    }

    // ---------- statements ----------

    /// Returns true when control never reaches the end of the block.
    fn check_block(&mut self, b: &mut Block) -> bool {
        self.push();
        let mut frames = 0;
        let mut exits = false;
        let mut i = 0;
        while i < b.len() {
            self.lower_change(&mut b[i]);
            self.for_each_stmt = match &b[i].kind {
                StmtKind::Expr(e) if matches!(&e.kind, ExprKind::Method { name, .. } if name == "forEach") => {
                    Some((e.span, b[i].span))
                }
                _ => None,
            };
            let (stmt_exits, after) = self.check_stmt(&mut b[i]);
            for (k, st) in std::mem::take(&mut self.pending).into_iter().enumerate() {
                b.insert(i + 1 + k, st);
            }
            i += 1;
            exits |= stmt_exits;
            if !after.is_empty() {
                self.narrow_frame(&after);
                frames += 1;
            }
        }
        for _ in 0..frames {
            self.pop();
        }
        self.pop();
        exits
    }

    /// A TS change in place on a local array or Map, as a statement, becomes a rebinding of the
    /// variable marked as a mutation: `xs.push(a)` → `xs = [...xs, a]`, `xs.sort(c)` →
    /// `xs = xs.toSorted(c)`, `m.set(k, v)` → `m = map.set(m, k, v)` … The runtime changes the
    /// value in place when the variable holds the only reference. `const x = xs.pop();` reads
    /// the element (`xs.at(-1)`, an `Option`) and then shortens `xs`. Used as a value elsewhere,
    /// these methods stay errors (E106): TS would give the same array back, or its length.
    fn lower_change(&mut self, s: &mut Stmt) {
        let span = s.span;
        let target = |e: &Expr| match &e.kind {
            ExprKind::Method { recv, name, args, .. } => match &recv.kind {
                ExprKind::Var(v) => Some((v.clone(), recv.span, name.clone(), args.clone())),
                _ => None,
            },
            _ => None,
        };
        let var = |v: &str, at: Span| Expr::new(ExprKind::Var(v.to_string()), at);
        let std = |name: &str, args: Vec<Expr>| {
            Expr::new(ExprKind::StdCall { name: name.into(), args, targs: Vec::new() }, span)
        };
        let method = |recv: Expr, name: &str, args: Vec<Expr>| {
            Expr::new(ExprKind::Method { recv: Box::new(recv), name: name.into(), args, targs: Vec::new() }, span)
        };
        match &mut s.kind {
            StmtKind::Expr(e) => {
                let Some((v, at, name, args)) = target(e) else { return };
                let Some(vt) = self.lookup(&v).map(|i| self.resolve(&i.ty)) else { return };
                let value = match (&vt, name.as_str()) {
                    (Ty::Array(_), "push") => Expr::new(
                        ExprKind::Array(
                            std::iter::once(ArrElem::Spread(var(&v, at)))
                                .chain(args.into_iter().map(ArrElem::Item))
                                .collect(),
                        ),
                        span,
                    ),
                    (Ty::Array(_), "unshift") => Expr::new(
                        ExprKind::Array(
                            args.into_iter()
                                .map(ArrElem::Item)
                                .chain(std::iter::once(ArrElem::Spread(var(&v, at))))
                                .collect(),
                        ),
                        span,
                    ),
                    (Ty::Array(_), "pop" | "shift") if args.is_empty() => {
                        std(&format!("#arr.{name}"), vec![var(&v, at)])
                    }
                    (Ty::Array(_), "splice") => method(var(&v, at), "toSpliced", args),
                    (Ty::Array(_), "sort") => method(var(&v, at), "toSorted", args),
                    (Ty::Array(_), "reverse") => method(var(&v, at), "toReversed", args),
                    (Ty::Map(..), "set") => std("map.set", [var(&v, at)].into_iter().chain(args).collect()),
                    (Ty::Map(..), "delete") => std("#map.delete", [var(&v, at)].into_iter().chain(args).collect()),
                    (Ty::Map(..), "clear") if args.is_empty() => std("map.empty", Vec::new()),
                    _ => return,
                };
                s.kind = StmtKind::Assign { name: v, value, mutation: true };
            }
            StmtKind::Let { value, .. } => {
                let Some((v, at, name, args)) = target(value) else { return };
                if !matches!(name.as_str(), "pop" | "shift") || !args.is_empty() {
                    return;
                }
                if !matches!(self.lookup(&v).map(|i| self.resolve(&i.ty)), Some(Ty::Array(_))) {
                    return;
                }
                let at_pos = Expr::new(ExprKind::Int(if name == "pop" { -1 } else { 0 }), span);
                *value = method(var(&v, at), "at", vec![at_pos]);
                let value = std(&format!("#arr.{name}"), vec![var(&v, at)]);
                self.pending.push(Stmt { kind: StmtKind::Assign { name: v, value, mutation: true }, span });
            }
            _ => {}
        }
    }

    /// Returns (control leaves, narrowings that hold for the rest of the block).
    fn check_stmt(&mut self, s: &mut Stmt) -> (bool, Vec<(String, Ty)>) {
        let span = s.span;
        match &mut s.kind {
            StmtKind::Let { name, rebindable, ty, value } => {
                let name = name.clone();
                let final_ty = match ty.clone() {
                    Some(t) => {
                        self.validate_ty(&t, span, false);
                        self.expect(value, &t);
                        t
                    }
                    None => {
                        let t = self.infer(value, None);
                        self.final_let_ty(&t, *rebindable, value.span)
                    }
                };
                if contains_cap(&final_ty) {
                    self.err(cap_leak(span, "변수에 담을"));
                }
                if final_ty == Ty::Regex {
                    self.err(regex_pos(value.span));
                }
                *ty = Some(final_ty.clone());
                let kind = if *rebindable { VarKind::Let } else { VarKind::Const };
                self.declare(&name, final_ty, kind, span);
                (false, vec![])
            }
            StmtKind::Assign { name, value, mutation: true } => {
                let name = name.clone();
                let Some(v) = self.lookup(&name).cloned() else {
                    self.infer(value, None);
                    self.err(unknown_name(span, &name));
                    return (false, vec![]);
                };
                let depth = self.scopes.iter().rposition(|s| s.contains_key(&name)).unwrap_or(0);
                let outer = self.lambda_floors.last().is_some_and(|f| depth < *f);
                let declared = self.declared_ty(&name).unwrap_or(v.ty.clone());
                let copy = match self.resolve(&declared) {
                    Ty::Map(..) => format!("const {name}2 = new Map({name});"),
                    Ty::Array(_) => format!("const {name}2 = [...{name}];"),
                    _ => format!("const {name}2 = {{ ...{name} }};"),
                };
                let is_class = matches!(&declared, Ty::Named(x) | Ty::App(x, _) if self.classes.contains(x));
                match v.kind {
                    VarKind::Const | VarKind::Let if outer => self.err(
                        Diagnostic::new("MARMOT-E210", span, format!("화살표 함수 안에서 바깥 변수 `{name}`를 바꿀 수 없습니다"))
                            .ts("콜백 안에서 바깥 배열에 넣어 모읍니다.")
                            .hint("화살표 함수는 값만 돌려줍니다(부르는 횟수·순서가 JS와 다를 수 있음). 모으기는 for...of나 map·filter로 씁니다.")
                            .fix(format!("for (const x of xs) {{ {name}.push(x); }}")),
                    ),
                    VarKind::Const | VarKind::Let if is_class => self.err(
                        Diagnostic::new("MARMOT-E106", span, format!("class 값 `{name}`의 필드는 바꿀 수 없습니다"))
                            .ts("인스턴스의 필드를 그 자리에서 고칩니다.")
                            .hint("class 필드는 읽기 전용입니다. 고친 값은 new로 새 인스턴스를 만듭니다.")
                            .fix(format!("{name} = new …({name}.a, 새 값);")),
                    ),
                    VarKind::Const | VarKind::Let => {}
                    VarKind::Param => self.err(
                        Diagnostic::new("MARMOT-E106", span, format!("매개변수 `{name}`는 바꿀 수 없습니다"))
                            .ts("함수 안에서 바꾸면 부른 쪽의 값도 바뀝니다(같은 객체).")
                            .hint("부른 쪽 값은 그대로 두고 지역 복사본을 바꿉니다(값 의미: 복사는 바꿀 때만 일어남). 바뀐 값이 필요하면 돌려줍니다.")
                            .fix(copy),
                    ),
                    VarKind::Loop => self.err(
                        Diagnostic::new("MARMOT-E106", span, format!("반복 변수 `{name}`는 바꿀 수 없습니다"))
                            .ts("for...of 변수는 배열 안의 원소 그 자체라, 바꾸면 배열 안도 바뀝니다.")
                            .hint("지역 복사본을 바꾸거나, 바꾼 원소로 새 배열을 만듭니다(map).")
                            .fix(copy),
                    ),
                    VarKind::Global => self.err(
                        Diagnostic::new("MARMOT-E106", span, format!("모듈 맨 위 값 `{name}`는 바꿀 수 없습니다"))
                            .ts("모듈 전역 객체를 고치면 모든 곳이 바뀐 값을 봅니다.")
                            .hint("전역 값은 바뀌지 않습니다. 함수 안에서 복사해 바꿉니다.")
                            .fix(copy),
                    ),
                }
                self.expect(value, &declared);
                (false, vec![])
            }
            StmtKind::Assign { name, value, .. } => {
                let name = name.clone();
                match self.lookup(&name).cloned() {
                    None => {
                        self.infer(value, None);
                        if !FORBIDDEN_GLOBALS.contains(&name.as_str()) {
                            self.err(unknown_name(span, &name));
                        }
                    }
                    Some(v) => {
                        let depth = self.scopes.iter().rposition(|s| s.contains_key(&name)).unwrap_or(0);
                        let outer = self.lambda_floors.last().is_some_and(|f| depth < *f);
                        match v.kind {
                            VarKind::Let if outer => self.err(
                                Diagnostic::new(
                                    "MARMOT-E210",
                                    span,
                                    format!("화살표 함수 안에서 바깥 변수 `{name}`를 다시 묶을 수 없습니다"),
                                )
                                .ts("콜백 안에서 바깥 변수를 고쳐 개수·합계를 셉니다.")
                                .hint("화살표 함수는 값만 돌려줍니다(toSorted 비교 순서처럼 부르는 횟수·순서는 JS와 다를 수 있음). 모으기는 reduce나 for...of로 씁니다.")
                                .fix(format!("const {name}2 = xs.reduce((acc, x) => acc + x, {name});")),
                            ),
                            VarKind::Let => {}
                            VarKind::Loop => self.err(
                                Diagnostic::new(
                                    "MARMOT-E403",
                                    span,
                                    format!("반복 변수 `{name}`를 본문에서 바꿀 수 없습니다"),
                                )
                                .ts("for 안에서 i를 고쳐 반복을 건너뜁니다.")
                                .hint("반복 횟수는 시작할 때 정해집니다. 건너뛰기는 continue로 씁니다.")
                                .fix("if (skip) { continue; }"),
                            ),
                            k => self.err(
                                Diagnostic::new(
                                    "MARMOT-E210",
                                    span,
                                    format!("`{name}`는 다시 묶을 수 없습니다 ({})", kind_name(k)),
                                )
                                .ts("const가 아니면 아무 변수나 다시 대입합니다.")
                                .hint("다시 묶을 지역 변수는 let으로 선언합니다. 매개변수와 const는 바뀌지 않습니다.")
                                .fix(format!("let {name} = ...;")),
                            ),
                        }
                        let declared = self.declared_ty(&name).unwrap_or(v.ty);
                        self.expect(value, &declared);
                    }
                }
                (false, vec![])
            }
            StmtKind::If { cond, then, els } => {
                self.expect_cond(cond);
                let (t_n, e_n) = self.cond_narrow(cond);
                self.narrow_frame(&t_n);
                let then_exits = self.check_block(then);
                self.pop();
                let else_exits = match els {
                    Some(e) => {
                        self.narrow_frame(&e_n);
                        let x = self.check_block(e);
                        self.pop();
                        x
                    }
                    None => false,
                };
                let after = if then_exits && !else_exits {
                    e_n
                } else if else_exits && !then_exits && els.is_some() {
                    t_n
                } else {
                    vec![]
                };
                (then_exits && else_exits && els.is_some(), after)
            }
            StmtKind::Switch { on, cases, default } => (self.check_switch(span, on, cases, default), vec![]),
            StmtKind::ForOf { pat, iter, body } => {
                let it = self.infer(iter, None);
                let rt = self.resolve(&it);
                self.push();
                match (pat.clone(), rt) {
                    (ForPat::One(n), Ty::Array(t)) => self.declare(&n, *t, VarKind::Loop, span),
                    (ForPat::Pair(k, v), Ty::Map(kt, vt)) => {
                        self.declare(&k, *kt, VarKind::Loop, span);
                        self.declare(&v, *vt, VarKind::Loop, span);
                    }
                    (ForPat::One(n), Ty::Map(..)) => {
                        self.err(
                            Diagnostic::new("MARMOT-E201", iter.span, "Map은 [키, 값]으로 돕니다")
                                .fix(format!("for (const [key, {n}] of m) {{ ... }}")),
                        );
                    }
                    (_, Ty::Unknown) => {
                        if let ForPat::One(n) = pat {
                            self.declare(n, Ty::Unknown, VarKind::Loop, span);
                        }
                    }
                    (_, other) => {
                        let hint = if other == Ty::Str {
                            "문자열의 글자는 str.chars(s)로 돕니다."
                        } else {
                            "for...of는 배열·Map·range(a, b)만 돕니다."
                        };
                        self.err(
                            Diagnostic::new(
                                "MARMOT-E402",
                                iter.span,
                                format!("{}는 for...of로 돌 수 없습니다", other.show()),
                            )
                            .hint(hint)
                            .fix("for (const ch of str.chars(s)) { ... }"),
                        );
                    }
                }
                self.check_block(body);
                self.pop();
                (false, vec![])
            }
            StmtKind::ForRange { var, start, end, body } => {
                self.expect(start, &Ty::Int);
                self.expect(end, &Ty::Int);
                let assigned = assigned_names(body);
                let mut used = BTreeSet::new();
                free_vars(end, &mut used);
                for n in used.intersection(&assigned) {
                    self.err(
                        Diagnostic::new(
                            "MARMOT-E403",
                            end.span,
                            format!("반복 범위가 본문에서 바뀌는 `{n}`에 기댑니다"),
                        )
                        .ts("i < n 의 n이 반복마다 다시 계산됩니다.")
                        .hint("범위는 반복 전에 정해진 값이어야 합니다 (끝남 보장).")
                        .fix(format!("const end = {n}; for (let i = 0; i < end; i++) {{ ... }}")),
                    );
                }
                self.push();
                self.declare(&var.clone(), Ty::Int, VarKind::Loop, span);
                self.check_block(body);
                self.pop();
                (false, vec![])
            }
            StmtKind::Return(e) => {
                match self.ret_stack.last().cloned() {
                    Some(Some(rt)) => {
                        self.allowed_cap = None;
                        self.expect(e, &rt);
                    }
                    Some(None) => {
                        let t = self.infer(e, None);
                        if let Some(r) = self.lambda_returns.last_mut() {
                            r.push(t);
                        }
                    }
                    None => {
                        self.infer(e, None);
                    }
                }
                if contains_cap(&e.ty) {
                    self.err(cap_leak(span, "돌려줄"));
                }
                if e.ty == Ty::Regex {
                    self.err(regex_pos(e.span));
                }
                (true, vec![])
            }
            StmtKind::Break | StmtKind::Continue => (true, vec![]),
            StmtKind::Expr(e) => {
                let t = self.infer(e, None);
                if !matches!(e.kind, ExprKind::Call { .. } | ExprKind::Method { .. } | ExprKind::StdCall { .. }) {
                    self.err(
                        Diagnostic::new("MARMOT-E114", span, "값만 있고 쓰지 않는 식입니다")
                            .hint("문장은 선언·대입·호출·제어문입니다.")
                            .fix("const x = ...;"),
                    );
                } else if matches!(self.resolve(&t), Ty::Result(..)) {
                    self.err(
                        Diagnostic::new("MARMOT-E207", span, "Result를 버렸습니다 (실패를 확인하지 않음)")
                            .ts("실패하면 예외가 던져지니 반환값을 무시합니다.")
                            .hint("Result를 돌려주는 호출은 결과를 받아 kind를 확인합니다.")
                            .fix("const r = ...;  if (r.kind === \"err\") { return r; }"),
                    );
                }
                (false, vec![])
            }
        }
    }

    fn declared_ty(&self, name: &str) -> Option<Ty> {
        // the outermost (declared) entry, not a narrowed shadow
        self.scopes.iter().rev().filter_map(|s| s.get(name)).next_back().map(|v| v.ty.clone())
    }

    fn final_let_ty(&mut self, t: &Ty, rebindable: bool, span: Span) -> Ty {
        if contains_var(t) {
            self.err(cannot_infer(span));
            return Ty::Unknown;
        }
        if rebindable {
            widen(t)
        } else {
            t.clone()
        }
    }

    fn check_switch(&mut self, span: Span, on: &mut Expr, cases: &mut [Case], default: &mut Option<Block>) -> bool {
        let t = self.infer(on, None);
        let rt = self.expand(&t);
        let lits: Option<Vec<String>> = match &rt {
            Ty::StrLit(s) => Some(vec![s.clone()]),
            Ty::Union(items) if items.iter().all(|i| matches!(i, Ty::StrLit(_))) => {
                Some(items.iter().filter_map(|i| if let Ty::StrLit(s) = i { Some(s.clone()) } else { None }).collect())
            }
            _ => None,
        };
        let mut seen: Vec<String> = Vec::new();
        for c in cases.iter() {
            for (l, lspan) in &c.labels {
                if seen.contains(l) {
                    self.err(Diagnostic::new("MARMOT-E208", *lspan, format!("case \"{l}\"가 두 번 있습니다")));
                }
                seen.push(l.clone());
                if let Some(ls) = &lits {
                    if !ls.contains(l) {
                        self.err(
                            Diagnostic::new("MARMOT-E208", *lspan, format!("\"{l}\"는 {}의 갈래가 아닙니다", t.show()))
                                .fix(format!("가능한 갈래: {}", ls.join(", "))),
                        );
                    }
                }
            }
        }
        let mut complete = default.is_some();
        match &lits {
            Some(ls) => {
                let missing: Vec<&String> = ls.iter().filter(|l| !seen.contains(l)).collect();
                if default.is_some() {
                    self.err(
                        Diagnostic::new("MARMOT-E208", span, "닫힌 유니온의 switch에는 default를 쓰지 않습니다")
                            .ts("default로 나머지를 한꺼번에 받습니다.")
                            .hint("갈래를 모두 case로 적습니다. 새 갈래가 생기면 검증기가 빠진 곳을 알려 줍니다.")
                            .fix(format!(
                                "case {}:",
                                ls.iter().map(|l| format!("\"{l}\"")).collect::<Vec<_>>().join(": case ")
                            )),
                    );
                } else if !missing.is_empty() {
                    let m: Vec<String> = missing.iter().map(|l| format!("\"{l}\"")).collect();
                    self.err(
                        Diagnostic::new(
                            "MARMOT-E208",
                            span,
                            format!("switch가 {}을(를) 처리하지 않습니다", m.join(", ")),
                        )
                        .ts("빠진 case는 조용히 지나갑니다.")
                        .hint("닫힌 유니온의 갈래는 모두 case로 처리합니다.")
                        .fix(format!("case {}: ...", m.join(": case "))),
                    );
                } else {
                    complete = true;
                }
            }
            None => {
                if !matches!(rt, Ty::Str | Ty::Unknown) {
                    self.err(
                        Diagnostic::new(
                            "MARMOT-E208",
                            on.span,
                            format!("switch는 문자열을 나눕니다 (지금 {})", t.show()),
                        )
                        .hint("판별 유니온은 switch (x.kind), 다른 조건은 if로 씁니다.")
                        .fix("switch (shape.kind) { ... }"),
                    );
                } else if default.is_none() {
                    self.err(
                        Diagnostic::new("MARMOT-E208", span, "string을 나누는 switch에는 default가 필요합니다")
                            .hint("열린 string은 모든 값을 case로 적을 수 없습니다.")
                            .fix("default: return err(\"UNKNOWN\");"),
                    );
                }
            }
        }
        if complete {
            self.facts.complete_switches.insert(span);
        }
        // narrowing target: `x`, `x.kind`, `x.a.kind` …
        let target = ref_path(on);
        let mut all_exit = true;
        for c in cases.iter_mut() {
            let labels: Vec<String> = c.labels.iter().map(|(l, _)| l.clone()).collect();
            let narrows = match &target {
                Some((n, path)) => self.narrow_by_labels(n, path, &labels, true),
                None => vec![],
            };
            self.narrow_frame(&narrows);
            let exits = self.check_block(&mut c.body) && !crate::flow::has_top_break(&c.body);
            self.pop();
            all_exit &= exits;
        }
        if let Some(d) = default {
            let exits = self.check_block(d) && !crate::flow::has_top_break(d);
            all_exit &= exits;
        }
        complete && all_exit
    }

    /// Narrowings for the path `name.a.b…` being one of `labels` (`positive`) or none of them.
    /// The last field is first taken as a discriminant of the object before it (`x.a.kind`
    /// narrows `x.a`), else the value at the path itself is narrowed (`x.mode`). Values are
    /// immutable, so a path from a `const`, parameter or loop variable keeps its type.
    fn narrow_by_labels(&self, name: &str, path: &[String], labels: &[String], positive: bool) -> Vec<(String, Ty)> {
        let Some(v) = self.lookup(name) else { return vec![] };
        if !matches!(v.kind, VarKind::Const | VarKind::Param | VarKind::Global | VarKind::Loop) {
            return vec![];
        }
        let attempt = |obj: &[String], field: Option<&str>| {
            self.replace_at(&v.ty, obj, &|t| self.narrow_ty(t, field, labels, positive))
        };
        let narrowed = match path.split_last() {
            Some((f, obj)) => attempt(obj, Some(f)).or_else(|| attempt(path, None)),
            None => attempt(&[], None),
        };
        narrowed.map(|t| vec![(name.to_string(), t)]).unwrap_or_default()
    }

    /// `t` with the type at `path` replaced by `f` of it (`None` when it cannot be or `f` changes
    /// nothing). Every step must be a single record.
    fn replace_at(&self, t: &Ty, path: &[String], f: &dyn Fn(&Ty) -> Option<Ty>) -> Option<Ty> {
        let Some((first, rest)) = path.split_first() else { return f(t) };
        let vars = self.variants(t);
        let [Ty::Record(fs)] = &vars[..] else { return None };
        let i = fs.iter().position(|(n, _)| n == first)?;
        let inner = self.replace_at(&fs[i].1, rest, f)?;
        let mut fs = fs.clone();
        fs[i].1 = inner;
        Some(Ty::Record(fs))
    }

    /// `t` (or its discriminant `field`) being one of `labels` or none of them; `None` when that
    /// changes nothing.
    fn narrow_ty(&self, t: &Ty, field: Option<&str>, labels: &[String], positive: bool) -> Option<Ty> {
        if field.is_none() && self.resolve(t) == Ty::Str {
            // `switch (s) { case "a": ... }` on a plain string: s is "a" inside the case
            return positive.then(|| Ty::union(labels.iter().map(|l| Ty::lit(l)).collect()));
        }
        let vars = self.variants_kept(t);
        if vars.len() < 2 {
            return None;
        }
        let total = vars.len();
        let keep: Vec<Ty> = vars
            .into_iter()
            .filter(|(_, var)| {
                let lit = match field {
                    Some(f) => match var {
                        Ty::Record(fs) => fs.iter().find(|(n, _)| n == f).and_then(|(_, t)| match t {
                            Ty::StrLit(s) => Some(s.clone()),
                            _ => None,
                        }),
                        _ => None,
                    },
                    None => match var {
                        Ty::StrLit(s) => Some(s.clone()),
                        _ => None,
                    },
                };
                match lit {
                    Some(l) => labels.contains(&l) == positive,
                    None => true,
                }
            })
            .map(|(kept, _)| kept)
            .collect();
        (keep.len() != total).then(|| Ty::union(keep))
    }

    /// (narrowings when true, narrowings when false)
    fn cond_narrow(&self, c: &Expr) -> (Narrows, Narrows) {
        match &c.kind {
            ExprKind::Binary(op @ (BinOp::Eq | BinOp::Ne), l, r) => {
                let (subject, lit) = match (is_data_lit(r), is_data_lit(l)) {
                    (Some(s), _) => (l, s),
                    (None, Some(s)) => (r, s),
                    _ => return (vec![], vec![]),
                };
                let Some((name, path)) = ref_path(subject) else { return (vec![], vec![]) };
                let labels = vec![lit.to_string()];
                let yes = self.narrow_by_labels(&name, &path, &labels, true);
                let no = self.narrow_by_labels(&name, &path, &labels, false);
                if *op == BinOp::Eq {
                    (yes, no)
                } else {
                    (no, yes)
                }
            }
            ExprKind::Unary(UnOp::Not, x) => {
                let (a, b) = self.cond_narrow(x);
                (b, a)
            }
            ExprKind::Binary(BinOp::And, a, b) => {
                let (mut ta, _) = self.cond_narrow(a);
                let (tb, _) = self.cond_narrow(b);
                ta.extend(tb);
                (ta, vec![])
            }
            ExprKind::Binary(BinOp::Or, a, b) => {
                let (_, mut fa) = self.cond_narrow(a);
                let (_, fb) = self.cond_narrow(b);
                fa.extend(fb);
                (vec![], fa)
            }
            _ => (vec![], vec![]),
        }
    }

    fn expect_cond(&mut self, c: &mut Expr) {
        let t = self.infer(c, Some(&Ty::Bool));
        if !self.sub(&t, &Ty::Bool) {
            self.err(
                Diagnostic::new("MARMOT-E204", c.span, format!("조건은 boolean이어야 합니다 (지금 {})", t.show()))
                    .ts("if (text), if (count)처럼 값의 참·거짓을 씁니다.")
                    .hint("조건은 boolean만 됩니다. 비교를 직접 씁니다.")
                    .fix("if (text !== \"\")  /  if (count > 0)  /  if (found.kind === \"some\")"),
            );
        }
    }

    // ---------- expressions ----------

    /// Checks `e` against `want`; reports a mismatch.
    pub fn expect(&mut self, e: &mut Expr, want: &Ty) -> Ty {
        let t = self.infer(e, Some(want));
        if !self.sub(&t, want) {
            let mut d = Diagnostic::new(
                "MARMOT-E201",
                e.span,
                format!("타입이 맞지 않습니다: {}가 필요한데 {}입니다", want.show(), t.show()),
            );
            if matches!(self.resolve(want), Ty::Option(_)) && !matches!(self.resolve(&t), Ty::Option(_)) {
                d = d.hint("Option<T> 자리에는 some(값)이나 none()을 넣습니다.").fix("some(value)");
            } else if matches!(self.resolve(want), Ty::Result(..)) && !matches!(self.resolve(&t), Ty::Result(..)) {
                d = d.hint("Result<T, E> 자리에는 ok(값)이나 err(오류)를 넣습니다.").fix("return ok(value);");
            } else if want == &Ty::Float && t == Ty::Int {
                d = d.code_hint("MARMOT-E202", "int를 float로 바꾸려면 toFloat(n)을 씁니다.", "toFloat(n)");
            } else if want == &Ty::Decimal && t == Ty::Int {
                d = d.code_hint("MARMOT-E203", "int를 decimal로 바꾸려면 dec.fromInt(n)을 씁니다.", "dec.fromInt(n)");
            }
            self.err(d);
        }
        t
    }

    pub fn infer(&mut self, e: &mut Expr, want: Option<&Ty>) -> Ty {
        let t = self.infer_inner(e, want);
        e.ty = t.clone();
        t
    }

    fn infer_inner(&mut self, e: &mut Expr, want: Option<&Ty>) -> Ty {
        let span = e.span;
        let want_r = want.map(|w| self.resolve(w));
        match &mut e.kind {
            ExprKind::Int(_) => {
                if want_r == Some(Ty::Float) {
                    Ty::Float
                } else {
                    Ty::Int
                }
            }
            ExprKind::Float(_) => Ty::Float,
            ExprKind::Bool(_) => Ty::Bool,
            ExprKind::Str(s) => Ty::StrLit(s.clone()),
            ExprKind::Regex { .. } => Ty::Regex,
            ExprKind::Template { exprs, .. } => {
                for x in exprs.iter_mut() {
                    let t = self.infer(x, None);
                    let r = self.resolve(&t);
                    let ok = matches!(r, Ty::Int | Ty::Float | Ty::Bool | Ty::Str | Ty::StrLit(_) | Ty::Unknown)
                        || matches!(&r, Ty::Union(items) if items.iter().all(|i| matches!(i, Ty::StrLit(_) | Ty::Str)));
                    if !ok {
                        let fix = if r == Ty::Decimal {
                            "`${dec.toString(price)}`"
                        } else {
                            "`${json.stringify(json.encode(value))}`"
                        };
                        self.err(
                            Diagnostic::new("MARMOT-E204", x.span, format!("템플릿에 {}를 넣을 수 없습니다", t.show()))
                                .ts("템플릿이 아무 값이나 toString()으로 바꿉니다.")
                                .hint("템플릿에는 string·int·float·boolean만 넣습니다.")
                                .fix(fix),
                        );
                    }
                }
                Ty::Str
            }
            ExprKind::Var(name) => {
                let name = name.clone();
                match self.lookup(&name).cloned() {
                    Some(v) => {
                        if matches!(v.ty, Ty::Cap(_)) && self.allowed_cap != Some(span) {
                            self.err(cap_leak(span, "값으로 쓸"));
                        }
                        v.ty
                    }
                    None => {
                        if FORBIDDEN_GLOBALS.contains(&name.as_str())
                            || matches!(name.as_str(), "null" | "this" | "new")
                        {
                            Ty::Unknown
                        } else if self.local_fns.contains(&name) || stdlib::global_fn(&name).is_some() {
                            self.err(
                                Diagnostic::new("MARMOT-E113", span, format!("함수 `{name}`를 값으로 쓸 수 없습니다"))
                                    .hint("함수는 부르기만 합니다. 넘길 때는 화살표 함수로 감쌉니다.")
                                    .fix(format!("items.map((x) => {name}(x))")),
                            );
                            Ty::Unknown
                        } else {
                            self.err(unknown_name(span, &name));
                            Ty::Unknown
                        }
                    }
                }
            }
            ExprKind::Field(recv, _)
                if matches!(&recv.kind, ExprKind::Var(ns)
                    if stdlib::NAMESPACES.contains(&ns.as_str()) && self.lookup(ns).is_none()) =>
            {
                self.call(e, want)
            }
            ExprKind::Field(recv, f) => {
                let f = f.clone();
                let rt = self.infer(recv, None);
                self.field_ty(&rt, &f, span, recv)
            }
            ExprKind::Index(recv, idx) => {
                let rt = self.infer(recv, None);
                let r = self.resolve(&rt);
                match r {
                    Ty::Array(t) => {
                        self.expect(idx, &Ty::Int);
                        Ty::opt(*t)
                    }
                    Ty::Str | Ty::StrLit(_) => {
                        self.infer(idx, None);
                        self.err(str_index(span));
                        Ty::Unknown
                    }
                    Ty::Map(..) => {
                        self.infer(idx, None);
                        self.err(
                            Diagnostic::new("MARMOT-E205", span, "Map은 [ ]로 읽지 않습니다")
                                .hint("m.get(k)가 Option<V>를 돌려줍니다.")
                                .fix("const n = counts.get(word);"),
                        );
                        Ty::Unknown
                    }
                    Ty::Unknown => {
                        self.infer(idx, None);
                        Ty::Unknown
                    }
                    other => {
                        self.infer(idx, None);
                        self.err(
                            Diagnostic::new("MARMOT-E205", span, format!("{}는 [ ]로 읽을 수 없습니다", other.show()))
                                .hint("레코드 필드는 점으로 읽습니다. 키가 정해지지 않은 모음은 Map입니다.")
                                .fix("record.field"),
                        );
                        Ty::Unknown
                    }
                }
            }
            ExprKind::Record(fields) => self.record_lit(fields, want, span),
            ExprKind::Array(items) => {
                let elem_want = match &want_r {
                    Some(Ty::Array(t)) => Some((**t).clone()),
                    _ => None,
                };
                let mut elems: Vec<Ty> = Vec::new();
                for it in items.iter_mut() {
                    match it {
                        ArrElem::Item(x) => {
                            let t = match &elem_want {
                                Some(w) => self.expect(x, w),
                                None => self.infer(x, None),
                            };
                            if contains_cap(&t) {
                                self.err(cap_leak(x.span, "배열에 담을"));
                            }
                            if t == Ty::Regex {
                                self.err(regex_pos(x.span));
                            }
                            elems.push(t);
                        }
                        ArrElem::Spread(x) => {
                            let t = self.infer(x, want);
                            match self.resolve(&t) {
                                Ty::Array(inner) => {
                                    if let Some(w) = &elem_want {
                                        if !self.sub(&inner, w) {
                                            self.err(Diagnostic::new(
                                                "MARMOT-E201",
                                                x.span,
                                                format!("{}[]가 필요한데 {}입니다", w.show(), t.show()),
                                            ));
                                        }
                                    }
                                    elems.push(*inner)
                                }
                                Ty::Unknown => {}
                                other => self.err(Diagnostic::new(
                                    "MARMOT-E201",
                                    x.span,
                                    format!("배열에는 배열만 펼칠 수 있습니다 (지금 {})", other.show()),
                                )),
                            }
                        }
                    }
                }
                match elem_want {
                    Some(w) => Ty::arr(w),
                    None => {
                        if elems.is_empty() {
                            self.err(cannot_infer(span));
                            return Ty::Unknown;
                        }
                        Ty::arr(widen(&self.join(elems)))
                    }
                }
            }
            ExprKind::Binary(op, l, r) => {
                let op = *op;
                self.binary(op, l, r, span)
            }
            ExprKind::Unary(op, x) => match op {
                UnOp::Not => {
                    self.expect_cond(x);
                    Ty::Bool
                }
                UnOp::Neg => {
                    let t = self.infer(x, want);
                    match self.resolve(&t) {
                        Ty::Int => Ty::Int,
                        Ty::Float => Ty::Float,
                        Ty::Decimal => {
                            self.err(dec_op(span, "-"));
                            Ty::Decimal
                        }
                        Ty::Unknown => Ty::Unknown,
                        other => {
                            self.err(Diagnostic::new(
                                "MARMOT-E201",
                                span,
                                format!("-는 int·float에만 씁니다 (지금 {})", other.show()),
                            ));
                            Ty::Unknown
                        }
                    }
                }
            },
            ExprKind::Cond(c, a, b) => {
                self.expect_cond(c);
                let (tn, en) = self.cond_narrow(c);
                self.narrow_frame(&tn);
                let ta = match want {
                    Some(w) => self.expect(a, w),
                    None => self.infer(a, None),
                };
                self.pop();
                self.narrow_frame(&en);
                let tb = match want {
                    Some(w) => self.expect(b, w),
                    None => self.infer(b, None),
                };
                self.pop();
                match want {
                    Some(w) => w.clone(),
                    None => {
                        if self.sub(&ta, &tb) {
                            tb
                        } else if self.sub(&tb, &ta) {
                            ta
                        } else {
                            Ty::union(vec![ta, tb])
                        }
                    }
                }
            }
            ExprKind::Lambda { .. } => {
                self.err(
                    Diagnostic::new("MARMOT-E113", span, "화살표 함수는 표준 함수의 인자로만 씁니다")
                        .hint("map·filter·some·every·toSorted에 넘깁니다.")
                        .fix("items.map((x) => x.id)"),
                );
                Ty::Unknown
            }
            ExprKind::Call { .. } | ExprKind::Method { .. } | ExprKind::StdCall { .. } => self.call(e, want),
        }
    }

    /// The type of values of types `ts` together (array elements): a type that fits in
    /// another one is dropped (`[{ n: 1 }, r]` with `r: R` is `R[]`, as `c ? { n: 1 } : r` is
    /// `R`); what is left is their union.
    fn join(&mut self, ts: Vec<Ty>) -> Ty {
        let mut kept: Vec<Ty> = Vec::new();
        for t in ts {
            if kept.iter().any(|k| self.sub(&t, k)) {
                continue;
            }
            let mut rest = Vec::new();
            for k in kept {
                if !self.sub(&k, &t) {
                    rest.push(k);
                }
            }
            rest.push(t);
            kept = rest;
        }
        Ty::union(kept)
    }

    fn field_ty(&mut self, rt: &Ty, f: &str, span: Span, recv: &Expr) -> Ty {
        let r = self.resolve(rt);
        match &r {
            Ty::Unknown => return Ty::Unknown,
            // TS `.length`: UTF-16 code units (`str.len` counts code points)
            Ty::Str | Ty::StrLit(_) if f == "length" => return Ty::Int,
            t if f == "length" && is_str_union(t) => return Ty::Int,
            Ty::Array(_) if f == "length" => return Ty::Int,
            Ty::Map(..) if f == "size" => return Ty::Int,
            _ => {}
        }
        let vars = self.variants(&r);
        let mut out: Vec<Ty> = Vec::new();
        let mut missing = false;
        for v in &vars {
            match v {
                Ty::Record(fs) => match fs.iter().find(|(n, _)| n == f) {
                    Some((_, t)) => out.push(t.clone()),
                    None => missing = true,
                },
                Ty::Unknown => {}
                _ => missing = true,
            }
        }
        if !missing && !out.is_empty() {
            return Ty::union(out);
        }
        let is_opt_res = matches!(r, Ty::Option(_) | Ty::Result(..))
            || (vars.len() > 1
                && vars.iter().all(|v| matches!(v, Ty::Record(fs) if fs.iter().any(|(n, _)| n == "kind"))));
        if is_opt_res && !out.is_empty() {
            let name = match &recv.kind {
                ExprKind::Var(n) => n.clone(),
                _ => "x".into(),
            };
            let (kind, what) = match f {
                "error" => ("err", "실패"),
                _ => match r {
                    Ty::Result(..) => ("ok", "성공"),
                    _ => ("some", "값이 있는"),
                },
            };
            let first_kind = vars
                .iter()
                .find_map(|v| match v {
                    Ty::Record(fs) if fs.iter().any(|(n, _)| n == f) => {
                        fs.iter().find(|(n, _)| n == "kind").map(|(_, t)| t.show())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| format!("\"{kind}\""));
            self.err(
                Diagnostic::new("MARMOT-E206", span, format!("`{name}`를 열지 않고 .{f}를 읽습니다 ({})", rt.show()))
                    .ts("값이 있다고 믿고 바로 꺼냅니다 (없으면 undefined).")
                    .hint(format!("먼저 kind로 {what} 갈래인지 확인하면 그 안에서 .{f}를 쓸 수 있습니다. 변수는 const나 매개변수여야 좁혀집니다."))
                    .fix(format!("if ({name}.kind === {first_kind}) {{ ... {name}.{f} ... }}")),
            );
            return Ty::union(out);
        }
        self.err(
            Diagnostic::new("MARMOT-E205", span, format!("{}에 필드 `{f}`가 없습니다", rt.show()))
                .hint("레코드 타입에 적은 필드만 읽을 수 있습니다.")
                .fix("타입 선언에 필드를 더하거나 이름을 고치세요."),
        );
        Ty::Unknown
    }

    fn record_lit(&mut self, fields: &mut [RecField], want: Option<&Ty>, span: Span) -> Ty {
        // pick the expected record (a union variant chosen by a literal discriminant)
        let mut target: Option<Vec<(String, Ty)>> = None;
        if let Some(w) = want {
            let vars = self.variants(w);
            let recs: Vec<Vec<(String, Ty)>> =
                vars.iter().filter_map(|v| if let Ty::Record(fs) = v { Some(fs.clone()) } else { None }).collect();
            if recs.len() == 1 {
                target = recs.into_iter().next();
            } else if recs.len() > 1 {
                for f in fields.iter() {
                    if let RecField::Field(n, v) = f {
                        if let ExprKind::Str(lit) = &v.kind {
                            let hit: Vec<&Vec<(String, Ty)>> = recs
                                .iter()
                                .filter(|fs| fs.iter().any(|(fname, t)| fname == n && *t == Ty::StrLit(lit.clone())))
                                .collect();
                            if hit.len() == 1 {
                                target = Some(hit[0].clone());
                                break;
                            }
                        }
                    }
                }
            }
        }
        let mut out: Vec<(String, Ty)> = Vec::new();
        let mut explicit: Vec<String> = Vec::new();
        for f in fields.iter_mut() {
            match f {
                RecField::Spread(x) => {
                    let t = self.infer(x, None);
                    match self.expand(&t) {
                        Ty::Record(fs) => {
                            for (n, t) in fs {
                                out.retain(|(o, _)| *o != n);
                                out.push((n, t));
                            }
                        }
                        Ty::Unknown => {}
                        other => self.err(
                            Diagnostic::new(
                                "MARMOT-E201",
                                x.span,
                                format!("레코드에는 레코드만 펼칠 수 있습니다 (지금 {})", other.show()),
                            )
                            .hint("유니온은 먼저 kind로 좁힌 뒤 펼칩니다."),
                        ),
                    }
                }
                RecField::Field(n, x) => {
                    if explicit.contains(n) {
                        self.err(Diagnostic::new("MARMOT-E214", x.span, format!("필드 `{n}`가 두 번 있습니다")));
                    }
                    explicit.push(n.clone());
                    let fw =
                        target.as_ref().and_then(|fs| fs.iter().find(|(fname, _)| fname == n)).map(|(_, t)| t.clone());
                    let t = match &fw {
                        Some(w) => self.expect(x, w),
                        None => {
                            let t = self.infer(x, None);
                            if target.is_some() {
                                t
                            } else {
                                widen(&t)
                            }
                        }
                    };
                    if contains_cap(&t) {
                        self.err(cap_leak(x.span, "레코드에 담을"));
                    }
                    if t == Ty::Regex {
                        self.err(regex_pos(x.span));
                    }
                    let t = fw.unwrap_or(t);
                    out.retain(|(o, _)| o != n);
                    out.push((n.clone(), t));
                }
            }
        }
        let got = Ty::record(out);
        if let (Some(fs), Ty::Record(gs)) = (&target, &got) {
            let missing: Vec<&String> =
                fs.iter().map(|(n, _)| n).filter(|n| !gs.iter().any(|(g, _)| g == *n)).collect();
            let extra: Vec<&String> = gs.iter().map(|(n, _)| n).filter(|n| !fs.iter().any(|(f, _)| f == *n)).collect();
            if !missing.is_empty() {
                let m: Vec<String> = missing.iter().map(|s| s.to_string()).collect();
                self.err(
                    Diagnostic::new("MARMOT-E201", span, format!("레코드에 필드가 빠졌습니다: {}", m.join(", ")))
                        .ts("빠진 선택 속성은 undefined가 됩니다.")
                        .hint("레코드의 필드는 모두 채웁니다. 없을 수 있는 값은 Option 타입 필드에 none()을 넣습니다.")
                        .fix(format!("{{ ..., {}: ... }}", m.join(": ..., "))),
                );
                return want.cloned().unwrap_or(got);
            }
            if !extra.is_empty() {
                let m: Vec<String> = extra.iter().map(|s| s.to_string()).collect();
                self.err(
                    Diagnostic::new("MARMOT-E201", span, format!("타입에 없는 필드입니다: {}", m.join(", ")))
                        .hint("타입에 적은 필드만 넣습니다."),
                );
                return want.cloned().unwrap_or(got);
            }
            let _ = span;
        }
        got
    }

    fn binary(&mut self, op: BinOp, l: &mut Expr, r: &mut Expr, span: Span) -> Ty {
        if matches!(op, BinOp::And | BinOp::Or) {
            self.expect_cond(l);
            let (tn, fn_) = self.cond_narrow(l);
            self.narrow_frame(if op == BinOp::And { &tn } else { &fn_ });
            self.expect_cond(r);
            self.pop();
            return Ty::Bool;
        }
        let lt = self.infer(l, None);
        let want_r = if lt == Ty::Float { Some(Ty::Float) } else { None };
        let rt = self.infer(r, want_r.as_ref());
        let (a, b) = (self.resolve(&lt), self.resolve(&rt));
        if a == Ty::Int && b == Ty::Float {
            // allow an int literal on the left of a float operation
            if let ExprKind::Int(_) = l.kind {
                l.ty = Ty::Float;
                return self.binary_typed(op, &Ty::Float, &Ty::Float, span, &lt, &rt, None);
            }
        }
        // the operands' own source, when both are written out (not made by lowering `x++`)
        let sides = (l.span.end <= r.span.start
            && span.start <= l.span.start
            && r.span.end <= span.end
            && l.span.start < l.span.end
            && r.span.start < r.span.end)
            .then_some((l.span, r.span));
        self.binary_typed(op, &a, &b, span, &lt, &rt, sides)
    }

    #[allow(clippy::too_many_arguments)]
    fn binary_typed(
        &mut self,
        op: BinOp,
        a: &Ty,
        b: &Ty,
        span: Span,
        lt: &Ty,
        rt: &Ty,
        sides: Option<(Span, Span)>,
    ) -> Ty {
        if *a == Ty::Unknown || *b == Ty::Unknown {
            return if matches!(op, BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge | BinOp::Eq | BinOp::Ne) {
                Ty::Bool
            } else {
                Ty::Unknown
            };
        }
        let strish = |t: &Ty| {
            matches!(t, Ty::Str | Ty::StrLit(_))
                || matches!(t, Ty::Union(i) if i.iter().all(|x| matches!(x, Ty::Str | Ty::StrLit(_))))
        };
        let num = |t: &Ty| matches!(t, Ty::Int | Ty::Float);
        match op {
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => {
                if *a == Ty::Decimal || *b == Ty::Decimal {
                    self.err(dec_op(span, op.text()));
                    return Ty::Decimal;
                }
                if op == BinOp::Add && (strish(a) || strish(b)) {
                    if strish(a) && strish(b) {
                        return Ty::Str;
                    }
                    self.err(
                        Diagnostic::new(
                            "MARMOT-E204",
                            span,
                            format!(
                                "문자열과 {}를 +로 붙일 수 없습니다",
                                if strish(a) { rt.show() } else { lt.show() }
                            ),
                        )
                        .ts("\"a\" + 1 은 \"a1\"이 됩니다 (자동 변환).")
                        .hint("다른 값을 글에 넣을 때는 템플릿을 씁니다.")
                        .fix("`count: ${n}`"),
                    );
                    return Ty::Str;
                }
                if num(a) && num(b) {
                    if a != b {
                        let mut d = Diagnostic::new("MARMOT-E202", span, "int와 float를 섞어 계산할 수 없습니다")
                            .ts("number 하나로 정수와 실수를 섞습니다.")
                            .hint("한쪽을 바꿉니다: toFloat(n)은 int→float, floatToInt(x)는 float→Option<int>.")
                            .fix("toFloat(count) * ratio");
                        if let Some((ls, rs)) = sides {
                            // TS computes in doubles: the int side becomes a float, same result
                            let int_side = if *a == Ty::Int { ls } else { rs };
                            d = d.edit(Edit::new(int_side).t("toFloat(").s(int_side).t(")"));
                        }
                        self.err(d);
                        return Ty::Float;
                    }
                    if op == BinOp::Div && *a == Ty::Int {
                        let mut d = Diagnostic::new("MARMOT-E202", span, "int / int는 쓸 수 없습니다")
                            .ts("7 / 2 는 3.5입니다.")
                            .hint("정수 나눗셈은 intDiv(a, b)(0 쪽으로 버림), 실수 나눗셈은 toFloat로 바꿔서 합니다.")
                            .fix("intDiv(total, count)  또는  toFloat(total) / toFloat(count)");
                        if let Some((ls, rs)) = sides {
                            // what TS computes (a double); intDiv would be a different number
                            d = d.edit(Edit::new(span).t("toFloat(").s(ls).t(") / toFloat(").s(rs).t(")"));
                        }
                        self.err(d);
                        return Ty::Int;
                    }
                    return a.clone();
                }
                self.err(Diagnostic::new(
                    "MARMOT-E201",
                    span,
                    format!("{}는 {}와 {}에 쓸 수 없습니다", op.text(), lt.show(), rt.show()),
                ));
                Ty::Unknown
            }
            BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                if *a == Ty::Decimal || *b == Ty::Decimal {
                    self.err(dec_op(span, op.text()));
                } else if strish(a) || strish(b) {
                    let mut d = Diagnostic::new("MARMOT-E204", span, "문자열은 <, >로 비교하지 않습니다")
                        .ts("문자열 <는 UTF-16 단위로 비교합니다. 숫자 글끼리는 \"10\" < \"9\"가 참입니다.")
                        .hint("str.compare(a, b)가 같은 UTF-16 순서로 -1·0·1을 돌려줍니다.")
                        .fix("str.compare(a, b) < 0");
                    if let (Some((ls, rs)), true) = (sides, strish(a) && strish(b)) {
                        // the same order as TS's operator: same result
                        d = d.edit(
                            Edit::new(span).t("str.compare(").s(ls).t(", ").s(rs).t(format!(") {} 0", op.text())),
                        );
                    }
                    self.err(d);
                } else if num(a) && num(b) && a != b {
                    self.err(
                        Diagnostic::new("MARMOT-E202", span, "int와 float를 비교할 수 없습니다").fix("toFloat(n) < x"),
                    );
                } else if !(num(a) && num(b)) {
                    self.err(Diagnostic::new(
                        "MARMOT-E201",
                        span,
                        format!("{}는 int·float에만 씁니다 ({}, {})", op.text(), lt.show(), rt.show()),
                    ));
                }
                Ty::Bool
            }
            BinOp::Eq | BinOp::Ne => {
                let prim = |t: &Ty| matches!(t, Ty::Int | Ty::Float | Ty::Bool) || strish(t);
                if *a == Ty::Decimal || *b == Ty::Decimal {
                    self.err(dec_op(span, op.text()));
                } else if !prim(a) || !prim(b) {
                    self.err(
                        Diagnostic::new(
                            "MARMOT-E209",
                            span,
                            format!(
                                "{}에는 {}를 쓸 수 없습니다",
                                if prim(a) { rt.show() } else { lt.show() },
                                op.text()
                            ),
                        )
                        .ts("레코드·배열의 ===는 같은 객체인지(참조) 비교합니다.")
                        .hint("값이 같은지 보려면 equals(a, b), 판별 유니온은 kind를 비교합니다.")
                        .fix("equals(a, b)  /  a.kind === \"some\""),
                    );
                } else if strish(a) && strish(b) {
                    let lits = |t: &Ty| -> Option<Vec<Ty>> {
                        match t {
                            Ty::StrLit(_) => Some(vec![t.clone()]),
                            Ty::Union(i) if i.iter().all(|x| matches!(x, Ty::StrLit(_))) => Some(i.clone()),
                            _ => None,
                        }
                    };
                    if let (Some(x), Some(y)) = (lits(a), lits(b)) {
                        if !x.iter().any(|t| y.contains(t)) {
                            self.err(
                                Diagnostic::new(
                                    "MARMOT-E201",
                                    span,
                                    format!("{}와 {}는 같을 수 없습니다", lt.show(), rt.show()),
                                )
                                .hint("리터럴 유니온에 없는 값과 비교하고 있습니다. 철자를 확인하세요."),
                            );
                        }
                    }
                } else if !(a == b || (num(a) && num(b) && a == b)) {
                    let msg = if num(a) && num(b) { "MARMOT-E202" } else { "MARMOT-E201" };
                    self.err(
                        Diagnostic::new(msg, span, format!("{}와 {}는 비교할 수 없습니다", lt.show(), rt.show()))
                            .hint("두 쪽 타입이 같아야 합니다."),
                    );
                }
                Ty::Bool
            }
            BinOp::And | BinOp::Or => Ty::Bool,
        }
    }

    // ---------- calls ----------

    fn call(&mut self, e: &mut Expr, want: Option<&Ty>) -> Ty {
        let span = e.span;
        // namespace call `str.len(x)` → StdCall; constant `Math.PI` → StdCall without arguments
        if let ExprKind::Method { recv, name, args, targs } = &mut e.kind {
            if let ExprKind::Var(ns) = &recv.kind {
                if stdlib::NAMESPACES.contains(&ns.as_str()) && self.lookup(ns).is_none() {
                    if stdlib::ns_const(ns, name).is_some() {
                        self.err(Diagnostic::new(
                            "MARMOT-E205",
                            span,
                            format!("`{ns}.{name}`는 함수가 아니라 값입니다"),
                        ));
                    }
                    let full = format!("{ns}.{name}");
                    let args = std::mem::take(args);
                    let targs = std::mem::take(targs);
                    e.kind = ExprKind::StdCall { name: full, args, targs };
                }
            }
        }
        if let ExprKind::Field(recv, name) = &e.kind {
            if let ExprKind::Var(ns) = &recv.kind {
                if stdlib::NAMESPACES.contains(&ns.as_str()) && self.lookup(ns).is_none() {
                    let full = format!("{ns}.{name}");
                    let t = stdlib::ns_const(ns, name);
                    e.kind = ExprKind::StdCall { name: full.clone(), args: Vec::new(), targs: Vec::new() };
                    return match t {
                        Some(t) => t,
                        None => {
                            self.err(Diagnostic::new("MARMOT-E205", span, format!("값 `{full}`는 없습니다")));
                            Ty::Unknown
                        }
                    };
                }
            }
        }
        match &mut e.kind {
            ExprKind::Call { name, args, targs } => {
                let name = name.clone();
                if let Some(f) = self.fns.get(&name).cloned() {
                    if !f.tparams.is_empty() {
                        self.facts.calls.entry(self.current_fn.clone()).or_default().push((name.clone(), span));
                        if self.in_const_init {
                            self.err(Diagnostic::new(
                                "MARMOT-E114",
                                span,
                                "모듈 맨 위 const에서는 사용자 함수를 부를 수 없습니다",
                            ));
                        }
                        // instantiate: T_i → inference variable i
                        let vars: Vec<Ty> = (0..f.tparams.len() as u32).map(Ty::Var).collect();
                        let sig = Sig {
                            vars: f.tparams.len() as u32,
                            params: f.params.iter().map(|p| subst_params(p, &f.tparams, &vars)).collect(),
                            ret: subst_params(&f.ret, &f.tparams, &vars),
                            min: f.params.len(),
                            rest: false,
                        };
                        let explicit = targs.clone();
                        let t = self.apply_sig(local_name(&name), &sig, args, want, span, &explicit);
                        *targs = self.last_subst.iter().map(|x| x.clone().unwrap_or(Ty::Unknown)).collect();
                        return t;
                    }
                    if !targs.is_empty() {
                        self.err(Diagnostic::new(
                            "MARMOT-E212",
                            span,
                            format!("`{}`는 제네릭 함수가 아니라 타입 인자를 받지 않습니다", local_name(&name)),
                        ));
                    }
                    self.facts.calls.entry(self.current_fn.clone()).or_default().push((name.clone(), span));
                    if self.in_const_init {
                        self.err(
                            Diagnostic::new(
                                "MARMOT-E114",
                                span,
                                "모듈 맨 위 const에서는 사용자 함수를 부를 수 없습니다",
                            )
                            .ts("모듈을 불러올 때 함수를 실행합니다 (초기화 순서 문제).")
                            .hint("맨 위 const는 리터럴·표준 함수·앞의 const로만 만듭니다.")
                            .fix("함수 안에서 부르세요."),
                        );
                    }
                    if args.len() != f.params.len() {
                        // a method's receiver is its first parameter: count what was written
                        let recv = usize::from(f.params.first().is_some_and(|_| self.is_method(&name)));
                        self.err(arity(span, local_name(&name), f.params.len() - recv, args.len() - recv));
                    }
                    for (a, p) in args.iter_mut().zip(f.params.iter()) {
                        if matches!(p, Ty::Cap(_)) {
                            if let ExprKind::Var(_) = a.kind {
                                self.allowed_cap = Some(a.span);
                            }
                        }
                        self.expect(a, p);
                        self.allowed_cap = None;
                        if a.ty == Ty::Regex {
                            self.err(regex_pos(a.span));
                        }
                    }
                    for a in args.iter_mut().skip(f.params.len()) {
                        self.infer(a, None);
                    }
                    return f.ret;
                }
                if let Some(sig) = stdlib::global_fn(&name) {
                    let explicit = targs.clone();
                    let t = self.apply_sig(&name, &sig, args, want, span, &explicit);
                    self.std_extra(&name, args, &t, span);
                    return t;
                }
                for a in args.iter_mut() {
                    self.infer(a, None);
                }
                if let Some(class) = name.strip_suffix(".new") {
                    self.err(
                        Diagnostic::new(
                            "MARMOT-E103",
                            span,
                            format!("`{}`는 class가 아니라 new를 쓸 수 없습니다", local_name(class)),
                        )
                        .ts("new로 객체를 만듭니다.")
                        .hint("new는 이 프로그램의 class에만 씁니다. 레코드는 리터럴로 만듭니다.")
                        .fix("const p: Point = { x: 1, y: 2 };"),
                    );
                } else if !FORBIDDEN_GLOBALS.contains(&name.as_str()) {
                    if self.lookup(&name).is_some() {
                        self.err(Diagnostic::new("MARMOT-E113", span, format!("`{name}`는 함수가 아닙니다")));
                    } else {
                        self.err(unknown_name(span, &name));
                    }
                }
                Ty::Unknown
            }
            ExprKind::StdCall { name, args, targs } => {
                let name = name.clone();
                let (ns, f) = name.split_once('.').unwrap_or(("", ""));
                match stdlib::ns_fn(ns, f) {
                    Some(sig) => {
                        let explicit = targs.clone();
                        let t = self.apply_sig(&name, &sig, args, want, span, &explicit);
                        self.std_extra(&name, args, &t, span);
                        if name == "http.match" {
                            return self.route_type(args, span);
                        }
                        t
                    }
                    None => {
                        for a in args.iter_mut() {
                            self.infer(a, None);
                        }
                        if let Some((code, hint, fix)) = stdlib::missing_ns_advice(ns, f) {
                            self.err(Diagnostic::new(code, span, format!("`{name}`는 없습니다")).hint(hint).fix(fix));
                        } else if stdlib::ns_const(ns, f).is_some() {
                            // reported where the call was rewritten
                        } else {
                            self.err(
                                Diagnostic::new("MARMOT-E205", span, format!("표준 함수 `{name}`는 없습니다"))
                                    .hint("표준 함수 목록은 docs/marmot-rules.md 4절에 있습니다."),
                            );
                        }
                        Ty::Unknown
                    }
                }
            }
            ExprKind::Method { recv, name, args, targs } => {
                let name = name.clone();
                let explicit = targs.clone();
                if let ExprKind::Var(_) = recv.kind {
                    self.allowed_cap = Some(recv.span);
                }
                let before = self.diags.len();
                let rt = self.infer(recv, None);
                self.allowed_cap = None;
                // a class method: `x.m(a)` → `P.m(x, a)`
                if let Ty::Named(c) | Ty::App(c, _) = &rt {
                    let full = member_name(c, &name);
                    if self.classes.contains(c) && self.fns.contains_key(&full) {
                        // the receiver is checked again as the first argument
                        self.diags.truncate(before);
                        let recv = std::mem::replace(recv, Box::new(Expr::new(ExprKind::Int(0), span)));
                        let mut all = vec![*recv];
                        all.append(args);
                        // explicit `x.m<U>()` names only the method's own type parameters
                        let targs = match (&rt, explicit.is_empty()) {
                            (Ty::App(_, cargs), false) => cargs.iter().cloned().chain(explicit).collect(),
                            _ => explicit,
                        };
                        e.kind = ExprKind::Call { name: full, args: all, targs };
                        return self.call(e, want);
                    }
                }
                let r = self.resolve(&rt);
                if r == Ty::Unknown {
                    for a in args.iter_mut() {
                        self.infer(a, None);
                    }
                    return Ty::Unknown;
                }
                if r == Ty::Cap(Cap::Workers) && name == "start" {
                    return self.worker_start(args, span);
                }
                // a union of string literals is a string (as in TS)
                let r = if is_str_union(&r) { Ty::Str } else { r };
                if let Some(mut sig) = stdlib::method(&r, &name) {
                    if let (Ty::Array(el), "toSorted", true) = (&r, name.as_str(), args.is_empty()) {
                        if !self.sub(el, &Ty::Str) {
                            self.err(
                                Diagnostic::new(
                                    "MARMOT-E212",
                                    span,
                                    format!("비교 함수 없는 toSorted()는 string[]에만 씁니다 (지금 {})", rt.show()),
                                )
                                .ts("비교 함수가 없으면 값을 글로 바꿔 비교합니다 (10이 9보다 앞).")
                                .hint("비교 함수를 넘깁니다. 수는 (a, b) => a - b가 아니라 정수를 돌려주는 식으로 씁니다.")
                                .fix("xs.toSorted((a, b) => a < b ? -1 : a > b ? 1 : 0)"),
                            );
                        }
                    }
                    if let (Ty::Array(el), "includes" | "indexOf" | "lastIndexOf") = (&r, name.as_str()) {
                        let prim = matches!(self.resolve(el), Ty::Int | Ty::Float | Ty::Bool | Ty::Str | Ty::StrLit(_))
                            || matches!(self.resolve(el), Ty::Union(ref i) if i.iter().all(|x| matches!(x, Ty::StrLit(_))));
                        if !prim {
                            self.err(
                                Diagnostic::new(
                                    "MARMOT-E209",
                                    span,
                                    format!("{name}는 기본값(문자열·수·불리언) 배열에만 씁니다"),
                                )
                                .ts("includes는 ===(참조)로 찾습니다.")
                                .hint("레코드는 some과 equals로 찾습니다.")
                                .fix("items.some((x) => equals(x, target))"),
                            );
                        }
                        // literal-union arrays accept any string to search for
                        if matches!(self.resolve(el), Ty::StrLit(_) | Ty::Union(_)) {
                            sig.params = vec![Ty::Str];
                            sig.min = 1;
                        }
                    }
                    if let (Ty::Array(el), "join") = (&r, name.as_str()) {
                        if !self.sub(el, &Ty::Str) {
                            self.err(
                                Diagnostic::new(
                                    "MARMOT-E204",
                                    span,
                                    format!("join은 string[]에만 씁니다 (지금 {})", rt.show()),
                                )
                                .hint("먼저 map으로 글로 바꿉니다.")
                                .fix("items.map((n) => `${n}`).join(\",\")"),
                            );
                        }
                    }
                    let t = self.apply_sig(&name, &sig, args, want, span, &explicit);
                    if let (Ty::Cap(Cap::Db), "findBy", [table, field, value]) = (&r, name.as_str(), &args[..]) {
                        self.check_find_by(table, field, value);
                    }
                    return t;
                }
                for a in args.iter_mut() {
                    self.infer(a, None);
                }
                if let Some((code, hint, fix)) = stdlib::missing_method_advice(&r, &name) {
                    let mut d = Diagnostic::new(code, span, format!("{}에는 .{name}()이 없습니다", rt.show()))
                        .ts(format!(".{name}()을 씁니다."))
                        .hint(hint)
                        .fix(fix);
                    if name == "forEach" {
                        if let Some((call, stmt)) = self.for_each_stmt.filter(|(call, _)| *call == span) {
                            debug_assert_eq!(call, span);
                            if let Some(e) = for_each_edit(&r, recv.span, args, stmt) {
                                d = d.edit(e);
                            }
                        }
                    }
                    self.err(d);
                } else {
                    self.err(
                        Diagnostic::new("MARMOT-E205", span, format!("{}에는 .{name}()이 없습니다", rt.show()))
                            .hint("쓸 수 있는 메서드는 docs/marmot-rules.md 4·5절에 있습니다."),
                    );
                }
                Ty::Unknown
            }
            _ => Ty::Unknown,
        }
    }

    /// `workers.start(handler, …capabilities)`: `handler` is a top-level function
    /// `(msg: In, …capabilities): Out` run on its own thread for each message. Messages and
    /// answers are copied between threads, so `In` and `Out` must be plain data (as for
    /// `json.decode`: no capabilities, functions, tables, workers or classes). The handler's
    /// capabilities are passed here, so the caller must hold them.
    fn worker_start(&mut self, args: &mut [Expr], span: Span) -> Ty {
        let shape = |d: Diagnostic| {
            d.ts("new Worker(\"worker.js\")로 다른 파일을 띄우고 onmessage로 받습니다.")
                .hint("워커는 맨 위 함수 하나입니다: 메시지 하나를 받아 답 하나를 돌려줍니다. 그 함수가 쓰는 능력은 start에 함께 넘깁니다.")
                .fix("const w = workers.start(square);  workers.postMessage(w, 7);  const r = workers.receive(w);")
        };
        let f = match args.first() {
            Some(Expr { kind: ExprKind::Var(q), .. })
                if self.fns.contains_key(q) && self.lookup(local_name(q)).is_none() =>
            {
                q.clone()
            }
            _ => {
                for a in args.iter_mut() {
                    self.infer(a, None);
                }
                self.err(shape(Diagnostic::new("MARMOT-E113", span, "workers.start에는 맨 위 함수의 이름을 넘깁니다")));
                return Ty::Unknown;
            }
        };
        let sig = self.fns[&f].clone();
        let name = local_name(&f).to_string();
        let caps: Vec<Ty> = sig.params.iter().skip(1).cloned().collect();
        let plain = |c: &Self, t: &Ty| c.plain_data(t, &mut Vec::new());
        let ok_shape = sig.tparams.is_empty()
            && !sig.params.is_empty()
            && caps.iter().all(|t| matches!(t, Ty::Cap(_)))
            && args.len() == sig.params.len();
        if !ok_shape {
            self.err(shape(Diagnostic::new(
                "MARMOT-E113",
                span,
                format!(
                    "워커 함수 `{name}`는 제네릭이 아니고 (메시지, …능력)을 받아야 하며, start에는 그 능력들을 넘깁니다 (지금 인자 {}개, 매개변수 {}개)",
                    args.len().saturating_sub(1),
                    sig.params.len().saturating_sub(1)
                ),
            )));
        }
        for (a, want) in args.iter_mut().skip(1).zip(caps.iter()) {
            if let ExprKind::Var(_) = a.kind {
                self.allowed_cap = Some(a.span);
            }
            self.expect(a, want);
            self.allowed_cap = None;
        }
        let (msg, out) = (sig.params.first().cloned().unwrap_or(Ty::Unknown), sig.ret.clone());
        for (what, t) in [("메시지", &msg), ("답", &out)] {
            if !matches!(t, Ty::Unknown) && !plain(self, t) {
                self.err(
                    Diagnostic::new(
                        "MARMOT-E201",
                        span,
                        format!("워커의 {what} 타입 {}는 스레드 사이로 복사할 수 없습니다", t.show()),
                    )
                    .ts("postMessage는 구조적 복제로 값을 복사합니다(함수·class 인스턴스의 메서드는 사라짐).")
                    .hint("메시지와 답은 데이터 타입(수·글·논리값·decimal·배열·Map·레코드·유니언)이어야 합니다.")
                    .fix("type Job = { id: string; n: int };"),
                );
            }
        }
        // the caller depends on the handler (effects, recursion)
        self.facts.calls.entry(self.current_fn.clone()).or_default().push((f, span));
        self.worker_starts.insert(span);
        if self.in_const_init {
            self.err(Diagnostic::new("MARMOT-E114", span, "모듈 맨 위 const에서는 워커를 시작할 수 없습니다"));
        }
        Ty::Worker(Box::new(msg), Box::new(out))
    }

    /// Generic application: bind from the expected type, then arguments, then lambdas.
    fn apply_sig(
        &mut self,
        name: &str,
        sig: &Sig,
        args: &mut [Expr],
        want: Option<&Ty>,
        span: Span,
        explicit: &[Ty],
    ) -> Ty {
        let mut s: Vec<Option<Ty>> = vec![None; sig.vars as usize];
        if !explicit.is_empty() {
            if explicit.len() == sig.vars as usize {
                for (i, t) in explicit.iter().enumerate() {
                    self.validate_ty(t, span, false);
                    s[i] = Some(t.clone());
                }
            } else {
                self.err(Diagnostic::new(
                    "MARMOT-E212",
                    span,
                    format!("{name}에는 타입 인자가 {}개 필요합니다 (지금 {})", sig.vars, explicit.len()),
                ));
            }
        }
        let fitted;
        let sig = match sig.for_args(args.len()) {
            Some(params) => {
                fitted = Sig { params, ..sig.clone() };
                &fitted
            }
            None => {
                let want = if sig.rest {
                    format!("{}개 이상", sig.min)
                } else if sig.min < sig.params.len() {
                    format!("{}~{}개", sig.min, sig.params.len())
                } else {
                    format!("{}개", sig.params.len())
                };
                self.err(Diagnostic::new(
                    "MARMOT-E212",
                    span,
                    format!("{name}에는 인자가 {want} 필요한데 {}개입니다", args.len()),
                ));
                sig
            }
        };
        if let Some(w) = want {
            if contains_var(&sig.ret) {
                self.bind_from(&sig.ret, w, &mut s, 0);
            }
        }
        // non-lambda args first
        for (a, p) in args.iter_mut().zip(sig.params.iter()) {
            if matches!(a.kind, ExprKind::Lambda { .. }) {
                continue;
            }
            let p_now = subst(p, &s);
            let cap_param = matches!(p_now, Ty::Cap(_));
            if cap_param {
                if let ExprKind::Var(_) = a.kind {
                    self.allowed_cap = Some(a.span);
                }
            }
            let t = if contains_var(&p_now) { self.infer(a, None) } else { self.expect(a, &p_now) };
            self.allowed_cap = None;
            if contains_cap(&t) && !cap_param {
                self.err(cap_leak(a.span, "넘길"));
            }
            if contains_var(&p_now) && !self.unify(&p_now, &t, &mut s) {
                self.err(Diagnostic::new(
                    "MARMOT-E201",
                    a.span,
                    format!(
                        "{name}의 인자 타입이 맞지 않습니다: {}가 필요한데 {}입니다",
                        subst(p, &s).show(),
                        t.show()
                    ),
                ));
            }
        }
        // lambdas
        for (a, p) in args.iter_mut().zip(sig.params.iter()) {
            if !matches!(a.kind, ExprKind::Lambda { .. }) {
                continue;
            }
            let p_now = subst(p, &s);
            let Ty::Fn(ps, r) = p_now else {
                self.err(Diagnostic::new("MARMOT-E113", a.span, format!("{name}에는 함수를 넘기지 않습니다")));
                continue;
            };
            let t = self.lambda(a, &ps, &r);
            if let Ty::Fn(_, got_r) = &t {
                if contains_var(&r) {
                    self.unify(&r, got_r, &mut s);
                }
            }
        }
        let ret = subst(&sig.ret, &s);
        self.last_subst = s;
        if contains_var(&ret) {
            self.err(cannot_infer(span));
            return Ty::Unknown;
        }
        ret
    }

    fn bind_from(&self, pat: &Ty, t: &Ty, s: &mut Vec<Option<Ty>>, d: u32) {
        if d > MAX_DEPTH {
            return;
        }
        match pat {
            Ty::Var(i) => {
                if s[*i as usize].is_none() && !contains_var(t) && *t != Ty::Unknown {
                    s[*i as usize] = Some(t.clone());
                }
            }
            Ty::App(n, pa) => match t {
                Ty::App(m, ta) if n == m && pa.len() == ta.len() => {
                    for (x, y) in pa.iter().zip(ta.iter()) {
                        self.bind_from(x, y, s, d + 1);
                    }
                }
                _ => {
                    let body = self.resolve(pat);
                    self.bind_from(&body, t, s, d + 1);
                }
            },
            _ => {
                let t = self.resolve(t);
                match (pat, &t) {
                    (Ty::Record(f1), Ty::Record(f2)) if f1.len() == f2.len() => {
                        for ((n1, a), (n2, b)) in f1.iter().zip(f2.iter()) {
                            if n1 == n2 {
                                self.bind_from(a, b, s, d + 1);
                            }
                        }
                    }
                    (Ty::Option(a), Ty::Option(b)) | (Ty::Array(a), Ty::Array(b)) | (Ty::Table(a), Ty::Table(b)) => {
                        self.bind_from(a, b, s, d + 1)
                    }
                    (Ty::Result(a1, b1), Ty::Result(a2, b2))
                    | (Ty::Map(a1, b1), Ty::Map(a2, b2))
                    | (Ty::Worker(a1, b1), Ty::Worker(a2, b2)) => {
                        self.bind_from(a1, a2, s, d + 1);
                        self.bind_from(b1, b2, s, d + 1);
                    }
                    _ => {}
                }
            }
        }
    }

    fn unify(&self, pat: &Ty, t: &Ty, s: &mut Vec<Option<Ty>>) -> bool {
        match pat {
            Ty::Var(i) => match s[*i as usize].clone() {
                Some(bound) => {
                    if self.sub(t, &bound) {
                        true
                    } else if self.sub(&bound, t) {
                        s[*i as usize] = Some(widen(t));
                        true
                    } else {
                        false
                    }
                }
                None => {
                    if *t != Ty::Unknown {
                        s[*i as usize] = Some(widen(t));
                    }
                    true
                }
            },
            _ if !contains_var(pat) => self.sub(t, pat),
            Ty::App(n, pa) => match t {
                Ty::App(m, ta) if n == m && pa.len() == ta.len() => {
                    pa.iter().zip(ta.iter()).all(|(x, y)| self.unify(x, y, s))
                }
                _ => {
                    let body = self.resolve(pat);
                    body != Ty::Unknown && self.unify(&body, t, s)
                }
            },
            _ => {
                let rt = self.resolve(t);
                match (pat, &rt) {
                    (Ty::Record(f1), Ty::Record(f2)) => {
                        f1.len() == f2.len()
                            && f1.iter().zip(f2.iter()).all(|((n1, a), (n2, b))| n1 == n2 && self.unify(a, b, s))
                    }
                    (Ty::Fn(p1, r1), Ty::Fn(p2, r2)) => {
                        p1.len() >= p2.len()
                            && p1.iter().zip(p2.iter()).all(|(a, b)| self.unify(a, b, s))
                            && self.unify(r1, r2, s)
                    }
                    (Ty::Union(pv), Ty::Union(tv)) if pv.len() == tv.len() => {
                        pv.iter().zip(tv.iter()).all(|(a, b)| self.unify(a, b, s))
                    }
                    (Ty::Union(pv), _) => {
                        // one variant of a union pattern (e.g. a narrowed value)
                        for v in pv {
                            let mut trial = s.clone();
                            if self.unify(v, &rt, &mut trial) {
                                *s = trial;
                                return true;
                            }
                        }
                        false
                    }
                    (Ty::Option(a), Ty::Option(b)) | (Ty::Array(a), Ty::Array(b)) | (Ty::Table(a), Ty::Table(b)) => {
                        self.unify(a, b, s)
                    }
                    (Ty::Result(a1, b1), Ty::Result(a2, b2))
                    | (Ty::Map(a1, b1), Ty::Map(a2, b2))
                    | (Ty::Worker(a1, b1), Ty::Worker(a2, b2)) => self.unify(a1, a2, s) && self.unify(b1, b2, s),
                    (_, Ty::Unknown) => true,
                    (Ty::Option(_), Ty::Union(_)) | (Ty::Result(..), Ty::Union(_)) => {
                        // a narrowed Option/Result variant
                        let ex = self.expand(&subst(pat, s));
                        self.sub(&rt, &ex)
                    }
                    _ => false,
                }
            }
        }
    }

    fn lambda(&mut self, e: &mut Expr, ps: &[Ty], r: &Ty) -> Ty {
        let span = e.span;
        let ExprKind::Lambda { params, ret, body } = &mut e.kind else { return Ty::Unknown };
        if params.len() > ps.len() {
            self.err(arity(span, "화살표 함수", ps.len(), params.len()));
        }
        self.lambda_floors.push(self.scopes.len());
        self.push();
        let mut ptys = Vec::new();
        for (p, want) in params.iter_mut().zip(ps.iter()) {
            let t = match &p.ty {
                Some(t) => {
                    let t = t.clone();
                    self.validate_ty(&t, p.span, false);
                    if !self.sub(want, &t) {
                        self.err(Diagnostic::new(
                            "MARMOT-E201",
                            p.span,
                            format!("매개변수 타입이 맞지 않습니다: {}가 들어옵니다", want.show()),
                        ));
                    }
                    t
                }
                None => {
                    if contains_var(want) {
                        self.err(cannot_infer(p.span));
                        Ty::Unknown
                    } else {
                        want.clone()
                    }
                }
            };
            p.ty = Some(t.clone());
            ptys.push(t.clone());
            self.declare(&p.name.clone(), t, VarKind::Param, p.span);
        }
        let declared_ret = ret.clone().or_else(|| if contains_var(r) { None } else { Some(r.clone()) });
        let out_ret = match body {
            LambdaBody::Expr(x) => match &declared_ret {
                Some(rt) => {
                    self.expect(x, rt);
                    rt.clone()
                }
                None => {
                    let t = self.infer(x, None);
                    widen(&t)
                }
            },
            LambdaBody::Block(b) => {
                self.ret_stack.push(declared_ret.clone());
                self.lambda_returns.push(Vec::new());
                let exits = self.check_block(b);
                let rets = self.lambda_returns.pop().unwrap_or_default();
                self.ret_stack.pop();
                if !exits {
                    self.err(missing_return(span, "화살표 함수"));
                }
                match &declared_ret {
                    Some(rt) => rt.clone(),
                    None => widen(&Ty::union(rets)),
                }
            }
        };
        self.pop();
        self.lambda_floors.pop();
        *ret = Some(out_ret.clone());
        Ty::fun(ptys, out_ret)
    }

    /// `db.findBy(t, "field", value)`: a literal name of a primitive field of the row type, and a
    /// value of that field's type.
    fn check_find_by(&mut self, table: &Expr, field: &Expr, value: &Expr) {
        let Ty::Table(row) = self.resolve(&table.ty) else { return };
        let ExprKind::Str(name) = &field.kind else {
            self.err(
                Diagnostic::new("MARMOT-E201", field.span, "findBy의 필드 이름은 문자열 리터럴이어야 합니다")
                    .hint("검증기가 행 타입에 그 필드가 있는지, 값의 타입이 맞는지 봅니다.")
                    .fix("db.findBy(todos, \"done\", false)"),
            );
            return;
        };
        let Ty::Record(fs) = self.resolve(&row) else { return };
        let Some((_, ft)) = fs.iter().find(|(n, _)| n == name) else {
            self.err(Diagnostic::new("MARMOT-E205", field.span, format!("{}에 필드 `{name}`가 없습니다", row.show())));
            return;
        };
        let ft = self.resolve(ft);
        let prim = matches!(ft, Ty::Int | Ty::Float | Ty::Bool | Ty::Str | Ty::StrLit(_))
            || matches!(&ft, Ty::Union(i) if i.iter().all(|x| matches!(x, Ty::StrLit(_))));
        if !prim {
            self.err(
                Diagnostic::new(
                    "MARMOT-E201",
                    field.span,
                    format!("findBy는 기본값 필드에만 씁니다 (`{name}`: {})", ft.show()),
                )
                .hint("int·float·boolean·string 필드로 찾고, 나머지는 filter로 거릅니다."),
            );
            return;
        }
        let want = if matches!(ft, Ty::StrLit(_) | Ty::Union(_)) { Ty::Str } else { ft.clone() };
        if !self.sub(&value.ty, &want) {
            self.err(Diagnostic::new(
                "MARMOT-E201",
                value.span,
                format!("`{name}`은(는) {}인데 값은 {}입니다", ft.show(), value.ty.show()),
            ));
        }
    }

    /// `http.match(req, method, "/todos/:id")`: `Option<{ id: string }>`, one field per `:name`
    /// of the pattern, which must be a string literal.
    fn route_type(&mut self, args: &[Expr], span: Span) -> Ty {
        let Some(ExprKind::Str(pattern)) = args.get(2).map(|a| &a.kind) else {
            self.err(
                Diagnostic::new("MARMOT-E201", span, "http.match의 패턴은 문자열 리터럴이어야 합니다")
                    .hint("패턴의 `:이름` 조각들이 결과 레코드의 필드가 됩니다.")
                    .fix("http.match(req, \"GET\", \"/todos/:id\")"),
            );
            return Ty::opt(Ty::Record(Vec::new()));
        };
        let mut names: Vec<String> = Vec::new();
        for seg in pattern.split('/') {
            if let Some(n) = seg.strip_prefix(':') {
                if n.is_empty() || names.iter().any(|x| x == n) {
                    self.err(Diagnostic::new(
                        "MARMOT-E201",
                        args[2].span,
                        format!("http.match 패턴의 `:{n}`이 비었거나 두 번 나옵니다"),
                    ));
                    continue;
                }
                names.push(n.to_string());
            }
        }
        names.sort();
        Ty::opt(Ty::Record(names.into_iter().map(|n| (n, Ty::Str)).collect()))
    }

    /// A type `json.decode` can read: data only, with no type parameter left.
    fn plain_data(&self, t: &Ty, seen: &mut Vec<String>) -> bool {
        match t {
            Ty::Int | Ty::Float | Ty::Decimal | Ty::Bool | Ty::Str | Ty::StrLit(_) => true,
            Ty::Array(x) | Ty::Option(x) => self.plain_data(x, seen),
            Ty::Map(a, b) | Ty::Result(a, b) => self.plain_data(a, seen) && self.plain_data(b, seen),
            Ty::Record(fs) => fs.iter().all(|(_, x)| self.plain_data(x, seen)),
            Ty::Union(xs) => xs.iter().all(|x| self.plain_data(x, seen)),
            Ty::Named(n) | Ty::App(n, _) if self.classes.contains(n) => false,
            Ty::Worker(..) => false,
            Ty::Named(_) | Ty::App(..) => {
                let key = t.show();
                if seen.contains(&key) {
                    return true;
                }
                seen.push(key);
                match self.resolve(t) {
                    Ty::Unknown => false,
                    body => self.plain_data(&body, seen),
                }
            }
            _ => false,
        }
    }

    /// Extra rules of specific std functions.
    fn std_extra(&mut self, name: &str, args: &[Expr], t: &Ty, span: Span) {
        match name {
            "Math.abs" | "Math.sign" | "Math.min" | "Math.max" => {
                if !matches!(self.resolve(t), Ty::Int | Ty::Float | Ty::Unknown) {
                    self.err(
                        Diagnostic::new(
                            "MARMOT-E201",
                            span,
                            format!("{name}는 int나 float에 씁니다 (지금 {})", t.show()),
                        )
                        .hint("인자는 모두 int이거나 모두 float입니다. 섞을 때는 toFloat(n)."),
                    );
                }
            }
            "json.encode" => {
                if args.first().is_some_and(|a| contains_param(&a.ty)) {
                    self.err(
                        Diagnostic::new(
                            "MARMOT-E201",
                            span,
                            format!("{name}에는 타입 매개변수(T)가 든 값을 쓸 수 없습니다"),
                        )
                        .hint(
                            "JSON·DB 경계에서는 구체 타입이 필요합니다. 제네릭 함수 밖에서, 구체 타입 값으로 부르세요.",
                        ),
                    );
                }
            }
            "json.decode" => {
                let Ty::Result(want, _) = t else { return };
                if matches!(**want, Ty::Unknown) {
                    return;
                }
                if !self.plain_data(want, &mut Vec::new()) {
                    self.err(
                        Diagnostic::new(
                            "MARMOT-E201",
                            span,
                            format!("json.decode는 {}로 읽을 수 없습니다", want.show()),
                        )
                        .hint("읽을 타입은 구체적인 데이터 타입(수·글·논리값·decimal·배열·Map·레코드·유니언)이어야 합니다. 타입 매개변수·함수·능력·정규식·테이블·class는 안 됩니다 (class 값은 new로 만듭니다).")
                        .fix("json.decode<{ title: string }>(text)"),
                    );
                }
            }
            "dec.lit" => {
                let ok = matches!(args.first().map(|a| &a.kind), Some(ExprKind::Str(s)) if is_decimal_text(s));
                if !ok {
                    self.err(
                        Diagnostic::new("MARMOT-E213", span, "dec.lit에는 소수 리터럴 문자열을 넣습니다")
                            .hint("실행 중에 받은 글은 dec.parse(s)로 바꿉니다 (Option<decimal>).")
                            .fix("dec.lit(\"0.10\")"),
                    );
                }
            }
            "table" => {
                if let Ty::Table(row) = t {
                    if contains_param(row) {
                        self.err(Diagnostic::new(
                            "MARMOT-E201",
                            span,
                            "table의 행 타입에 타입 매개변수(T)를 쓸 수 없습니다",
                        ));
                    }
                    let ok = matches!(self.expand(row), Ty::Record(ref fs) if fs.iter().any(|(n, ft)| n == "id" && *ft == Ty::Str));
                    if !ok {
                        self.err(
                            Diagnostic::new(
                                "MARMOT-E201",
                                span,
                                format!("Table의 행 타입에는 id: string 필드가 필요합니다 (지금 {})", row.show()),
                            )
                            .fix("type Note = { id: string; ... };  const notes: Table<Note> = table(\"notes\");"),
                        );
                    }
                }
                if !matches!(args.first().map(|a| &a.kind), Some(ExprKind::Str(_))) {
                    self.err(
                        Diagnostic::new("MARMOT-E213", span, "table 이름은 문자열 리터럴입니다")
                            .fix("table(\"notes\")"),
                    );
                }
            }
            "http.match" => {
                for a in args.iter().skip(1) {
                    if !matches!(a.kind, ExprKind::Str(_)) {
                        self.err(
                            Diagnostic::new("MARMOT-E213", a.span, "http.match의 메서드와 경로는 문자열 리터럴입니다")
                                .fix("http.match(req, \"GET\", \"/v1/notes/:id\")"),
                        );
                    }
                }
            }
            "equals" => {
                if let Some(a) = args.first() {
                    if matches!(self.resolve(&a.ty), Ty::Fn(..) | Ty::Regex | Ty::Table(_) | Ty::Worker(..)) {
                        self.err(Diagnostic::new("MARMOT-E201", span, "equals는 값(데이터)만 비교합니다"));
                    }
                }
            }
            _ => {}
        }
        for a in args {
            if a.ty == Ty::Regex && !(name == "split" || name == "test") {
                self.err(regex_pos(a.span));
            }
        }
    }
}

impl Default for Checker {
    fn default() -> Self {
        Self::new()
    }
}

fn is_decimal_text(s: &str) -> bool {
    let body = s.strip_prefix('-').unwrap_or(s);
    let mut parts = body.splitn(2, '.');
    let int = parts.next().unwrap_or("");
    let frac = parts.next();
    !int.is_empty()
        && int.bytes().all(|b| b.is_ascii_digit())
        && frac.is_none_or(|f| !f.is_empty() && f.bytes().all(|b| b.is_ascii_digit()))
}

trait CodeHint {
    fn code_hint(self, code: &'static str, hint: &str, fix: &str) -> Self;
}

impl CodeHint for Diagnostic {
    fn code_hint(mut self, code: &'static str, hint: &str, fix: &str) -> Self {
        self.code = code;
        self.hint(hint).fix(fix)
    }
}

fn kind_name(k: VarKind) -> &'static str {
    match k {
        VarKind::Const => "const",
        VarKind::Let => "let",
        VarKind::Param => "매개변수",
        VarKind::Loop => "반복 변수",
        VarKind::Global => "모듈 const",
    }
}

fn unknown_name(span: Span, name: &str) -> Diagnostic {
    let hint = match name {
        "Set" => "집합 대신 Map<string, boolean>이나 배열 includes를 씁니다.",
        "Exit" | "Cli" => "Exit·Cli는 타입입니다. 값은 레코드 리터럴로 만듭니다.",
        _ => "선언하지 않은 이름입니다. 표준 함수는 docs/marmot-rules.md 4절에 있습니다.",
    };
    Diagnostic::new("MARMOT-E200", span, format!("없는 이름: {name}")).hint(hint)
}

fn arity(span: Span, name: &str, want: usize, got: usize) -> Diagnostic {
    Diagnostic::new("MARMOT-E212", span, format!("{name}에는 인자가 {want}개 필요한데 {got}개입니다"))
}

fn cannot_infer(span: Span) -> Diagnostic {
    Diagnostic::new("MARMOT-E211", span, "타입을 알 수 없습니다")
        .ts("빈 배열·빈 Map·none()의 타입을 나중 사용에서 추론합니다.")
        .hint("변수에 타입을 적습니다.")
        .fix("const items: string[] = [];  const counts: Map<string, int> = map.empty();  const found: Option<Note> = none();")
}

fn dec_op(span: Span, op: &str) -> Diagnostic {
    let fix = match op {
        "+" => "dec.add(a, b)",
        "-" => "dec.sub(a, b)",
        "*" => "dec.mul(a, b)",
        "===" | "!==" => "dec.cmp(a, b) === 0",
        _ => "dec.cmp(a, b) < 0",
    };
    Diagnostic::new("MARMOT-E203", span, format!("decimal에는 {op}를 쓸 수 없습니다"))
        .ts("숫자 연산자를 그대로 씁니다 (돈 계산에서 0.1 + 0.2 오차).")
        .hint("decimal은 dec.add·dec.sub·dec.mul·dec.cmp로 계산합니다. 나눗셈은 없습니다.")
        .fix(fix)
}

fn str_index(span: Span) -> Diagnostic {
    Diagnostic::new("MARMOT-E107", span, "문자열 s[i]는 없습니다")
        .ts("s[i]는 UTF-16 단위 하나입니다.")
        .hint("TS와 같은 이름 s.at(i)(Option<string>)나 s.charAt(i)를 씁니다. 글자(코드 포인트) 목록은 str.chars(s)입니다.")
        .fix("s.at(0)")
}

fn regex_pos(span: Span) -> Diagnostic {
    Diagnostic::new("MARMOT-E115", span, "정규식은 re.test(s)나 s.split(re)에만 씁니다")
        .hint("정규식을 변수에 담거나 다른 함수에 넘기지 않습니다.")
        .fix("/^\\d+$/.test(text)")
}

/// Shortest call path from `from` to `to` (both included), in code-point order on ties.
fn shortest_path(graph: &BTreeMap<String, Vec<(String, Span)>>, from: &str, to: &str) -> Option<Vec<String>> {
    let mut prev: BTreeMap<&str, &str> = BTreeMap::new();
    let mut queue = std::collections::VecDeque::from([from]);
    let mut seen = BTreeSet::from([from]);
    while let Some(n) = queue.pop_front() {
        if n == to {
            let mut path = vec![to.to_string()];
            let mut cur = to;
            while let Some(p) = prev.get(cur) {
                path.push(p.to_string());
                cur = p;
            }
            path.reverse();
            return Some(path);
        }
        let mut next: Vec<&str> = graph.get(n).map(|v| v.iter().map(|(c, _)| c.as_str()).collect()).unwrap_or_default();
        next.sort_unstable();
        next.dedup();
        for c in next {
            if seen.insert(c) {
                prev.insert(c, n);
                queue.push_back(c);
            }
        }
    }
    None
}

pub fn cap_leak(span: Span, what: &str) -> Diagnostic {
    Diagnostic::new("MARMOT-E301", span, format!("능력 값을 {what} 수 없습니다"))
        .ts("의존성을 객체·전역에 담아 어디서나 씁니다.")
        .hint("능력은 매개변수로 받아 메서드를 부르거나 다른 함수의 능력 매개변수로 넘기기만 합니다. 그래야 시그니처에 부작용이 다 보입니다.")
        .fix("function save(db: Db, note: Note): Result<Note, DbError> { return db.insert(notes, note); }")
}

fn missing_return(span: Span, name: &str) -> Diagnostic {
    Diagnostic::new("MARMOT-E404", span, format!("{name}의 모든 경로가 return 하지 않습니다"))
        .ts("끝까지 가면 undefined를 돌려줍니다.")
        .hint("모든 경로에서 값을 돌려줍니다. switch는 갈래를 빠짐없이 처리하면 끝까지 가지 않습니다.")
        .fix("return ...;")
}

/// Names assigned anywhere inside a block (for loop-bound checks).
pub fn assigned_names(b: &Block) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    fn walk(b: &Block, out: &mut BTreeSet<String>) {
        for s in b {
            match &s.kind {
                StmtKind::Assign { name, .. } => {
                    out.insert(name.clone());
                }
                StmtKind::If { then, els, .. } => {
                    walk(then, out);
                    if let Some(e) = els {
                        walk(e, out);
                    }
                }
                StmtKind::Switch { cases, default, .. } => {
                    for c in cases {
                        walk(&c.body, out);
                    }
                    if let Some(d) = default {
                        walk(d, out);
                    }
                }
                StmtKind::ForOf { body, .. } | StmtKind::ForRange { body, .. } => walk(body, out),
                _ => {}
            }
        }
    }
    walk(b, &mut out);
    out
}

pub fn free_vars(e: &Expr, out: &mut BTreeSet<String>) {
    match &e.kind {
        ExprKind::Var(n) => {
            out.insert(n.clone());
        }
        ExprKind::Field(x, _) | ExprKind::Unary(_, x) => free_vars(x, out),
        ExprKind::Index(a, b) | ExprKind::Binary(_, a, b) => {
            free_vars(a, out);
            free_vars(b, out);
        }
        ExprKind::Cond(a, b, c) => {
            free_vars(a, out);
            free_vars(b, out);
            free_vars(c, out);
        }
        ExprKind::Call { args, .. } | ExprKind::StdCall { args, .. } => args.iter().for_each(|a| free_vars(a, out)),
        ExprKind::Method { recv, args, .. } => {
            free_vars(recv, out);
            args.iter().for_each(|a| free_vars(a, out));
        }
        ExprKind::Template { exprs, .. } => exprs.iter().for_each(|a| free_vars(a, out)),
        ExprKind::Record(fs) => fs.iter().for_each(|f| match f {
            RecField::Field(_, x) | RecField::Spread(x) => free_vars(x, out),
        }),
        ExprKind::Array(items) => items.iter().for_each(|i| match i {
            ArrElem::Item(x) | ArrElem::Spread(x) => free_vars(x, out),
        }),
        _ => {}
    }
}

/// `xs.forEach((x) => body);` → `for (const x of xs) body` (a Map's `(v, k)` → `[k, v]`). Only
/// when the meaning is the same: no `return` in the body (it would leave the function instead of
/// going to the next element) and no index parameter.
fn for_each_edit(recv_ty: &Ty, recv: Span, args: &[Expr], stmt: Span) -> Option<Edit> {
    let [arg] = args else { return None };
    let ExprKind::Lambda { params, body, .. } = &arg.kind else { return None };
    let names: Vec<&str> = params.iter().map(|p| p.name.as_str()).collect();
    let bind = match (recv_ty, names.as_slice()) {
        (Ty::Array(_), [x]) => x.to_string(),
        (Ty::Map(..), [v, k]) => format!("[{k}, {v}]"),
        _ => return None,
    };
    // what the loop resolves: the arrow function outside a std call (E113), an outer variable
    // changed in it (E210) and, for an expression body, an assignment as that expression (E114)
    let e = Edit::new(stmt).t(format!("for (const {bind} of ")).s(recv).t(") ");
    Some(match body {
        LambdaBody::Expr(x) => e.t("{ ").s(x.span).t("; }").resolving(&["MARMOT-E113", "MARMOT-E114", "MARMOT-E210"]),
        LambdaBody::Block(b) if !crate::mutation::has_return(b) => {
            e.after(arg.span, "=>").resolving(&["MARMOT-E113", "MARMOT-E210"])
        }
        LambdaBody::Block(_) => return None,
    })
}
