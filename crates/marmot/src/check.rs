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
    /// The `let`/`const` statement of a local declared without a type: an `int` in it may
    /// become a `number` (float) when a float is stored later (`let s = 0; s += 0.5;`).
    origin: Option<Span>,
    /// Paths below this name known not to be `null`/`undefined` (`[]` is the name itself):
    /// reading one reads the value inside (`if (x !== null) x.a`).
    some: Vec<Vec<String>>,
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
    /// (module index, loop span, note): why each `while`/`do…while` shown to end ends (for
    /// the language server's hover).
    pub loop_notes: Vec<(usize, Span, String)>,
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
    /// Members of each enum type (by qualified name).
    enums: HashMap<String, Vec<(String, Expr)>>,
    /// Substitution found by the last `apply_sig` (type arguments of that call).
    last_subst: Vec<Option<Ty>>,
    fns: HashMap<String, FnSig>,
    scopes: Vec<HashMap<String, VarInfo>>,
    /// Return type of the innermost function or lambda; `None` while inferring a lambda.
    ret_stack: Vec<Option<Ty>>,
    lambda_returns: Vec<Vec<Ty>>,
    /// Scope depth where each enclosing arrow function starts.
    lambda_floors: Vec<usize>,
    /// Whether each enclosing arrow function is a function value (a closure), not one a
    /// standard function runs in place.
    lambda_values: Vec<bool>,
    next_lambda_value: bool,
    /// Names of the current function that may be kept in a cell (`cells::shared_names`):
    /// never narrowed, since a closure may change them at any call.
    shared: std::collections::BTreeSet<String>,
    current_fn: String,
    allowed_cap: Option<Span>,
    in_const_init: bool,
    pub facts: Facts,
    /// `let`/`const` statements (by span) whose `int`s must become `number`s, found while
    /// checking a function (it is then checked again with those types written on them).
    widen_requests: Vec<(Span, Ty)>,
    /// Set by `unify` when an `int` type argument became `number` (float).
    widened: std::cell::Cell<bool>,
    /// Inside a call of a TS built-in method: a `number` passed for an integer position is
    /// converted as ECMAScript's ToIntegerOrInfinity does (`s.slice(1.7)` is `s.slice(1)`).
    to_integer: bool,
    /// The next `infer` reads a value that may be missing as it is (no `#nil.value`).
    raw: bool,
    /// Record literal fields `record_lit` filled with `undefined` (literal span, name, value):
    /// put into the literal by `infer`.
    filled: Vec<(Span, String, Expr)>,
}

/// What a trial check may change, to put it back (`Checker::snapshot`).
struct Snap {
    diags: usize,
    notes: usize,
    calls: BTreeMap<String, Vec<(String, Span)>>,
    switches: HashSet<Span>,
    starts: HashSet<Span>,
    widen: usize,
}

const MAX_DEPTH: u32 = 64;

/// Separates the root and the fields of a path known not to be null/undefined in `Narrows`.
const SOME_MARK: char = '\u{1}';

/// The `Narrows` entry saying `root.path…` is not null/undefined.
fn some_mark(root: &str, path: &[String]) -> String {
    let mut out = format!("{root}{SOME_MARK}");
    out.push_str(&path.join(&SOME_MARK.to_string()));
    out
}

/// `null` / `undefined` / `#nil.any` (the right side of `== null`).
fn nil_lit(e: &Expr) -> Option<&'static str> {
    match &e.kind {
        ExprKind::StdCall { name, args, .. } if args.is_empty() => match name.as_str() {
            "#nil.null" => Some("#nil.null"),
            "#nil.undefined" => Some("#nil.undefined"),
            "#nil.any" => Some("#nil.any"),
            _ => None,
        },
        _ => None,
    }
}

/// The value type of the `some` variant `{ kind: "some", value: T }`.
fn some_value(t: &Ty) -> Option<Ty> {
    match t {
        Ty::Record(fs) if fs.len() == 2 && fs[0].0 == "kind" && fs[0].1 == Ty::lit("some") && fs[1].0 == "value" => {
            Some(fs[1].1.clone())
        }
        _ => None,
    }
}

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
        Ty::Null(x) => Ty::Null(Box::new(subst_params(x, names, args))),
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
        ExprKind::StdCall { name, args, .. } if name == "#nil.value" && args.len() == 1 => {
            let (n, mut path) = ref_path(&args[0])?;
            path.push("value".into());
            Some((n, path))
        }
        _ => None,
    }
}

pub fn contains_param(t: &Ty) -> bool {
    match t {
        Ty::Param(_) => true,
        Ty::App(_, xs) | Ty::Union(xs) => xs.iter().any(contains_param),
        Ty::Array(x) | Ty::Option(x) | Ty::Null(x) | Ty::Table(x) => contains_param(x),
        Ty::Worker(a, b) => contains_param(a) || contains_param(b),
        Ty::Map(a, b) | Ty::Result(a, b) => contains_param(a) || contains_param(b),
        Ty::Record(fs) => fs.iter().any(|(_, t)| contains_param(t)),
        Ty::Fn(ps, r) => ps.iter().any(contains_param) || contains_param(r),
        _ => false,
    }
}

fn contains_int(t: &Ty) -> bool {
    match t {
        Ty::Int => true,
        Ty::Array(x) | Ty::Option(x) | Ty::Null(x) => contains_int(x),
        Ty::Map(_, v) => contains_int(v),
        Ty::Record(fs) => fs.iter().any(|(_, t)| contains_int(t)),
        Ty::Named(_) | Ty::App(..) => true,
        _ => false,
    }
}

fn contains_var(t: &Ty) -> bool {
    match t {
        Ty::Var(_) => true,
        Ty::App(_, xs) => xs.iter().any(contains_var),
        Ty::Array(x) | Ty::Option(x) | Ty::Null(x) | Ty::Table(x) => contains_var(x),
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
        Ty::Array(x) | Ty::Option(x) | Ty::Null(x) | Ty::Table(x) => contains_cap(x),
        Ty::Worker(a, b) => contains_cap(a) || contains_cap(b),
        Ty::Map(a, b) | Ty::Result(a, b) => contains_cap(a) || contains_cap(b),
        Ty::Record(fs) => fs.iter().any(|(_, t)| contains_cap(t)),
        Ty::Union(ts) => ts.iter().any(contains_cap),
        Ty::Fn(ps, r) => ps.iter().any(contains_cap) || contains_cap(r),
        _ => false,
    }
}

/// Replaces `e` by `f(e)` of type `ty` (same span).
fn wrap(e: &mut Expr, ty: Ty, f: impl FnOnce(Expr) -> ExprKind) {
    let span = e.span;
    let inner = std::mem::replace(e, Expr::new(ExprKind::Bool(false), span));
    *e = Expr { kind: f(inner), span, ty };
}

fn std_call(name: &str, args: Vec<Expr>) -> ExprKind {
    ExprKind::StdCall { name: name.into(), args, targs: Vec::new() }
}

fn subst(t: &Ty, s: &[Option<Ty>]) -> Ty {
    match t {
        Ty::Var(i) => s.get(*i as usize).cloned().flatten().unwrap_or(Ty::Var(*i)),
        Ty::App(n, xs) => Ty::App(n.clone(), xs.iter().map(|x| subst(x, s)).collect()),
        Ty::Array(x) => Ty::arr(subst(x, s)),
        Ty::Option(x) => Ty::opt(subst(x, s)),
        Ty::Null(x) => Ty::Null(Box::new(subst(x, s))),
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
            loop_notes: Vec::new(),
            cur: 0,
            local_fns: HashSet::new(),
            worker_starts: HashSet::new(),
            pending: Vec::new(),
            for_each_stmt: None,
            types: HashMap::new(),
            classes: HashSet::new(),
            type_params: HashMap::new(),
            last_subst: Vec::new(),
            enums: HashMap::new(),
            fns: HashMap::new(),
            scopes: Vec::new(),
            ret_stack: Vec::new(),
            lambda_returns: Vec::new(),
            lambda_floors: Vec::new(),
            lambda_values: Vec::new(),
            next_lambda_value: false,
            shared: Default::default(),
            current_fn: String::new(),
            allowed_cap: None,
            in_const_init: false,
            facts: Facts::default(),
            widen_requests: Vec::new(),
            widened: std::cell::Cell::new(false),
            to_integer: false,
            raw: false,
            filled: Vec::new(),
        }
    }

    fn snapshot(&self) -> Snap {
        Snap {
            diags: self.diags.len(),
            notes: self.loop_notes.len(),
            calls: self.facts.calls.clone(),
            switches: self.facts.complete_switches.clone(),
            starts: self.worker_starts.clone(),
            widen: self.widen_requests.len(),
        }
    }

    fn restore(&mut self, s: Snap) {
        self.diags.truncate(s.diags);
        self.loop_notes.truncate(s.notes);
        self.facts.calls = s.calls;
        self.facts.complete_switches = s.switches;
        self.worker_starts = s.starts;
        self.widen_requests.truncate(s.widen);
    }

    /// The type `e` would have, without keeping anything the check changed or reported.
    fn trial_type(&mut self, e: &Expr) -> Ty {
        let snap = self.snapshot();
        let mut copy = e.clone();
        let t = self.infer(&mut copy, None);
        self.restore(snap);
        t
    }

    /// `declared` with its `int`s that `got` has as `number`s made `number` (`None` when no
    /// `int` changes or the shapes differ otherwise).
    fn widen_num(&self, declared: &Ty, got: &Ty) -> Option<Ty> {
        fn go(c: &Checker, d: &Ty, g: &Ty, depth: u32) -> Option<(Ty, bool)> {
            if depth > MAX_DEPTH {
                return None;
            }
            let (rd, rg) = (c.resolve(d), c.resolve(g));
            match (&rd, &rg) {
                (Ty::Int, Ty::Float) => Some((Ty::Float, true)),
                (Ty::Array(a), Ty::Array(b)) => go(c, a, b, depth + 1).map(|(t, ch)| (Ty::arr(t), ch)),
                (Ty::Option(a), Ty::Option(b)) => go(c, a, b, depth + 1).map(|(t, ch)| (Ty::opt(t), ch)),
                (Ty::Map(k, a), Ty::Map(_, b)) => go(c, a, b, depth + 1).map(|(t, ch)| (Ty::map((**k).clone(), t), ch)),
                (Ty::Record(fd), Ty::Record(fg)) if fd.len() == fg.len() => {
                    let mut out = Vec::new();
                    let mut changed = false;
                    for ((n1, t1), (n2, t2)) in fd.iter().zip(fg.iter()) {
                        if n1 != n2 {
                            return None;
                        }
                        let (t, ch) = go(c, t1, t2, depth + 1)?;
                        changed |= ch;
                        out.push((n1.clone(), t));
                    }
                    Some((if changed { Ty::Record(out) } else { d.clone() }, changed))
                }
                _ if c.sub(g, d) => Some((d.clone(), false)),
                _ => None,
            }
        }
        match go(self, declared, got, 0) {
            Some((t, true)) => Some(t),
            _ => None,
        }
    }

    /// Rewrites `e` (of type `t`) into the same value of type `want` where TS sees one value:
    /// an `int` where a `number` is expected (every `int` is an exact double), an `int[]` where
    /// a `number[]` is. `false` when there is no such conversion.
    fn coerce(&mut self, e: &mut Expr, t: &Ty, want: &Ty) -> bool {
        let (rt, rw) = (self.resolve(t), self.resolve(want));
        match (&rt, &rw) {
            (Ty::Int, Ty::Float) if matches!(e.kind, ExprKind::Int(_)) => {
                e.ty = Ty::Float;
                true
            }
            (Ty::Int, Ty::Float) => {
                wrap(e, Ty::Float, |x| ExprKind::Call { name: "toFloat".into(), args: vec![x], targs: Vec::new() });
                true
            }
            (Ty::Array(a), Ty::Array(b)) if self.resolve(a) == Ty::Int && self.resolve(b) == Ty::Float => {
                wrap(e, Ty::arr(Ty::Float), |x| std_call("#num.toFloats", vec![x]));
                true
            }
            // a record with more fields where fewer are expected (TS's structural typing): a copy
            // with those fields (values are never shared, so a copy is the same value)
            (Ty::Record(src), Ty::Record(dst))
                if dst.len() < src.len()
                    && !matches!(want, Ty::Named(c) | Ty::App(c, _) if self.classes.contains(c))
                    && dst.iter().all(|(n, t)| src.iter().any(|(m, u)| m == n && self.sub(u, t) && self.sub(t, u))) =>
            {
                wrap(e, want.clone(), |x| std_call("#rec.project", vec![x]));
                true
            }
            // a present value where one may be missing (`const x: T | null = v`)
            (_, Ty::Null(x) | Ty::Option(x)) if !matches!(rt, Ty::Null(_) | Ty::Option(_) | Ty::Unknown) => {
                let x = (**x).clone();
                if !self.sub(&rt, &x) && !self.coerce(e, &rt, &x) {
                    return false;
                }
                wrap(e, want.clone(), |v| ExprKind::Call { name: "some".into(), args: vec![v], targs: Vec::new() });
                true
            }
            _ => false,
        }
    }

    /// Checks `e` where TS converts a number to an integer: an `int`, or a `number` turned
    /// into one by `conv` (`#num.toInteger`: ToIntegerOrInfinity; `#num.index`: an array
    /// index, -1 when not an integer; `#num.ceil`: the bound of `i < x`).
    fn expect_integer(&mut self, e: &mut Expr, conv: &str) -> Ty {
        let t = self.infer(e, Some(&Ty::Int));
        if self.resolve(&t) == Ty::Float {
            wrap(e, Ty::Int, |x| std_call(conv, vec![x]));
            return Ty::Int;
        }
        self.mismatch(e, &t, &Ty::Int);
        t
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
    /// The body of the named type `n` (user or standard).
    pub fn alias_body(&self, n: &str) -> Option<Ty> {
        self.types.get(n).cloned().or_else(|| stdlib::std_type(n))
    }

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
            Ty::Option(x) | Ty::Null(x) => Ty::Union(vec![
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
                // an error class: the record types of it and the classes below it
                if let Some(body @ (Ty::Union(_) | Ty::Named(_))) = self.types.get(c) {
                    return match body {
                        Ty::Union(items) => items.iter().flat_map(|i| self.variants_kept(i)).collect(),
                        other => self.variants_kept(other),
                    };
                }
                return vec![(t.clone(), self.resolve(t))];
            }
        }
        match self.resolve(t) {
            Ty::Union(items) => items.iter().flat_map(|i| self.variants_kept(i)).collect(),
            Ty::Option(_) | Ty::Null(_) | Ty::Result(..) => {
                self.variants(t).into_iter().map(|v| (v.clone(), v)).collect()
            }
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
                // an error class is the union of its own record type and those below it
                if let Some(body @ (Ty::Union(_) | Ty::Named(_))) = self.types.get(y) {
                    return self.sub_d(a, body, d);
                }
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
        if a_class && !matches!(b, Ty::Union(_) | Ty::Option(_) | Ty::Null(_) | Ty::Result(..)) {
            return self.sub_d(&self.resolve(a), b, d);
        }
        if let Ty::Union(items) = a {
            return items.iter().all(|i| self.sub_d(i, b, d));
        }
        match (a, b) {
            (Ty::Option(x), Ty::Option(y)) | (Ty::Null(x), Ty::Null(y)) => return self.sub_d(x, y, d),
            // `null` is not `undefined` (TS keeps them apart too)
            (Ty::Option(_), Ty::Null(_)) | (Ty::Null(_), Ty::Option(_)) => return false,
            (Ty::Result(x1, e1), Ty::Result(x2, e2)) => return self.sub_d(x1, x2, d) && self.sub_d(e1, e2, d),
            _ => {}
        }
        if matches!(b, Ty::Union(_) | Ty::Option(_) | Ty::Null(_) | Ty::Result(..)) {
            if matches!(a, Ty::Option(_) | Ty::Null(_) | Ty::Result(..)) {
                return self.sub_d(&self.expand(a), b, d);
            }
            let bv = match self.expand(b) {
                Ty::Union(items) => items,
                other => vec![other],
            };
            return bv.iter().any(|v| self.sub_d(a, v, d));
        }
        if matches!(a, Ty::Option(_) | Ty::Null(_) | Ty::Result(..)) {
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
            // the same number of parameters: a closure is called with exactly its own
            (Ty::Fn(p1, r1), Ty::Fn(p2, r2)) => {
                p1.len() == p2.len()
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
                            format!("`{}` needs {k} type arguments (got {})", local_name(n), args.len()),
                        )
                        .fix(format!("{}<...>", local_name(n))),
                    ),
                    None => self.err(
                        Diagnostic::new("MARMOT-E200", span, format!("unknown generic type: {}", local_name(n)))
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
                        format!("generic type `{}` needs {k} type arguments", local_name(n)),
                    )
                    .fix(format!("{}<int>", local_name(n))),
                );
            }
            Ty::Named(n) => {
                if !self.types.contains_key(n) && stdlib::std_type(n).is_none() {
                    self.err(
                        Diagnostic::new("MARMOT-E200", span, format!("unknown type: {n}"))
                            .hint("Declare types at module top level with type, or use a standard type (Json, Cli, Exit, HttpRequest ...).")
                            .fix(format!("type {n} = {{ ... }};")),
                    );
                }
            }
            Ty::Regex => self.err(regex_pos(span)),
            Ty::Cap(c) if !cap_ok => self.err(
                Diagnostic::new("MARMOT-E302", span, format!("the capability type {} may appear only as a function parameter type", c.name()))
                    .ts("Dependencies are packed into objects and passed around.")
                    .hint("Capabilities are received only as function parameters, so the signature alone shows the side effects.")
                    .fix(format!("function save({}: {}, ...): ...", c.name().to_lowercase(), c.name())),
            ),
            Ty::Option(x) if **x == Ty::Never => self.err(
                Diagnostic::new("MARMOT-E101", span, "`void` is only a return type")
                    .ts("void as a parameter or variable type holds only undefined.")
                    .hint("Use void only as the return type of a function or function type. Write `T | undefined` for a value that may be missing.")
                    .fix("string | undefined"),
            ),
            Ty::Array(x) | Ty::Option(x) | Ty::Null(x) | Ty::Table(x) => self.validate_ty(x, span, false),
            Ty::Worker(a, b) => {
                self.validate_ty(a, span, false);
                self.validate_ty(b, span, false);
            }
            Ty::Map(a, b) => {
                let ra = self.resolve(a);
                if !matches!(ra, Ty::Str | Ty::Int | Ty::Float | Ty::StrLit(_) | Ty::Unknown)
                    && !matches!(&ra, Ty::Union(items) if items.iter().all(|i| matches!(i, Ty::StrLit(_))))
                {
                    self.err(
                        Diagnostic::new(
                            "MARMOT-E201",
                            span,
                            format!("Map keys and Set values are strings or numbers (got {})", a.show()),
                        )
                        .ts("A Map or Set compares objects by identity.")
                        .hint("Use a string key made from the fields.")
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
                    if matches!(self.resolve(&t), Ty::Fn(..)) {
                        self.err(
                            Diagnostic::new("MARMOT-E113", span, "a union cannot hold a function type")
                                .ts("typeof x === \"function\" tells a function apart.")
                                .hint("Only `T | undefined` (an optional function) holds a function: wrap the other cases in records with a kind field.")
                                .fix("{ kind: \"fn\"; run: (x: int) => int } | { kind: \"value\"; value: int }"),
                        );
                    }
                    self.validate_ty(&t, span, false);
                }
            }
            // a function may take capabilities (its caller passes them, so they stay visible)
            Ty::Fn(ps, r) => {
                for p in ps.clone() {
                    self.validate_ty(&p, span, true);
                }
                self.validate_ret(&r.clone(), span);
            }
            _ => {}
        }
    }

    /// A return type: `void` is allowed here.
    fn validate_ret(&mut self, t: &Ty, span: Span) {
        if !t.is_void() {
            self.validate_ty(t, span, false);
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
                Diagnostic::new("MARMOT-E214", span, format!("`{name}` is already declared in this scope"))
                    .hint("To rebind it, declare it with let and write `name = value;`.")
                    .fix(format!("{name} = ...;")),
            );
            return;
        }
        if let Some(s) = self.scopes.last_mut() {
            s.insert(name.to_string(), VarInfo { ty, kind, origin: None, some: Vec::new() });
        }
    }
    /// Shadows `name` with a narrowed type in a new frame (caller pops). An entry
    /// `root\u{1}a\u{1}b` (`some_mark`) marks the path `root.a.b` as not null/undefined.
    fn narrow_frame(&mut self, narrows: &[(String, Ty)]) {
        self.push();
        let shared = |n: &str| self.shared.contains(n.split(SOME_MARK).next().unwrap_or(n));
        let narrows: Vec<(String, Ty)> = narrows.iter().filter(|(n, _)| !shared(n)).cloned().collect();
        let narrows = &narrows[..];
        for (n, t) in narrows {
            if n.contains(SOME_MARK) {
                continue;
            }
            let (kind, origin, some) = match self.lookup(n) {
                Some(v) => (v.kind, v.origin, v.some.clone()),
                None => (VarKind::Const, None, Vec::new()),
            };
            if let Some(s) = self.scopes.last_mut() {
                s.insert(n.clone(), VarInfo { ty: t.clone(), kind, origin, some });
            }
        }
        for (n, _) in narrows {
            let Some((root, path)) = n.split_once(SOME_MARK) else { continue };
            let path: Vec<String> =
                if path.is_empty() { Vec::new() } else { path.split(SOME_MARK).map(String::from).collect() };
            let info = self.scopes.last().and_then(|s| s.get(root)).cloned().or_else(|| self.lookup(root).cloned());
            let Some(mut info) = info else { continue };
            if !info.some.contains(&path) {
                info.some.push(path);
            }
            if let Some(s) = self.scopes.last_mut() {
                s.insert(root.to_string(), info);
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
                            Diagnostic::new("MARMOT-E214", t.span, format!("`{}` is a standard type name", t.name))
                                .fix("Choose another name."),
                        );
                        continue;
                    }
                    self.type_params.insert(q(m, &t.name), t.params.clone());
                    if !t.members.is_empty() {
                        self.enums.insert(q(m, &t.name), t.members.clone());
                    }
                    if t.class.is_some() {
                        self.classes.insert(q(m, &t.name));
                    }
                    if self.types.insert(q(m, &t.name), t.ty.clone()).is_some() {
                        self.err(Diagnostic::new(
                            "MARMOT-E214",
                            t.span,
                            format!("type `{}` is declared twice", t.name),
                        ));
                    }
                }
            }
        }
        // `interface A extends B`: A's own fields plus B's (repeated, so bases that extend
        // are merged first)
        type Ext = (String, usize, Ty, Vec<(Ty, Span)>);
        let ext: Vec<Ext> = p
            .modules
            .iter()
            .enumerate()
            .flat_map(|(m, module)| module.items.iter().map(move |it| (m, it)))
            .filter_map(|(m, it)| match it {
                Item::Type(t) if !t.extends.is_empty() => Some((q(m, &t.name), m, t.ty.clone(), t.extends.clone())),
                _ => None,
            })
            .collect();
        for round in 0..=ext.len() {
            for (name, m, own, bases) in &ext {
                let mut fields: Vec<(String, Ty)> = Vec::new();
                for (b, span) in bases {
                    match self.resolve(b) {
                        Ty::Record(fs) => {
                            for (n, t) in fs {
                                fields.retain(|(o, _)| *o != n);
                                fields.push((n, t));
                            }
                        }
                        other if round == ext.len() => {
                            self.cur = *m;
                            self.err(
                                Diagnostic::new(
                                    "MARMOT-E201",
                                    *span,
                                    format!("an interface extends only record types (got {})", other.show()),
                                )
                                .fix("interface B { ... }  interface A extends B { ... }"),
                            );
                        }
                        _ => {}
                    }
                }
                if let Ty::Record(fs) = own {
                    for (n, t) in fs {
                        fields.retain(|(o, _)| o != n);
                        fields.push((n.clone(), t.clone()));
                    }
                }
                self.types.insert(name.clone(), Ty::record(fields));
            }
        }
        // the merged record is the type (code generation reads it from the declaration)
        for (m, module) in p.modules.iter_mut().enumerate() {
            for it in module.items.iter_mut() {
                if let Item::Type(t) = it {
                    if !t.extends.is_empty() {
                        if let Some(merged) = self.types.get(&q(m, &t.name)) {
                            t.ty = merged.clone();
                        }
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
                    let me = q(m, &t.name);
                    if self.fn_reaches(&ty, &me, &mut BTreeSet::new(), false) {
                        self.err(
                            Diagnostic::new("MARMOT-E406", t.span, format!("the recursive type `{}` holds a function that takes or returns it", t.name))
                                .ts("A function may receive the value that holds it.")
                                .hint("A function value applied to itself could run forever, unseen by the termination checks. Keep functions out of recursive types; pass them as separate parameters.")
                                .fix(format!("type {} = {{ ... }}  without the function field, and a parameter f: (x: {}) => R", t.name, t.name)),
                        );
                    }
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
                                    format!("the fields of class {} ({}) do not match {}", t.name, ty.show(), i.show()),
                                )
                                .ts("implements checks that the class has that shape.")
                                .hint("A record type needs exactly the same fields. Methods are not fields, so implements cannot require them.")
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
                                format!("function name `{}` is already taken (standard functions included)", f.name),
                            )
                            .fix("Choose another name."),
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
                            format!("`{}` clashes with a function name", c.name),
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
                    globals[m]
                        .insert(c.name.clone(), VarInfo { ty, kind: VarKind::Global, origin: None, some: Vec::new() });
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
        // 6. functions calling each other must end (a worker started in a cycle is E401)
        self.check_recursion(&quals);
        self.check_groups(p, &quals);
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
            let has_fn = |t: &Ty| crate::cells::has_fn(t, &|n| self.alias_body(n));
            for d in crate::closures::capture_changes(f, &has_fn) {
                found.push((*m, d));
            }
        }
        let throws = crate::errors::analyze(p);
        found.extend(crate::errors::inline_throws(p, &throws));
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
                    format!("test function `{}` must take no parameters or a single `db: Db`, and return Check[]", f.name),
                )
                .ts("Test functions throw through expect(...).")
                .hint("Collect the Check values returned by assertEqual(actual, expected) and assertTrue(condition) into an array and return it. Take `db: Db` if you need a database (a fresh in-memory database for each test). Functions whose names do not start with test are helpers.")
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
                        "entry function `{}` must take `{first}` first, then only capabilities, and return `{ret}`",
                        f.name
                    ),
                )
                .hint("Capability parameters (Fs, Db, Net, Rand, Clock, Log): only the ones you need, in any order. A program that only computes a value may also be `export function main(): int` (or boolean).")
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
            // (functions calling each other are allowed: `decreases::check_group` looks at their
            // termination; only a worker started in a cycle stays an error)
            for (callee, span) in edges.iter().filter(|(_, s)| self.worker_starts.contains(s)) {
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
                Diagnostic::new("MARMOT-E401", span, format!("functions call each other recursively: {shown}"))
                    .ts("Functions may call each other in a cycle.")
                    .hint("Mutual recursion does not exist, so that every function can be shown to end. Merge into one function that calls itself (with a decreasing argument) or use a bounded for loop.")
                    .fix("function walk(t: Tree): int { … walk(t.left) … }  or  for (const x of items) { ... }"),
            );
        }
    }

    /// E405 for functions that call each other: each cycle of the call graph (a strongly
    /// connected group of two or more functions) needs one parameter position that gets smaller
    /// at every call between its members (a warning; an error when no path can return).
    fn check_groups(&mut self, p: &Program, modules: &[String]) {
        let graph: BTreeMap<String, Vec<(String, Span)>> = self
            .facts
            .calls
            .iter()
            .map(|(k, v)| (k.clone(), v.iter().filter(|(c, _)| self.fns.contains_key(c)).cloned().collect()))
            .collect();
        let defs: BTreeMap<String, (usize, &FnDef)> = p
            .modules
            .iter()
            .enumerate()
            .flat_map(|(m, module)| {
                module.items.iter().filter_map(move |it| match it {
                    Item::Fn(f) if !f.external => Some((format!("{}{QUAL}{}", modules[m], f.name), (m, f))),
                    _ => None,
                })
            })
            .collect();
        let mut done: BTreeSet<String> = BTreeSet::new();
        for name in graph.keys() {
            if done.contains(name) || !defs.contains_key(name) {
                continue;
            }
            // the functions on a cycle through `name`
            let group: Vec<String> = graph
                .keys()
                .filter(|g| {
                    defs.contains_key(*g)
                        && (g.as_str() == name
                            || (shortest_path(&graph, name, g).is_some() && shortest_path(&graph, g, name).is_some()))
                })
                .cloned()
                .collect();
            done.extend(group.iter().cloned());
            if group.len() < 2 {
                continue;
            }
            let members: Vec<(String, &FnDef)> = group.iter().map(|g| (g.clone(), defs[g].1)).collect();
            for (k, d) in crate::decreases::check_group(&members) {
                self.cur = defs[&group[k]].0;
                self.err(d);
            }
        }
    }

    fn check_fn(&mut self, f: &mut FnDef) {
        self.facts.calls.entry(f.name.clone()).or_default();
        if f.external {
            self.check_external(f);
            return;
        }
        self.push();
        self.shared = crate::cells::shared_names(&f.body);
        for p in &f.params {
            self.validate_ty(&p.ty, p.span, true);
            self.declare(&p.name, p.ty.clone(), VarKind::Param, p.span);
        }
        let ret = f.ret.clone();
        self.validate_ret(&ret, f.span);
        if contains_cap(&ret) {
            self.err(cap_leak(f.span, "returned"));
        }
        // a class constructor builds the record of its fields
        let is_ctor = self.current_fn.strip_suffix(".new").is_some_and(|c| self.classes.contains(c));
        let ret = if is_ctor { self.resolve(&ret) } else { ret };
        // checked again while a local declared as an `int` turns out to be a `number`
        let original = f.body.clone();
        let mut widened: Vec<(Span, Ty)> = Vec::new();
        let mut exits;
        let mut round = 0;
        loop {
            let snap = self.snapshot();
            let before = self.widen_requests.len();
            self.ret_stack.push(Some(ret.clone()));
            exits = self.check_block(&mut f.body);
            self.ret_stack.pop();
            let new: Vec<(Span, Ty)> = self.widen_requests.drain(before..).collect();
            round += 1;
            if new.is_empty() || round > 8 {
                break;
            }
            for (at, t) in new {
                widened.retain(|(s, _)| *s != at);
                widened.push((at, t));
            }
            self.restore(snap);
            f.body = original.clone();
            annotate_lets(&mut f.body, &widened);
        }
        self.pop();
        if !exits && f.ret.is_void() {
            // running off the end of a `void` function returns undefined
            let end = Span::new(f.span.end.saturating_sub(1), f.span.end);
            f.body.push(void_return(end));
        } else if !exits && f.ret != Ty::Unknown {
            let end = Span::new(f.span.end.saturating_sub(1), f.span.end);
            self.err(missing_return(end, &format!("`{}`", f.name)));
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
                    format!("the C function declaration `{}` has the wrong shape", f.name),
                )
                .ts("declare function only states the type of a function defined elsewhere.")
                .hint("The first parameter is the capability `ffi: Ffi` (calling C is a side effect); the other parameters and the result are int (int64_t), float (double), boolean (bool) or string (const char*). No generics.")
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
            if let Some(stmts) = self.lower_for_each(&b[i]) {
                b.splice(i..=i, stmts);
            }
            if let Some(stmts) = self.lower_num_switch(&b[i]) {
                b.splice(i..=i, stmts);
            }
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
            let after = self.unassigned(after, &b[i..]);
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

    /// `switch` on a number (`case 1:`, `case -2:`, `case Level.High:` of a numeric enum) as TS
    /// runs it: `const #sw = on; if (#sw === 1 || …) { … } else if … else { default }` (cases
    /// never fall through, so the order of the tests is TS's). A `break` that is not the end of
    /// its case is refused (it would mean the loop around).
    fn lower_num_switch(&mut self, s: &Stmt) -> Option<Vec<Stmt>> {
        let span = s.span;
        let StmtKind::Switch { on, cases, default } = &s.kind else { return None };
        let numeric = |l: &str| l.starts_with(crate::syntax::NUM_LABEL);
        let any_num = cases.iter().any(|c| c.labels.iter().any(|(l, _)| numeric(l)));
        let on_t = self.trial_type(on);
        let on_num = matches!(self.resolve(&on_t), Ty::Int | Ty::Float);
        if !any_num && !on_num {
            return None;
        }
        let tmp = format!("#sw{}", span.start);
        let var = |at: Span| Expr::new(ExprKind::Var(tmp.clone()), at);
        let mut out = vec![Stmt {
            kind: StmtKind::Let { name: tmp.clone(), rebindable: false, ty: None, value: on.clone() },
            span,
        }];
        let mut chain: Option<Block> = default.clone();
        if let Some(d) = &chain {
            if inner_break(d) {
                self.err(mid_break(span));
            }
        }
        for c in cases.iter().rev() {
            let mut cond: Option<Expr> = None;
            for (l, lspan) in &c.labels {
                let value = if let Some(x) = l.strip_prefix(crate::syntax::NUM_LABEL) {
                    let v: f64 = x.parse().unwrap_or(f64::NAN);
                    if v.fract() == 0.0 && v.abs() < 9007199254740992.0 {
                        ExprKind::Int(v as i64)
                    } else {
                        ExprKind::Float(v)
                    }
                } else if let Some((ty, m)) = l.strip_prefix(crate::syntax::ENUM_LABEL).and_then(|x| x.rsplit_once('.'))
                {
                    let found =
                        self.enums.get(ty).and_then(|ms| ms.iter().find(|(n, _)| n == m)).map(|(_, v)| v.kind.clone());
                    match found {
                        Some(k @ (ExprKind::Int(_) | ExprKind::Float(_))) => k,
                        _ => {
                            self.err(Diagnostic::new(
                                "MARMOT-E208",
                                *lspan,
                                "a case of a switch on a number takes a number or a member of a numeric enum",
                            ));
                            continue;
                        }
                    }
                } else {
                    self.err(
                        Diagnostic::new("MARMOT-E208", *lspan, "a switch on a number takes number cases")
                            .fix("case 1:"),
                    );
                    continue;
                };
                let test = Expr::new(
                    ExprKind::Binary(BinOp::Eq, Box::new(var(*lspan)), Box::new(Expr::new(value, *lspan))),
                    *lspan,
                );
                cond = Some(match cond {
                    None => test,
                    Some(c) => Expr::new(ExprKind::Binary(BinOp::Or, Box::new(c), Box::new(test)), *lspan),
                });
            }
            if inner_break(&c.body) {
                self.err(mid_break(c.span));
            }
            let Some(cond) = cond else { continue };
            chain =
                Some(vec![Stmt { kind: StmtKind::If { cond, then: c.body.clone(), els: chain.take() }, span: c.span }]);
        }
        if let Some(c) = chain {
            out.extend(c);
        }
        if !on_num {
            let t = on_t.show();
            self.err(
                Diagnostic::new("MARMOT-E208", on.span, format!("number cases on a switch over {t}"))
                    .fix("switch (n) { case 1: … }  with n: number"),
            );
        }
        Some(out)
    }

    /// `xs.forEach((x, i) => { … })` and `m.forEach((v, k) => { … })` as a statement, with an
    /// arrow function written in place, run as the loop TS runs: `for (const x of xs) { … }`
    /// with `return` as `continue` (an index counts up from 0). Changing `xs` in the body is
    /// refused as for any `for…of` (E403), so the values the body sees are the ones TS sees.
    fn lower_for_each(&mut self, s: &Stmt) -> Option<Vec<Stmt>> {
        let span = s.span;
        let StmtKind::Expr(e) = &s.kind else { return None };
        let ExprKind::Method { recv, name, args, .. } = &e.kind else { return None };
        let [f] = &args[..] else { return None };
        let ExprKind::Lambda { params, body, .. } = &f.kind else { return None };
        if name != "forEach" || params.len() > 2 {
            return None;
        }
        let rt = self.trial_type(recv);
        let (is_map, is_set) = match self.resolve(&rt) {
            Ty::Array(_) => (false, false),
            Ty::Map(_, v) => (true, *v == Ty::Never),
            _ => return None,
        };
        let mut body = match body {
            LambdaBody::Expr(x) => vec![Stmt { kind: StmtKind::Expr((**x).clone()), span: x.span }],
            LambdaBody::Block(b) => b.clone(),
        };
        if !returns_to_continue(&mut body, false) {
            return None;
        }
        let n = span.start;
        let var = |v: &str| Expr::new(ExprKind::Var(v.to_string()), span);
        let bind = |p: &LambdaParam, from: &str| Stmt {
            kind: StmtKind::Let { name: p.name.clone(), rebindable: false, ty: p.ty.clone(), value: var(from) },
            span: p.span,
        };
        let mut out = Vec::new();
        let mut head = Vec::new();
        let (el, idx) = (format!("#fe{n}"), format!("#fi{n}"));
        let pat = if is_map {
            let key = format!("#fk{n}");
            // a Set gives the value twice, as TS does
            if let Some(p) = params.first() {
                head.push(bind(p, if is_set { &key } else { &el }));
            }
            if let Some(p) = params.get(1) {
                head.push(bind(p, &key));
            }
            ForPat::Pair(key, el)
        } else {
            if let Some(p) = params.first() {
                head.push(bind(p, &el));
            }
            if let Some(p) = params.get(1) {
                out.push(Stmt {
                    kind: StmtKind::Let {
                        name: idx.clone(),
                        rebindable: true,
                        ty: None,
                        value: Expr::new(ExprKind::Int(0), span),
                    },
                    span,
                });
                head.push(bind(p, &idx));
                let next = Expr::new(
                    ExprKind::Binary(BinOp::Add, Box::new(var(&idx)), Box::new(Expr::new(ExprKind::Int(1), span))),
                    span,
                );
                head.push(Stmt { kind: StmtKind::Assign { name: idx.clone(), value: next, mutation: false }, span });
            }
            ForPat::One(el)
        };
        head.extend(body);
        out.push(Stmt { kind: StmtKind::ForOf { pat, iter: (**recv).clone(), body: head }, span });
        Some(out)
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
                    (Ty::Map(_, vt), "set") if **vt != Ty::Never => {
                        std("map.set", [var(&v, at)].into_iter().chain(args).collect())
                    }
                    (Ty::Map(_, vt), "add") if **vt == Ty::Never && args.len() == 1 => {
                        std("#set.add", [var(&v, at)].into_iter().chain(args).collect())
                    }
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
                // `const f = (n: int): int => … f(n - 1) …`: f is known inside (fully typed)
                let self_ty = match (&value.kind, &ty, *rebindable) {
                    (_, Some(t @ Ty::Fn(..)), false) => Some(t.clone()),
                    (ExprKind::Lambda { params, ret: Some(r), .. }, None, false)
                        if params.iter().all(|p| p.ty.is_some()) =>
                    {
                        Some(Ty::fun(params.iter().filter_map(|p| p.ty.clone()).collect(), r.clone()))
                    }
                    _ => None,
                };
                if let Some(t) = &self_ty {
                    self.declare(&name, t.clone(), VarKind::Const, span);
                }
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
                    self.err(cap_leak(span, "stored in a variable"));
                }
                if final_ty == Ty::Regex {
                    self.err(regex_pos(value.span));
                }
                let written = ty.is_some();
                *ty = Some(final_ty.clone());
                if self_ty.is_some() {
                    self.self_closure(&name, value);
                }
                let kind = if *rebindable { VarKind::Let } else { VarKind::Const };
                if self_ty.is_some() {
                    if let Some(sc) = self.scopes.last_mut() {
                        sc.remove(&name);
                    }
                }
                self.declare(&name, final_ty, kind, span);
                if !written {
                    if let Some(v) = self.scopes.last_mut().and_then(|sc| sc.get_mut(&name)) {
                        v.origin = Some(span);
                    }
                }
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
                        Diagnostic::new("MARMOT-E210", span, format!("cannot change the outer variable `{name}` in place inside an arrow function"))
                            .ts("A callback changes an outer array or Map in place.")
                            .hint("Another name may hold the same array in TS. Rebind the outer `let` to a new value (a function value may do that), use forEach or for...of, or build the result with map and filter.")
                            .fix(format!("{name} = [...{name}, x];  (with `let {name}`)")),
                    ),
                    VarKind::Const | VarKind::Let if is_class => self.err(
                        Diagnostic::new("MARMOT-E106", span, format!("the fields of the class value `{name}` cannot be changed"))
                            .ts("Changes a field of the instance in place.")
                            .hint("Class fields are read-only. Make the changed value as a new instance with new.")
                            .fix(format!("{name} = new …({name}.a, newValue);")),
                    ),
                    VarKind::Const | VarKind::Let => {}
                    VarKind::Param => self.err(
                        Diagnostic::new("MARMOT-E106", span, format!("the parameter `{name}` cannot be changed"))
                            .ts("Changing it inside the function also changes the caller's value (same object).")
                            .hint("Leave the caller's value alone and change a local copy (value semantics: copying happens only on change). Return the changed value if the caller needs it.")
                            .fix(copy),
                    ),
                    VarKind::Loop => self.err(
                        Diagnostic::new("MARMOT-E106", span, format!("the loop variable `{name}` cannot be changed"))
                            .ts("A for...of variable is the element itself, so changing it changes the array.")
                            .hint("Change a local copy, or build a new array of changed elements (map).")
                            .fix(copy),
                    ),
                    VarKind::Global => self.err(
                        Diagnostic::new("MARMOT-E106", span, format!("the module-level value `{name}` cannot be changed"))
                            .ts("Changing a module-level object changes it for everyone.")
                            .hint("Module-level values never change. Copy the value inside a function and change the copy.")
                            .fix(copy),
                    ),
                }
                self.note_widening(&v, &declared, value);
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
                        // a function value may rebind a `let` around it (kept in a cell, as
                        // TS shares the variable); one a standard function runs in place may
                        // not (a sort comparison runs as often as the engine decides)
                        let crossed = self.lambda_floors.iter().zip(&self.lambda_values).filter(|(f, _)| depth < **f);
                        let in_values = crossed.clone().all(|(_, value)| *value);
                        let declared = self.declared_ty(&name).unwrap_or(v.ty.clone());
                        let holds_fn = crate::cells::has_fn(&declared, &|n| self.alias_body(n));
                        match v.kind {
                            VarKind::Let if outer && in_values && holds_fn => self.err(
                                Diagnostic::new(
                                    "MARMOT-E218",
                                    span,
                                    format!("a function value cannot rebind `{name}`, which holds a function value"),
                                )
                                .ts("A closure may rebind any variable around it.")
                                .hint("A variable shared with a closure cannot hold a function (the two would keep each other alive). Return the new function instead.")
                                .fix(format!("const {name}2 = ...;")),
                            ),
                            VarKind::Let if outer && in_values => {}
                            VarKind::Let if outer => self.err(
                                Diagnostic::new(
                                    "MARMOT-E210",
                                    span,
                                    format!("cannot rebind the outer variable `{name}` inside an arrow function"),
                                )
                                .ts("A callback updates an outer variable to count or sum.")
                                .hint("Arrow functions only return values (how often and in what order they run, as in toSorted comparisons, may differ from JS). Collect with reduce or for...of.")
                                .fix(format!("const {name}2 = xs.reduce((acc, x) => acc + x, {name});")),
                            ),
                            VarKind::Let => {}
                            VarKind::Loop => self.err(
                                Diagnostic::new(
                                    "MARMOT-E403",
                                    span,
                                    format!("the loop variable `{name}` cannot be changed in the loop body"),
                                )
                                .ts("Changing i inside a for loop skips iterations.")
                                .hint("The number of iterations is fixed when the loop starts. Skip with continue.")
                                .fix("if (skip) { continue; }"),
                            ),
                            k => self.err(
                                Diagnostic::new(
                                    "MARMOT-E210",
                                    span,
                                    format!("`{name}` cannot be rebound ({})", kind_name(k)),
                                )
                                .ts("Any variable that is not const can be reassigned.")
                                .hint("Declare a local variable you rebind with let. Parameters and const never change.")
                                .fix(format!("let {name} = ...;")),
                            ),
                        }
                        let declared = self.declared_ty(&name).unwrap_or(v.ty.clone());
                        self.note_widening(&v, &declared, value);
                        self.expect(value, &declared);
                        // `x = v` with v present: x is present until it is assigned again (TS)
                        if v.kind == VarKind::Let {
                            return (false, self.assigned_present(&name, &declared, value));
                        }
                    }
                }
                (false, vec![])
            }
            StmtKind::If { cond, then, els } => {
                self.expect_cond(cond);
                let (t_n, e_n) = self.cond_narrow(cond);
                let t_in = self.unassigned(t_n.clone(), then);
                self.narrow_frame(&t_in);
                let then_exits = self.check_block(then);
                self.pop();
                let else_exits = match els {
                    Some(e) => {
                        let e_in = self.unassigned(e_n.clone(), e);
                        self.narrow_frame(&e_in);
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
                    // a Set: its values, in insertion order
                    (ForPat::One(n), Ty::Map(kt, vt)) if *vt == Ty::Never => {
                        self.declare(&n, *kt, VarKind::Loop, span);
                        let rest = format!("#sv{}", span.start);
                        self.declare(&rest, Ty::Never, VarKind::Loop, span);
                        *pat = ForPat::Pair(n, rest);
                    }
                    (ForPat::One(n), Ty::Map(..)) => {
                        self.err(
                            Diagnostic::new("MARMOT-E201", iter.span, "a Map is iterated as [key, value]")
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
                            "Iterate over the characters of a string with str.chars(s)."
                        } else {
                            "for...of iterates only over arrays, Maps and range(a, b)."
                        };
                        self.err(
                            Diagnostic::new(
                                "MARMOT-E402",
                                iter.span,
                                format!("cannot iterate over {} with for...of", other.show()),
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
                // `i < x` with a number x: the integers below ceil(x)
                self.expect_integer(end, "#num.ceil");
                let assigned = assigned_names(body);
                let mut used = BTreeSet::new();
                free_vars(end, &mut used);
                for n in used.intersection(&assigned) {
                    self.err(
                        Diagnostic::new(
                            "MARMOT-E403",
                            end.span,
                            format!("the loop range depends on `{n}`, which changes in the body"),
                        )
                        .ts("The n in i < n is evaluated again on every iteration.")
                        .hint("The range must be fixed before the loop starts (so the loop ends).")
                        .fix(format!("const end = {n}; for (let i = 0; i < end; i++) {{ ... }}")),
                    );
                }
                self.push();
                self.declare(&var.clone(), Ty::Int, VarKind::Loop, span);
                self.check_block(body);
                self.pop();
                (false, vec![])
            }
            StmtKind::While { cond, body, do_while } => {
                let do_while = *do_while;
                if do_while {
                    // the body runs first; the condition sees only names from before the loop (TS too)
                    self.check_block(body);
                    self.expect_cond(cond);
                } else {
                    self.expect_cond(cond);
                    let (t_n, _) = self.cond_narrow(cond);
                    let t_n = self.unassigned(t_n, body);
                    self.narrow_frame(&t_n);
                    self.check_block(body);
                    self.pop();
                }
                match crate::loops::check(cond, body, do_while, span) {
                    crate::loops::Verdict::Ends(note) => self.loop_notes.push((self.cur, span, note)),
                    crate::loops::Verdict::NotShown(d) => self.err(d),
                }
                // `while (true)` without a `break` of its own never runs on to what follows
                let endless = matches!(cond.kind, ExprKind::Bool(true)) && !crate::flow::has_top_break(body);
                (endless, vec![])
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
                    self.err(cap_leak(span, "returned"));
                }
                if e.ty == Ty::Regex {
                    self.err(regex_pos(e.span));
                }
                (true, vec![])
            }
            StmtKind::Break | StmtKind::Continue => (true, vec![]),
            StmtKind::Throw(e) => {
                let t = self.infer(e, None);
                let err = crate::errors::error_ty();
                if t != Ty::Unknown && (!self.sub(&t, &err)) {
                    let mut d = Diagnostic::new(
                        "MARMOT-E201",
                        e.span,
                        format!("only errors can be thrown (got {})", t.show()),
                    )
                    .ts("Any value can be thrown.")
                    .hint("Throw an Error or an instance of a class that extends Error, so catch always gets an Error.")
                    .fix("throw new Error(\"message\");");
                    // a text (or a number, or a boolean) becomes the message of an Error
                    let why = "catch gets an Error whose message is the text, not the value itself";
                    match self.resolve(&t) {
                        Ty::Str | Ty::StrLit(_) => {
                            d = d.edit(Edit::new(e.span).t("new Error(").s(e.span).t(")").changing_ts(why));
                        }
                        Ty::Int | Ty::Float | Ty::Bool => {
                            d = d.edit(Edit::new(e.span).t("new Error(String(").s(e.span).t("))").changing_ts(why));
                        }
                        _ => {}
                    }
                    self.err(d);
                }
                (true, vec![])
            }
            StmtKind::Try { body, catch, finally } => {
                self.push();
                let body_exits = self.check_block(body);
                self.pop();
                let catch_exits = match catch {
                    Some(c) => {
                        self.push();
                        self.declare(&c.name.clone(), crate::errors::error_ty(), VarKind::Const, c.span);
                        let x = self.check_block(&mut c.body);
                        self.pop();
                        x
                    }
                    None => true,
                };
                let fin_exits = match finally {
                    Some(f) => {
                        self.push();
                        let x = self.check_block(f);
                        self.pop();
                        x
                    }
                    None => false,
                };
                ((body_exits && catch_exits) || fin_exits, vec![])
            }
            StmtKind::Expr(e) => {
                let t = self.infer(e, None);
                if !matches!(
                    e.kind,
                    ExprKind::Call { .. } | ExprKind::Method { .. } | ExprKind::StdCall { .. } | ExprKind::Apply { .. }
                ) {
                    self.err(
                        Diagnostic::new("MARMOT-E114", span, "expression value is unused")
                            .hint("Statements are declarations, assignments, calls and control flow.")
                            .fix("const x = ...;"),
                    );
                } else if matches!(self.resolve(&t), Ty::Result(..)) {
                    self.err(
                        Diagnostic::new("MARMOT-E207", span, "Result is discarded (the failure is not checked)")
                            .ts("Failures throw, so return values are ignored.")
                            .hint("Store the Result of the call and check its kind.")
                            .fix("const r = ...;  if (r.kind === \"err\") { return r; }"),
                    );
                }
                (false, vec![])
            }
        }
    }

    /// A local declared without a type whose `int`s receive `number`s (`let s = 0; s += 0.5;`):
    /// in TS it was a number all along, so the function is checked again with `number` there.
    fn note_widening(&mut self, v: &VarInfo, declared: &Ty, value: &Expr) {
        let Some(origin) = v.origin else { return };
        if !contains_int(&self.expand(declared)) && !contains_int(declared) {
            return;
        }
        let got = self.trial_type(value);
        if let Some(w) = self.widen_num(declared, &got) {
            self.widen_requests.push((origin, w));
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
        // `case Dir.Up:` is the member's string
        for c in cases.iter_mut() {
            for (l, lspan) in c.labels.iter_mut() {
                let Some((ty, m)) = l.strip_prefix(crate::syntax::ENUM_LABEL).and_then(|x| x.rsplit_once('.')) else {
                    continue;
                };
                let found =
                    self.enums.get(ty).and_then(|ms| ms.iter().find(|(n, _)| n == m)).map(|(_, v)| v.kind.clone());
                match found {
                    Some(ExprKind::Str(v)) => *l = v,
                    _ => {
                        self.err(
                            Diagnostic::new(
                                "MARMOT-E208",
                                *lspan,
                                "a case takes a string literal or a member of a string enum",
                            )
                            .hint("switch splits strings; for numbers write if / else if.")
                            .fix("if (n === Level.High) { ... }"),
                        );
                        *l = String::new();
                    }
                }
            }
        }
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
                    self.err(Diagnostic::new("MARMOT-E208", *lspan, format!("case \"{l}\" appears twice")));
                }
                seen.push(l.clone());
                if let Some(ls) = &lits {
                    if !ls.contains(l) {
                        self.err(
                            Diagnostic::new("MARMOT-E208", *lspan, format!("\"{l}\" is not a case of {}", t.show()))
                                .fix(format!("possible cases: {}", ls.join(", "))),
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
                        Diagnostic::new("MARMOT-E208", span, "a switch over a closed union must not have default")
                            .ts("default catches all remaining cases.")
                            .hint("List every case. When a new case is added, the checker shows where it is missing.")
                            .fix(format!(
                                "case {}:",
                                ls.iter().map(|l| format!("\"{l}\"")).collect::<Vec<_>>().join(": case ")
                            )),
                    );
                } else if !missing.is_empty() {
                    let m: Vec<String> = missing.iter().map(|l| format!("\"{l}\"")).collect();
                    self.err(
                        Diagnostic::new("MARMOT-E208", span, format!("switch does not handle {}", m.join(", ")))
                            .ts("Missing cases pass silently.")
                            .hint("Handle every case of a closed union.")
                            .fix(format!("case {}: ...", m.join(": case "))),
                    );
                } else {
                    complete = true;
                }
            }
            None => {
                if !matches!(rt, Ty::Str | Ty::Unknown) {
                    self.err(
                        Diagnostic::new("MARMOT-E208", on.span, format!("switch splits strings (got {})", t.show()))
                            .hint("For a discriminated union use switch (x.kind); write other conditions with if.")
                            .fix("switch (shape.kind) { ... }"),
                    );
                } else if default.is_none() {
                    self.err(
                        Diagnostic::new("MARMOT-E208", span, "a switch over string needs default")
                            .hint("An open string cannot list every value as a case.")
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

    /// (when present, when missing) for the path `root.path…` of a value that may be missing:
    /// present, its type is the `some` variant and the path is marked so reading it gives the
    /// value (`present_value`). A `let` is narrowed too; `unassigned` drops it where the region
    /// assigns it.
    fn narrow_nil(&self, root: &str, path: &[String]) -> (Narrows, Narrows) {
        let Some(v) = self.lookup(root) else { return (vec![], vec![]) };
        if !matches!(v.kind, VarKind::Const | VarKind::Param | VarKind::Global | VarKind::Loop | VarKind::Let) {
            return (vec![], vec![]);
        }
        let labels = vec!["some".to_string()];
        let yes = self.replace_at(&v.ty, path, &|t| self.narrow_ty(t, Some("kind"), &labels, true));
        let no = self.replace_at(&v.ty, path, &|t| self.narrow_ty(t, Some("kind"), &labels, false));
        let mut yes: Narrows = yes.map(|t| vec![(root.to_string(), t)]).unwrap_or_default();
        if !yes.is_empty() {
            yes.push((some_mark(root, path), Ty::Unknown));
        }
        (yes, no.map(|t| vec![(root.to_string(), t)]).unwrap_or_default())
    }

    /// After `x = value` into a `let x: T | null`: when the value is present, `x` is narrowed
    /// to it (the checker wrapped it as `some(v)`).
    fn assigned_present(&self, name: &str, declared: &Ty, value: &Expr) -> Narrows {
        let present = matches!(&value.kind, ExprKind::Call { name, .. } if name == "some");
        if !present || self.nullable(declared).is_none() {
            return vec![];
        }
        let labels = vec!["some".to_string()];
        match self.narrow_ty(declared, Some("kind"), &labels, true) {
            Some(t) => vec![(name.to_string(), t), (some_mark(name, &[]), Ty::Unknown)],
            None => vec![],
        }
    }

    /// `narrows` without the `let` variables that `region` assigns (TS narrows them only up to
    /// the assignment).
    fn unassigned(&self, narrows: Narrows, region: &[Stmt]) -> Narrows {
        let lets: Vec<&String> = narrows
            .iter()
            .map(|(n, _)| n)
            .filter(|n| {
                let root = n.split(SOME_MARK).next().unwrap_or(n);
                self.lookup(root).is_some_and(|v| v.kind == VarKind::Let)
            })
            .collect();
        if lets.is_empty() {
            return narrows;
        }
        let assigned = assigned_names(&region.to_vec());
        narrows
            .into_iter()
            .filter(|(n, _)| {
                let root = n.split(SOME_MARK).next().unwrap_or(n);
                !(self.lookup(root).is_some_and(|v| v.kind == VarKind::Let) && assigned.contains(root))
            })
            .collect()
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
    fn cond_narrow(&mut self, c: &Expr) -> (Narrows, Narrows) {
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
            ExprKind::StdCall { name, args, targs }
                if name == crate::syntax::INSTANCEOF && args.len() == 1 && targs.len() == 1 =>
            {
                let labels = self.class_labels(&targs[0]);
                match ref_path(&args[0]) {
                    Some((root, mut path)) => {
                        path.push(crate::errors::CLASS_FIELD.into());
                        let yes = self.narrow_by_labels(&root, &path, &labels, true);
                        let no = self.narrow_by_labels(&root, &path, &labels, false);
                        (yes, no)
                    }
                    None => (vec![], vec![]),
                }
            }
            ExprKind::StdCall { name, args, .. }
                if matches!(name.as_str(), "#nil.is" | "#nil.isNull" | "#nil.isUndefined") && args.len() == 1 =>
            {
                match ref_path(&args[0]) {
                    Some((root, path)) => self.narrow_nil(&root, &path),
                    None => (vec![], vec![]),
                }
            }
            // b is read where a holds (`a !== null && a.b !== undefined`)
            ExprKind::Binary(BinOp::And, a, b) => {
                let (mut ta, _) = self.cond_narrow(a);
                self.narrow_frame(&ta);
                let (tb, _) = self.cond_narrow(b);
                self.pop();
                ta.extend(tb);
                (ta, vec![])
            }
            ExprKind::Binary(BinOp::Or, a, b) => {
                let (_, mut fa) = self.cond_narrow(a);
                self.narrow_frame(&fa);
                let (_, fb) = self.cond_narrow(b);
                self.pop();
                fa.extend(fb);
                (vec![], fa)
            }
            _ => (vec![], vec![]),
        }
    }

    /// A condition: `boolean`, or a value tested as TS does (`if (name)`, `while (n)`,
    /// `!items`): rewritten to the comparison TS makes (`truthy`).
    fn expect_cond(&mut self, c: &mut Expr) {
        match &mut c.kind {
            ExprKind::Unary(UnOp::Not, x) => {
                self.expect_cond(x);
                c.ty = Ty::Bool;
                return;
            }
            ExprKind::Binary(op @ (BinOp::And | BinOp::Or), l, r) => {
                let op = *op;
                self.expect_cond(l);
                let (tn, fn_) = self.cond_narrow(l);
                self.narrow_frame(if op == BinOp::And { &tn } else { &fn_ });
                self.expect_cond(r);
                self.pop();
                c.ty = Ty::Bool;
                return;
            }
            _ => {}
        }
        let t = self.infer(c, Some(&Ty::Bool));
        if self.sub(&t, &Ty::Bool) {
            return;
        }
        match self.truthy(c, &t) {
            Some(mut k) => {
                if k.ty != Ty::Bool {
                    self.expect_cond(&mut k);
                }
                *c = k;
            }
            None => self.err(
                Diagnostic::new("MARMOT-E204", c.span, format!("{} cannot be a condition", t.show()))
                    .ts("Uses the truthiness of a value.")
                    .hint("Write the comparison.")
                    .fix("if (text !== \"\")  /  if (count > 0)  /  if (found !== undefined)"),
            ),
        }
    }

    /// The comparison TS's truthiness makes for a checked `c` of type `t` (`ToBoolean`):
    /// `0`, `NaN`, `""`, null and undefined are false; a record, array or Map is always true
    /// (refused: a test that cannot fail is a mistake).
    fn truthy(&mut self, c: &Expr, t: &Ty) -> Option<Expr> {
        let span = c.span;
        let mk = |k: ExprKind| Expr::new(k, span);
        // already checked: typed here, not checked again
        let typed = |k: ExprKind, ty: Ty| Expr { kind: k, span, ty };
        let ne = |lit: ExprKind, ty: Ty| {
            typed(ExprKind::Binary(BinOp::Ne, Box::new(c.clone()), Box::new(typed(lit, ty))), Ty::Bool)
        };
        match self.resolve(t) {
            Ty::Int => Some(ne(ExprKind::Int(0), Ty::Int)),
            Ty::Float => Some(typed(std_call("#num.truthy", vec![c.clone()]), Ty::Bool)),
            Ty::Str | Ty::StrLit(_) => Some(ne(ExprKind::Str(String::new()), Ty::Str)),
            Ty::Union(items) if items.iter().all(|i| matches!(i, Ty::StrLit(_))) => {
                Some(ne(ExprKind::Str(String::new()), Ty::Str))
            }
            Ty::Null(x) | Ty::Option(x) => {
                // present, and (for a number, string or boolean) truthy itself
                let raw = match &c.kind {
                    ExprKind::StdCall { name, args, .. } if name == "#nil.value" => args[0].clone(),
                    _ => c.clone(),
                };
                let inner = self.resolve(&x);
                if matches!(inner, Ty::Null(_) | Ty::Option(_)) {
                    return None;
                }
                let is = mk(std_call("#nil.is", vec![raw.clone()]));
                if !matches!(inner, Ty::Int | Ty::Float | Ty::Str | Ty::StrLit(_) | Ty::Bool | Ty::Union(_)) {
                    return Some(is);
                }
                if matches!(&inner, Ty::Union(items) if !items.iter().all(|i| matches!(i, Ty::StrLit(_)))) {
                    return Some(is);
                }
                // the value is read again after the check: only a variable or field path
                ref_path(&raw)?;
                Some(mk(ExprKind::Binary(BinOp::And, Box::new(is), Box::new(raw))))
            }
            _ => None,
        }
    }

    // ---------- expressions ----------

    /// Checks `e` against `want`; converts it where TS has the same value (`coerce`), else
    /// reports a mismatch.
    pub fn expect(&mut self, e: &mut Expr, want: &Ty) -> Ty {
        let t = self.infer(e, Some(want));
        if !self.sub(&t, want) && self.coerce(e, &t, want) {
            return want.clone();
        }
        self.mismatch(e, &t, want);
        t
    }

    fn mismatch(&mut self, e: &Expr, t: &Ty, want: &Ty) {
        if !self.sub(t, want) {
            let mut d = Diagnostic::new(
                "MARMOT-E201",
                e.span,
                format!("type mismatch: expected {}, got {}", want.show(), t.show()),
            );
            if matches!(self.resolve(want), Ty::Option(_)) && !matches!(self.resolve(t), Ty::Option(_)) {
                d = d.hint("Where an Option<T> is expected, put some(value) or none().").fix("some(value)");
            } else if matches!(self.resolve(want), Ty::Result(..)) && !matches!(self.resolve(t), Ty::Result(..)) {
                d = d.hint("Where a Result<T, E> is expected, put ok(value) or err(error).").fix("return ok(value);");
            } else if self.resolve(want) == Ty::Int && self.resolve(t) == Ty::Float {
                d = d.hint("An int holds only integers; a number (float) may have a fraction. Declare the place as number, or round explicitly.").fix("Math.trunc(x)  or  x: number");
            } else if want == &Ty::Decimal && *t == Ty::Int {
                d = d.code_hint("MARMOT-E203", "Convert an int to decimal with dec.fromInt(n).", "dec.fromInt(n)");
            }
            self.err(d);
        }
    }

    pub fn infer(&mut self, e: &mut Expr, want: Option<&Ty>) -> Ty {
        let raw = std::mem::take(&mut self.raw);
        let t = self.infer_inner(e, want);
        e.ty = t.clone();
        if !raw && matches!(e.kind, ExprKind::Var(_) | ExprKind::Field(..)) {
            if let Some(vt) = self.present_value(e, &t) {
                wrap(e, vt.clone(), |x| std_call("#nil.value", vec![x]));
                return vt;
            }
        }
        t
    }

    /// The value inside `e` when `e` was checked not to be null/undefined (`x !== null`): its
    /// type is then the `some` variant and the path is marked (`narrow_nil`).
    fn present_value(&self, e: &Expr, t: &Ty) -> Option<Ty> {
        let (root, path) = ref_path(e)?;
        if !self.lookup(&root)?.some.contains(&path) {
            return None;
        }
        some_value(&self.resolve(t))
    }

    /// `a?.b` where b may be null (`T | null | undefined`) as `T | null` (`a?.b ?? null`), for
    /// `??` and `== null`, which treat both as missing.
    fn flatten_nil(&self, e: &mut Expr, t: &Ty) -> Ty {
        let Ty::Option(x) = self.resolve(t) else { return t.clone() };
        if !matches!(self.resolve(&x), Ty::Null(_)) {
            return t.clone();
        }
        let span = e.span;
        let null = Expr { kind: std_call("#nil.null", Vec::new()), span, ty: (*x).clone() };
        let lam = Expr {
            kind: ExprKind::Lambda {
                params: Vec::new(),
                ret: Some((*x).clone()),
                body: LambdaBody::Expr(Box::new(null)),
            },
            span,
            ty: Ty::fun(Vec::new(), (*x).clone()),
        };
        wrap(e, (*x).clone(), |a| std_call("#nil.or", vec![a, lam]));
        *x
    }

    /// (null?, inner type) of a type that may be missing: `T | null` or `T | undefined`.
    fn nullable(&self, t: &Ty) -> Option<(bool, Ty)> {
        match self.resolve(t) {
            Ty::Null(x) => Some((true, *x)),
            Ty::Option(x) => Some((false, *x)),
            _ => None,
        }
    }

    /// `null`, `undefined`, `x === null`, `a ?? b`, `a?.b` (lowered to `#nil.*`).
    fn nil_call(&mut self, e: &mut Expr, want: Option<&Ty>) -> Ty {
        let span = e.span;
        let ExprKind::StdCall { name, args, .. } = &mut e.kind else { return Ty::Unknown };
        let name = name.clone();
        match (name.as_str(), &mut args[..]) {
            // already checked (a template part)
            ("#nil.text", [_, _]) => Ty::Str,
            ("#nil.null" | "#nil.undefined", []) => {
                let null = name == "#nil.null";
                let word = if null { "null" } else { "undefined" };
                let other = if null { "undefined" } else { "null" };
                match want.map(|w| self.resolve(w)) {
                    Some(Ty::Null(x)) if null => Ty::Null(x),
                    Some(Ty::Option(x)) if !null => Ty::Option(x),
                    Some(Ty::Unknown) => Ty::Unknown,
                    Some(w @ (Ty::Null(_) | Ty::Option(_))) => {
                        self.err(
                            Diagnostic::new(
                                "MARMOT-E201",
                                span,
                                format!("type mismatch: expected {}, got {word}", w.show()),
                            )
                            .ts("null and undefined are different values; TS keeps them apart too.")
                            .hint(format!("This place holds {other} when the value is missing."))
                            .edit(Edit::new(span).t(other)),
                        );
                        Ty::Unknown
                    }
                    Some(w) => {
                        self.err(
                            Diagnostic::new(
                                "MARMOT-E201",
                                span,
                                format!("type mismatch: expected {}, got {word}", w.show()),
                            )
                            .hint(format!("Only a type written with `| {word}` holds {word}."))
                            .fix(format!("let x: {} | {word} = {word};", w.show())),
                        );
                        Ty::Unknown
                    }
                    None => {
                        self.err(
                            Diagnostic::new("MARMOT-E211", span, format!("`{word}` here has no type"))
                                .ts(format!("let x = {word}; gives x the type any (or {word})."))
                                .hint("Write the type of the variable.")
                                .fix(format!("let best: string | {word} = {word};")),
                        );
                        Ty::Unknown
                    }
                }
            }
            ("#nil.is" | "#nil.isNull" | "#nil.isUndefined", [x]) => {
                self.raw = true;
                let t = self.infer(x, None);
                let t = if name == "#nil.is" { self.flatten_nil(x, &t) } else { t };
                let r = self.resolve(&t);
                let word = if name == "#nil.isNull" { "null" } else { "undefined" };
                let ok = match (&r, name.as_str()) {
                    (Ty::Null(_), "#nil.isNull" | "#nil.is") | (Ty::Option(_), "#nil.isUndefined" | "#nil.is") => true,
                    (Ty::Unknown, _) => true,
                    // already checked: the narrowed `some`/`none` variant
                    (Ty::Record(fs), _) => {
                        fs.first().is_some_and(|(k, _)| k == "kind")
                            && matches!(fs.first().map(|f| &f.1), Some(Ty::StrLit(l)) if l == "some" || l == "none")
                            && x.ty != Ty::Unknown
                    }
                    _ => false,
                };
                if !ok {
                    let d = match &r {
                        Ty::Null(_) | Ty::Option(_) => {
                            let other = if word == "null" { "undefined" } else { "null" };
                            Diagnostic::new(
                                "MARMOT-E201",
                                span,
                                format!("{} is never {word}: its type is {}", "this value", t.show()),
                            )
                            .ts(format!("Comparing with {word} is always false here; TS does not catch it."))
                            .hint(format!("A missing value of this type is {other}. Compare with {other}, or use `== null` for both."))
                            .fix(format!("x !== {other}"))
                        }
                        _ => Diagnostic::new(
                            "MARMOT-E201",
                            span,
                            format!("this value is never null or undefined: its type is {}", t.show()),
                        )
                        .hint("Only a type written with `| null` or `| undefined` may be missing. Remove the check.")
                        .fix("if (x !== undefined) { ... }  where  x: T | undefined"),
                    };
                    self.err(d);
                }
                Ty::Bool
            }
            ("#nil.any", []) => {
                self.err(
                    Diagnostic::new("MARMOT-E104", span, "`== null` compares only a value with null or undefined")
                        .fix("x == null"),
                );
                Ty::Unknown
            }
            ("#nil.value", [x]) => {
                self.raw = true;
                let t = self.infer(x, None);
                match self.resolve(&t) {
                    Ty::Null(v) | Ty::Option(v) => *v,
                    r => some_value(&r).unwrap_or(Ty::Unknown),
                }
            }
            ("#nil.or", [a, b]) => {
                let t = self.infer(a, None);
                let t = self.flatten_nil(a, &t);
                let Some((_, inner)) = self.nullable(&t) else {
                    if t != Ty::Unknown {
                        self.err(
                            Diagnostic::new(
                                "MARMOT-E201",
                                a.span,
                                format!("the left side of `??` is never null or undefined: its type is {}", t.show()),
                            )
                            .ts("?? would always give the left side.")
                            .hint("Remove `?? ...`, or give the value a type written with `| undefined`.")
                            .edit(Edit::new(Span::new(a.span.end, span.end))),
                        );
                    }
                    self.lambda(b, &[], &Ty::Unknown);
                    return t;
                };
                // the right side: of the same type (`a ?? 0`), or again missing (`a ?? b ?? 0`)
                let bt = match &b.kind {
                    ExprKind::Lambda { body: LambdaBody::Expr(x), .. } if nil_lit(x).is_some() => t.clone(),
                    ExprKind::Lambda { body: LambdaBody::Expr(x), .. } => {
                        let x = (**x).clone();
                        self.trial_type(&x)
                    }
                    _ => Ty::Unknown,
                };
                let rt = if self.nullable(&bt).is_some() { t.clone() } else { inner };
                self.lambda(b, &[], &rt);
                rt
            }
            ("#nil.chain", [a, lam]) => {
                let t = self.infer(a, None);
                let Some((_, inner)) = self.nullable(&t) else {
                    if t != Ty::Unknown {
                        let q = a.span;
                        self.err(
                            Diagnostic::new(
                                "MARMOT-E201",
                                span,
                                format!("`?.` on a value that is never null or undefined: its type is {}", t.show()),
                            )
                            .ts("?. would always go on.")
                            .hint("Write `.` instead of `?.`.")
                            .edit(Edit::new(Span::new(q.end, q.end + 2)).t(".")),
                        );
                    }
                    return Ty::Unknown;
                };
                let ft = self.lambda(lam, &[inner], &Ty::Var(u32::MAX));
                let Ty::Fn(_, body) = ft else { return Ty::Unknown };
                match self.resolve(&body) {
                    // `a?.b` where b may be undefined: one undefined either way
                    Ty::Option(x) => Ty::Option(x),
                    // `a?.b` where b may be null: undefined, null or a value
                    Ty::Null(x) => Ty::opt(Ty::Null(x)),
                    Ty::Unknown => Ty::Unknown,
                    other => Ty::opt(other),
                }
            }
            _ => {
                for a in args.iter_mut() {
                    self.infer(a, None);
                }
                self.err(Diagnostic::new("MARMOT-E205", span, format!("unknown standard function `{name}`")));
                Ty::Unknown
            }
        }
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
                    let prim = |c: &Self, t: &Ty| {
                        let r = c.resolve(t);
                        matches!(r, Ty::Int | Ty::Float | Ty::Bool | Ty::Str | Ty::StrLit(_) | Ty::Unknown)
                            || matches!(&r, Ty::Union(items) if items.iter().all(|i| matches!(i, Ty::StrLit(_) | Ty::Str)))
                    };
                    // a value that may be missing is written as TS writes it: `undefined` or `null`
                    if let Ty::Option(inner) | Ty::Null(inner) = &r {
                        if prim(self, inner) && **inner != Ty::Never {
                            let null = matches!(r, Ty::Null(_));
                            let xspan = x.span;
                            let v = std::mem::replace(x, Expr::new(ExprKind::Bool(false), xspan));
                            let flag = Expr { kind: ExprKind::Bool(null), span: xspan, ty: Ty::Bool };
                            *x = Expr { kind: std_call("#nil.text", vec![v, flag]), span: xspan, ty: Ty::Str };
                            continue;
                        }
                    }
                    let ok = prim(self, &r);
                    if !ok {
                        let fix = if r == Ty::Decimal {
                            "`${dec.toString(price)}`"
                        } else {
                            "`${json.stringify(json.encode(value))}`"
                        };
                        self.err(
                            Diagnostic::new("MARMOT-E204", x.span, format!("a template cannot contain {}", t.show()))
                                .ts("A template turns any value into text with toString().")
                                .hint("Templates take only string, int, float and boolean.")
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
                            self.err(cap_leak(span, "used as a value"));
                        }
                        v.ty
                    }
                    None => {
                        if FORBIDDEN_GLOBALS.contains(&name.as_str())
                            || matches!(name.as_str(), "null" | "this" | "new")
                        {
                            Ty::Unknown
                        } else if self.fns.contains_key(&name) {
                            self.fn_as_value(e, want_r.as_ref())
                        } else if self.local_fns.contains(&name) || stdlib::global_fn(&name).is_some() {
                            self.err(
                                Diagnostic::new(
                                    "MARMOT-E113",
                                    span,
                                    format!("the function `{name}` cannot be used as a value"),
                                )
                                .hint("Functions are only called. To pass one, wrap it in an arrow function.")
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
                // `pair[0]` on a tuple: its field `0`
                if let (Some(items), ExprKind::Int(i)) = (r.tuple_items(), &idx.kind) {
                    let i = *i;
                    if i < 0 || i as usize >= items.len() {
                        self.err(Diagnostic::new("MARMOT-E205", idx.span, format!("{} has no element {i}", r.show())));
                        return Ty::Unknown;
                    }
                    let t = items[i as usize].clone();
                    let recv = std::mem::replace(&mut **recv, Expr::new(ExprKind::Int(0), span));
                    e.kind = ExprKind::Field(Box::new(recv), i.to_string());
                    return t;
                }
                match r {
                    Ty::Array(t) => {
                        // `xs[1.5]` is undefined in TS (not an index)
                        self.expect_integer(idx, "#num.index");
                        Ty::opt(*t)
                    }
                    Ty::Str | Ty::StrLit(_) => {
                        self.infer(idx, None);
                        self.err(str_index(span).edit(
                            Edit::new(span).s(recv.span).t(".at(").s(idx.span).t(")").changing_ts(
                                "it gives an Option: a missing position is none (undefined in TS) and a negative index counts from the end",
                            ),
                        ));
                        Ty::Unknown
                    }
                    Ty::Map(..) => {
                        self.infer(idx, None);
                        self.err(
                            Diagnostic::new("MARMOT-E205", span, "a Map is not read with [ ]")
                                .hint("m.get(k) returns an Option<V>.")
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
                            Diagnostic::new("MARMOT-E205", span, format!("{} cannot be read with [ ]", other.show()))
                                .hint("Read record fields with a dot. A collection with open-ended keys is a Map.")
                                .fix("record.field"),
                        );
                        Ty::Unknown
                    }
                }
            }
            ExprKind::Record(fields) => {
                let t = self.record_lit(fields, want, span);
                let filled = std::mem::take(&mut self.filled);
                for (at, n, x) in filled {
                    if at == span {
                        fields.push(RecField::Field(n, x));
                    } else {
                        self.filled.push((at, n, x));
                    }
                }
                t
            }
            // `[a, b]` where a tuple is expected: its record
            ExprKind::Array(items)
                if want_r.as_ref().and_then(|w| w.tuple_items()).is_some_and(|t| t.len() == items.len())
                    && items.iter().all(|i| matches!(i, ArrElem::Item(_))) =>
            {
                let fields = std::mem::take(items)
                    .into_iter()
                    .enumerate()
                    .filter_map(|(i, x)| match x {
                        ArrElem::Item(x) => Some(RecField::Field(i.to_string(), x)),
                        ArrElem::Spread(_) => None,
                    })
                    .collect();
                e.kind = ExprKind::Record(fields);
                self.infer_inner(e, want)
            }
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
                                self.err(cap_leak(x.span, "put in an array"));
                            }
                            if t == Ty::Regex {
                                self.err(regex_pos(x.span));
                            }
                            elems.push(t);
                        }
                        ArrElem::Spread(x) => {
                            let t = self.infer(x, want);
                            // `[...s]` of a Set: its values in insertion order
                            if let Ty::Map(k, v) = self.resolve(&t) {
                                if *v == Ty::Never {
                                    wrap(x, Ty::arr((*k).clone()), |v| std_call("map.keys", vec![v]));
                                    elems.push(*k);
                                    continue;
                                }
                            }
                            match self.resolve(&t) {
                                Ty::Array(inner) => {
                                    if let Some(w) = &elem_want {
                                        if !self.sub(&inner, w) {
                                            self.err(Diagnostic::new(
                                                "MARMOT-E201",
                                                x.span,
                                                format!("expected {}[], got {}", w.show(), t.show()),
                                            ));
                                        }
                                    }
                                    elems.push(*inner)
                                }
                                Ty::Unknown => {}
                                other => self.err(Diagnostic::new(
                                    "MARMOT-E201",
                                    x.span,
                                    format!("only arrays can be spread into an array (got {})", other.show()),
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
                        if self.num_join(&elems) {
                            // `[1, 2.5]` is a number[] (TS): the ints become doubles
                            for it in items.iter_mut() {
                                match it {
                                    ArrElem::Item(x) => {
                                        let t = x.ty.clone();
                                        self.coerce(x, &t, &Ty::Float);
                                    }
                                    ArrElem::Spread(x) => {
                                        let t = x.ty.clone();
                                        self.coerce(x, &t, &Ty::arr(Ty::Float));
                                    }
                                }
                            }
                            return Ty::arr(Ty::Float);
                        }
                        Ty::arr(widen(&self.join(elems)))
                    }
                }
            }
            ExprKind::Binary(op @ (BinOp::Eq | BinOp::Ne), l, r) if nil_lit(l).or(nil_lit(r)).is_some() => {
                // `x === null` / `x !== undefined` / `x == null`: is x present
                let op = *op;
                let (x, lit) = if nil_lit(r).is_some() { (l, nil_lit(r)) } else { (r, nil_lit(l)) };
                let test = match lit {
                    Some("#nil.null") => "#nil.isNull",
                    Some("#nil.undefined") => "#nil.isUndefined",
                    _ => "#nil.is",
                };
                let x = std::mem::replace(&mut **x, Expr::new(ExprKind::Bool(false), span));
                let mut is = Expr::new(std_call(test, vec![x]), span);
                is.ty = Ty::Bool;
                // `x === null` is "not present"
                e.kind = if op == BinOp::Eq { ExprKind::Unary(UnOp::Not, Box::new(is)) } else { is.kind };
                if let ExprKind::Unary(_, inner) = &mut e.kind {
                    self.infer(inner, None);
                    return Ty::Bool;
                }
                self.infer_inner(e, want)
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
                                format!("- applies only to int and float (got {})", other.show()),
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
                    None if self.num_join(&[ta.clone(), tb.clone()]) => {
                        self.coerce(a, &ta, &Ty::Float);
                        self.coerce(b, &tb, &Ty::Float);
                        Ty::Float
                    }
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
            ExprKind::Lambda { .. } => self.value_lambda(e, want_r.as_ref()),
            // checked again (a receiver checked once more as an argument …): from the lambda
            ExprKind::FnValue { lambda, .. } => {
                let l = (**lambda).clone();
                *e = l;
                self.value_lambda(e, want_r.as_ref())
            }
            ExprKind::Closure { .. } => e.ty.clone(),
            ExprKind::Apply { .. } => self.apply_fn(e),
            ExprKind::StdCall { name, .. } if name.starts_with("#nil.") => self.nil_call(e, want),
            // `Dir.Up` (the rewriter made it `#enum("Up")` of type `Dir`)
            ExprKind::StdCall { name, args, targs } if name == "#enum" => {
                let (Some(Ty::Named(q)), Some(ExprKind::Str(m))) = (targs.first(), args.first().map(|a| &a.kind))
                else {
                    return Ty::Unknown;
                };
                let (q, m) = (q.clone(), m.clone());
                let shown = q.rsplit(QUAL).next().unwrap_or(&q).to_string();
                match self.enums.get(&q).map(|ms| ms.iter().find(|(n, _)| *n == m).map(|(_, v)| v.kind.clone())) {
                    Some(Some(v)) => {
                        e.kind = v;
                        Ty::Named(q)
                    }
                    Some(None) => {
                        self.err(Diagnostic::new("MARMOT-E205", span, format!("enum {shown} has no member `{m}`")));
                        Ty::Unknown
                    }
                    None => {
                        self.err(
                            Diagnostic::new("MARMOT-E201", span, format!("`{shown}` is a type, not a value"))
                                .hint("Only enum types have members to read (E.A)."),
                        );
                        Ty::Unknown
                    }
                }
            }
            // `Level[x]` (the rewriter made it `#enum.at(x)` of type `Level`): the member's name, or
            // undefined, as TS's reverse mapping; `Dir["Up"]` is the member itself
            ExprKind::StdCall { name, args, targs } if name == "#enum.at" => {
                let (Some(Ty::Named(q)), Some(mut at)) = (targs.first().cloned(), args.first().cloned()) else {
                    return Ty::Unknown;
                };
                let shown = q.rsplit(QUAL).next().unwrap_or(&q).to_string();
                let Some(members) = self.enums.get(&q).cloned() else {
                    self.err(
                        Diagnostic::new("MARMOT-E201", span, format!("`{shown}` is a type, not a value"))
                            .hint("Only enum types have members to read (E.A, E[n])."),
                    );
                    return Ty::Unknown;
                };
                if let ExprKind::Str(_) = &at.kind {
                    e.kind = ExprKind::StdCall { name: "#enum".into(), args: vec![at], targs: vec![Ty::Named(q)] };
                    return self.infer(e, want);
                }
                if members.iter().any(|(_, v)| matches!(v.kind, ExprKind::Str(_))) {
                    self.err(
                        Diagnostic::new(
                            "MARMOT-E205",
                            span,
                            format!("`{shown}` is a string enum: it has no reverse lookup"),
                        )
                        .ts("A string enum has no member named by its value: the result is undefined.")
                        .hint("Use the member (Dir.Up) or its value (the string itself)."),
                    );
                    return Ty::Unknown;
                }
                let t = self.infer(&mut at, None);
                let rt = self.resolve(&t);
                if !matches!(rt, Ty::Int | Ty::Float) {
                    let shown_t = t.show();
                    self.err(Diagnostic::new(
                        "MARMOT-E201",
                        at.span,
                        format!("`{shown}[…]` needs a number, not {shown_t}"),
                    ));
                    return Ty::Unknown;
                }
                if !matches!(at.kind, ExprKind::Var(_) | ExprKind::Int(_) | ExprKind::Float(_)) {
                    self.err(
                        Diagnostic::new(
                            "MARMOT-E205",
                            at.span,
                            format!("`{shown}[…]` takes a name or a number literal"),
                        )
                        .hint("Put the value in a const first.")
                        .fix(format!("const k = …; {shown}[k]")),
                    );
                    return Ty::Unknown;
                }
                // the last member with a value wins, as TS assigns the reverse mapping in order
                let mut seen: Vec<(i64, String)> = Vec::new();
                for (m, v) in &members {
                    if let ExprKind::Int(n) = v.kind {
                        seen.retain(|(k, _)| *k != n);
                        seen.push((n, m.clone()));
                    }
                }
                let mut chain = Expr::new(
                    ExprKind::StdCall { name: "#nil.undefined".into(), args: Vec::new(), targs: Vec::new() },
                    span,
                );
                for (n, m) in seen.into_iter().rev() {
                    let test = Expr::new(
                        ExprKind::Binary(BinOp::Eq, Box::new(at.clone()), Box::new(Expr::new(ExprKind::Int(n), span))),
                        span,
                    );
                    chain = Expr::new(
                        ExprKind::Cond(Box::new(test), Box::new(Expr::new(ExprKind::Str(m), span)), Box::new(chain)),
                        span,
                    );
                }
                *e = chain;
                let want = Ty::Option(Box::new(Ty::Str));
                self.expect(e, &want);
                want
            }
            // `new Set(x)`: the values of an array, or a copy of a Set
            ExprKind::StdCall { name, args, .. } if name == "#set.new" && args.len() == 1 => {
                let t = self.trial_type(&args[0]);
                match self.resolve(&t) {
                    Ty::Array(_) => *name = "#set.from".into(),
                    Ty::Map(_, v) if *v == Ty::Never => *name = "#map.copy".into(),
                    Ty::Unknown => {}
                    other => {
                        self.err(
                            Diagnostic::new(
                                "MARMOT-E201",
                                span,
                                format!("new Set(x) takes an array or a Set (got {})", other.show()),
                            )
                            .fix("new Set(xs)"),
                        );
                        return Ty::Unknown;
                    }
                }
                self.infer(e, want)
            }
            ExprKind::StdCall { name, args, targs } if (name == "#as" || name == "#satisfies") && args.len() == 1 => {
                let to = targs.first().cloned().unwrap_or(Ty::Unknown);
                self.validate_ty(&to, span, false);
                let widen_only = name == "#as";
                let mut x = args.remove(0);
                let t = self.infer(&mut x, Some(&to));
                if !self.sub(&t, &to) && !(widen_only && self.coerce(&mut x, &t, &to)) {
                    let word = if widen_only { "as" } else { "satisfies" };
                    self.err(
                        Diagnostic::new(
                            "MARMOT-E110",
                            span,
                            format!("marmot is TS syntax but `{word}` cannot turn {} into {}", t.show(), to.show()),
                        )
                        .ts("as tells the checker to trust a type it cannot see.")
                        .hint("as only widens (a value already of that type). To narrow, check the value: compare its kind, or test it against undefined.")
                        .fix("if (shape.kind === \"circle\") { ... }"),
                    );
                }
                let out = if widen_only { to } else { t };
                *e = x;
                out
            }
            ExprKind::Call { .. } | ExprKind::Method { .. } | ExprKind::StdCall { .. } => self.call(e, want),
        }
    }

    /// `int`s and `number`s together (at least one `number`): TS sees one number type, so
    /// the `int`s become doubles.
    fn num_join(&self, ts: &[Ty]) -> bool {
        let rs: Vec<Ty> = ts.iter().map(|t| self.resolve(t)).collect();
        rs.iter().all(|t| matches!(t, Ty::Int | Ty::Float)) && rs.contains(&Ty::Float)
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
        let is_opt_res = matches!(r, Ty::Option(_) | Ty::Null(_) | Ty::Result(..))
            || (vars.len() > 1
                && vars.iter().all(|v| matches!(v, Ty::Record(fs) if fs.iter().any(|(n, _)| n == "kind"))));
        if is_opt_res && !out.is_empty() {
            let name = match &recv.kind {
                ExprKind::Var(n) => n.clone(),
                _ => "x".into(),
            };
            let (kind, what) = match f {
                "error" => ("err", "err"),
                _ => match r {
                    Ty::Result(..) => ("ok", "ok"),
                    _ => ("some", "some"),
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
                Diagnostic::new("MARMOT-E206", span, format!("`{name}` is read with .{f} before its kind is checked ({})", rt.show()))
                    .ts("Takes the value out trusting it is there (undefined if not).")
                    .hint(format!("First check that kind is \"{what}\"; inside that branch .{f} is available. Only const variables and parameters are narrowed."))
                    .fix(format!("if ({name}.kind === {first_kind}) {{ ... {name}.{f} ... }}")),
            );
            return Ty::union(out);
        }
        if let Some((null, inner)) = self.nullable(rt) {
            let word = if null { "null" } else { "undefined" };
            let ts = if matches!(recv.kind, ExprKind::Index(..)) {
                "xs[i] is T in TS even past the end (then it is undefined at run time)."
            } else {
                "Reading a field of a value that may be missing."
            };
            self.err(
                Diagnostic::new(
                    "MARMOT-E206",
                    span,
                    format!("`.{f}` read from a value that may be {word} ({} | {word})", inner.show()),
                )
                .ts(ts)
                .hint(format!("Check it first (`if (x !== {word})`), or read with ?. (undefined when missing) and give a fallback with ??."))
                .edit(Edit::new(Span::new(recv.span.end, recv.span.end)).t("?")),
            );
            return Ty::Unknown;
        }
        self.err(
            Diagnostic::new("MARMOT-E205", span, format!("{} has no field `{f}`", rt.show()))
                .hint("Only the fields written in the record type can be read.")
                .fix("Add the field to the type declaration or fix the name."),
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
                                format!("only records can be spread into a record (got {})", other.show()),
                            )
                            .hint("Narrow a union by its kind before spreading it."),
                        ),
                    }
                }
                RecField::Field(n, x) => {
                    if explicit.contains(n) {
                        self.err(Diagnostic::new("MARMOT-E214", x.span, format!("field `{n}` appears twice")));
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
                        self.err(cap_leak(x.span, "put in a record"));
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
        // a missing property that may be undefined (`a?: T`) is undefined, as in TS
        if let Some(fs) = &target {
            for (n, t) in fs {
                if !out.iter().any(|(o, _)| o == n) && matches!(self.resolve(t), Ty::Option(_)) {
                    out.push((n.clone(), t.clone()));
                    let mut none = Expr::new(std_call("#nil.undefined", Vec::new()), span);
                    none.ty = t.clone();
                    self.filled.push((span, n.clone(), none));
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
                    Diagnostic::new("MARMOT-E201", span, format!("missing fields in record: {}", m.join(", ")))
                        .ts("A missing optional property is undefined.")
                        .hint("Fill every field of a record. For a value that may be missing, give the field an Option type and put none().")
                        .fix(format!("{{ ..., {}: ... }}", m.join(": ..., "))),
                );
                return want.cloned().unwrap_or(got);
            }
            if !extra.is_empty() {
                let m: Vec<String> = extra.iter().map(|s| s.to_string()).collect();
                self.err(
                    Diagnostic::new("MARMOT-E201", span, format!("fields not in the type: {}", m.join(", ")))
                        .hint("Put in only the fields written in the type."),
                );
                return want.cloned().unwrap_or(got);
            }
            let _ = span;
        }
        got
    }

    fn binary(&mut self, op: BinOp, l: &mut Expr, r: &mut Expr, span: Span) -> Ty {
        if matches!(op, BinOp::And | BinOp::Or) {
            // as a value (`const ok = a && b`) TS gives one of the operands: both boolean here
            let word = if op == BinOp::And { "&&" } else { "||" };
            let lt = self.infer(l, Some(&Ty::Bool));
            let (tn, fn_) = self.cond_narrow(l);
            self.narrow_frame(if op == BinOp::And { &tn } else { &fn_ });
            let rt = self.infer(r, Some(&Ty::Bool));
            self.pop();
            for (x, t) in [(&*l, &lt), (&*r, &rt)] {
                if !self.sub(t, &Ty::Bool) && *t != Ty::Unknown {
                    let fix = if op == BinOp::Or {
                        "a ?? fallback  /  a !== \"\" ? a : fallback"
                    } else {
                        "a !== undefined ? b : undefined"
                    };
                    self.err(
                        Diagnostic::new(
                            "MARMOT-E204",
                            x.span,
                            format!("marmot is TS syntax but `{word}` gives only a boolean here (got {})", t.show()),
                        )
                        .ts(format!("As a value, {word} gives one of its operands, not true or false."))
                        .hint(format!("Outside conditions both sides of {word} are boolean. To pick a value, use ?? or a ternary."))
                        .fix(fix),
                    );
                }
            }
            return Ty::Bool;
        }
        let lt = self.infer(l, None);
        let want_r = if self.resolve(&lt) == Ty::Float { Some(Ty::Float) } else { None };
        let rt = self.infer(r, want_r.as_ref());
        let (mut a, mut b) = (self.resolve(&lt), self.resolve(&rt));
        let (mut lt, mut rt) = (lt, rt);
        // TS has one number type (a double): an `int` beside a `number`, and both sides of
        // `/`, are computed as doubles (every `int` is an exact double, so nothing changes)
        let num = |t: &Ty| matches!(t, Ty::Int | Ty::Float);
        let arith = !matches!(op, BinOp::And | BinOp::Or);
        if arith && num(&a) && num(&b) && (a != b || (op == BinOp::Div && a == Ty::Int)) {
            for (x, xt) in [(&mut *l, &mut lt), (&mut *r, &mut rt)] {
                if self.resolve(xt) == Ty::Int {
                    self.coerce(x, &Ty::Int, &Ty::Float);
                    *xt = Ty::Float;
                }
            }
            (a, b) = (Ty::Float, Ty::Float);
        }
        let strish = |t: &Ty| {
            matches!(t, Ty::Str | Ty::StrLit(_))
                || matches!(t, Ty::Union(i) if i.iter().all(|x| matches!(x, Ty::Str | Ty::StrLit(_))))
        };
        // `"n = " + n`: TS turns the number or boolean into text, as a template does
        if op == BinOp::Add && (strish(&a) != strish(&b)) {
            let other = if strish(&a) { &b } else { &a };
            if matches!(other, Ty::Int | Ty::Float | Ty::Bool) {
                let x = if strish(&a) { &mut *r } else { &mut *l };
                wrap(x, Ty::Str, |v| ExprKind::Template { quasis: vec![String::new(), String::new()], exprs: vec![v] });
                return Ty::Str;
            }
            // a value that may be missing: `undefined` or `null` when it is
            if let Ty::Option(inner) | Ty::Null(inner) = other {
                let inner = self.resolve(inner);
                let prim = matches!(inner, Ty::Int | Ty::Float | Ty::Bool) || strish(&inner);
                if prim {
                    let null = matches!(other, Ty::Null(_));
                    let x = if strish(&a) { &mut *r } else { &mut *l };
                    let xspan = x.span;
                    let flag = Expr { kind: ExprKind::Bool(null), span: xspan, ty: Ty::Bool };
                    wrap(x, Ty::Str, |v| std_call("#nil.text", vec![v, flag]));
                    return Ty::Str;
                }
            }
        }
        // `a < b` on strings: TS compares UTF-16 code units, as `str.compare` does
        if matches!(op, BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge) && strish(&a) && strish(&b) {
            let span_l = l.span;
            let left = std::mem::replace(&mut *l, Expr::new(ExprKind::Int(0), span_l));
            let right = std::mem::replace(&mut *r, Expr { kind: ExprKind::Int(0), span: span_l, ty: Ty::Int });
            *l = Expr { kind: std_call("str.compare", vec![left, right]), span: span_l, ty: Ty::Int };
            return Ty::Bool;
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
                                "cannot join a string and {} with +",
                                if strish(a) { rt.show() } else { lt.show() }
                            ),
                        )
                        .ts("\"a\" + 1 becomes \"a1\" (automatic conversion).")
                        .hint("Use a template to put other values into text.")
                        .fix("`count: ${n}`"),
                    );
                    return Ty::Str;
                }
                if num(a) && num(b) && a == b {
                    return a.clone();
                }
                self.err(Diagnostic::new(
                    "MARMOT-E201",
                    span,
                    format!("{} cannot be used with {} and {}", op.text(), lt.show(), rt.show()),
                ));
                Ty::Unknown
            }
            BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                if *a == Ty::Decimal || *b == Ty::Decimal {
                    self.err(dec_op(span, op.text()));
                } else if strish(a) || strish(b) {
                    let mut d = Diagnostic::new("MARMOT-E204", span, "strings are not compared with < or >")
                        .ts("String < compares UTF-16 units; for digit strings \"10\" < \"9\" is true.")
                        .hint("str.compare(a, b) returns -1, 0 or 1 in the same UTF-16 order.")
                        .fix("str.compare(a, b) < 0");
                    if let (Some((ls, rs)), true) = (sides, strish(a) && strish(b)) {
                        // the same order as TS's operator: same result
                        d = d.edit(
                            Edit::new(span).t("str.compare(").s(ls).t(", ").s(rs).t(format!(") {} 0", op.text())),
                        );
                    }
                    self.err(d);
                } else if !(num(a) && num(b)) {
                    self.err(Diagnostic::new(
                        "MARMOT-E201",
                        span,
                        format!("{} applies only to int and float ({}, {})", op.text(), lt.show(), rt.show()),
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
                                "{} cannot be compared with {}",
                                if prim(a) { rt.show() } else { lt.show() },
                                op.text()
                            ),
                        )
                        .ts("=== on records and arrays compares identity (same object).")
                        .hint("To compare values use equals(a, b); for a discriminated union compare the kind.")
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
                                    format!("{} and {} can never be equal", lt.show(), rt.show()),
                                )
                                .hint("The value is not in the literal union. Check the spelling."),
                            );
                        }
                    }
                } else if !(a == b || (num(a) && num(b) && a == b)) {
                    let msg = "MARMOT-E201";
                    self.err(
                        Diagnostic::new(msg, span, format!("cannot compare {} and {}", lt.show(), rt.show()))
                            .hint("Both sides must have the same type."),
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
                            format!("`{ns}.{name}` is a value, not a function"),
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
                            self.err(Diagnostic::new("MARMOT-E205", span, format!("unknown value `{full}`")));
                            Ty::Unknown
                        }
                    };
                }
            }
        }
        // `f(x)` on a local function value
        if let ExprKind::Call { name, args, targs } = &mut e.kind {
            if !name.contains(QUAL) && self.lookup(name).is_some() {
                if !targs.is_empty() {
                    self.err(Diagnostic::new("MARMOT-E212", span, "a function value takes no type arguments"));
                }
                let callee = Expr::new(ExprKind::Var(name.clone()), span);
                let args = std::mem::take(args);
                e.kind = ExprKind::Apply { callee: Box::new(callee), args };
                return self.apply_fn(e);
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
                                "module-level const cannot call user functions",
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
                        let t = self.apply_sig_in(local_name(&name), &sig, args, want, span, &explicit, true);
                        *targs = self.last_subst.iter().map(|x| x.clone().unwrap_or(Ty::Unknown)).collect();
                        return t;
                    }
                    if !targs.is_empty() {
                        self.err(Diagnostic::new(
                            "MARMOT-E212",
                            span,
                            format!("`{}` is not a generic function and takes no type arguments", local_name(&name)),
                        ));
                    }
                    self.facts.calls.entry(self.current_fn.clone()).or_default().push((name.clone(), span));
                    if self.in_const_init {
                        self.err(
                            Diagnostic::new(
                                "MARMOT-E114",
                                span,
                                "module-level const cannot call user functions",
                            )
                            .ts("Functions run when the module is loaded (initialization order problems).")
                            .hint("A top-level const is built only from literals, standard functions and earlier consts.")
                            .fix("Call it inside a function."),
                        );
                    }
                    // an argument left out where the parameter may be undefined (`x?: T`) is undefined
                    while args.len() < f.params.len() && matches!(self.resolve(&f.params[args.len()]), Ty::Option(_)) {
                        let mut none = Expr::new(std_call("#nil.undefined", Vec::new()), span);
                        none.ty = f.params[args.len()].clone();
                        args.push(none);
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
                            format!("`{}` is not a class, so new cannot be used", local_name(class)),
                        )
                        .ts("new creates objects.")
                        .hint("new is only for the classes of this program. Build records with literals.")
                        .fix("const p: Point = { x: 1, y: 2 };"),
                    );
                } else if !FORBIDDEN_GLOBALS.contains(&name.as_str()) {
                    if self.lookup(&name).is_some() {
                        self.err(Diagnostic::new("MARMOT-E113", span, format!("`{name}` is not a function")));
                    } else {
                        self.err(unknown_name(span, &name));
                    }
                }
                Ty::Unknown
            }
            ExprKind::StdCall { name, args, targs }
                if name == crate::syntax::INSTANCEOF && args.len() == 1 && targs.len() == 1 =>
            {
                let class = targs[0].clone();
                self.instance_of(&mut args[0], &class, span)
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
                            self.err(
                                Diagnostic::new(code, span, format!("`{name}` does not exist")).hint(hint).fix(fix),
                            );
                        } else if stdlib::ns_const(ns, f).is_some() {
                            // reported where the call was rewritten
                        } else {
                            self.err(
                                Diagnostic::new("MARMOT-E205", span, format!("unknown standard function `{name}`"))
                                    .hint("The standard functions are listed in docs/marmot-rules.md section 4."),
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
                // `r.f(x)` where field `f` holds a function
                if let Ty::Record(fs) = &r {
                    if fs.iter().any(|(n, t)| *n == name && matches!(self.resolve(t), Ty::Fn(..))) {
                        let recv = std::mem::replace(recv, Box::new(Expr::new(ExprKind::Int(0), span)));
                        let rspan = recv.span;
                        let callee = Expr::new(ExprKind::Field(recv, name), Span::new(rspan.start, span.end));
                        let args = std::mem::take(args);
                        e.kind = ExprKind::Apply { callee: Box::new(callee), args };
                        self.diags.truncate(before);
                        return self.apply_fn(e);
                    }
                }
                if r == Ty::Cap(Cap::Workers) && name == "start" {
                    return self.worker_start(args, span);
                }
                // a union of string literals is a string (as in TS)
                let r = if is_str_union(&r) { Ty::Str } else { r };
                // an `int` is a TS number too: `n.toFixed(2)` is the double's method
                let r = if r == Ty::Int
                    && stdlib::method(&r, &name).is_none()
                    && stdlib::method(&Ty::Float, &name).is_some()
                {
                    self.coerce(recv, &Ty::Int, &Ty::Float);
                    Ty::Float
                } else {
                    r
                };
                if let Some(mut sig) = stdlib::method(&r, &name) {
                    if let (Ty::Array(el), "toSorted", true) = (&r, name.as_str(), args.is_empty()) {
                        if !self.sub(el, &Ty::Str) {
                            self.err(
                                Diagnostic::new(
                                    "MARMOT-E212",
                                    span,
                                    format!(
                                        "toSorted() without a compare function works only on string[] (got {})",
                                        rt.show()
                                    ),
                                )
                                .ts("Without a compare function values are compared as text (10 sorts before 9).")
                                .hint("Pass a compare function that returns an int, e.g. (a, b) => a - b on ints.")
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
                                    format!(
                                        "{name} works only on arrays of primitive values (string, number, boolean)"
                                    ),
                                )
                                .ts("includes searches with === (identity).")
                                .hint("Search records with some and equals.")
                                .fix("items.some((x) => equals(x, target))"),
                            );
                        }
                        // literal-union arrays accept any string to search for
                        if matches!(self.resolve(el), Ty::StrLit(_) | Ty::Union(_)) {
                            sig.params[0] = Ty::Str;
                        }
                    }
                    if let (Ty::Array(el), "join") = (&r, name.as_str()) {
                        // numbers and booleans are joined as their text (TS's ToString)
                        let kind = match self.resolve(el) {
                            Ty::Int => Some(0),
                            Ty::Float => Some(1),
                            Ty::Bool => Some(2),
                            _ => None,
                        };
                        if let Some(k) = kind {
                            let at = recv.span;
                            wrap(recv, Ty::arr(Ty::Str), |x| {
                                std_call(
                                    "#arr.toStrings",
                                    vec![x, Expr { kind: ExprKind::Int(k), span: at, ty: Ty::Int }],
                                )
                            });
                        } else if !self.sub(el, &Ty::Str) {
                            self.err(
                                Diagnostic::new(
                                    "MARMOT-E204",
                                    span,
                                    format!("join works only on string[] (got {})", rt.show()),
                                )
                                .hint("Turn the values into text with map first.")
                                .fix("items.map((n) => `${n}`).join(\",\")"),
                            );
                        }
                    }
                    self.to_integer = matches!(r, Ty::Str | Ty::StrLit(_) | Ty::Array(_) | Ty::Float);
                    let t = self.apply_sig(&name, &sig, args, want, span, &explicit);
                    if let (Ty::Cap(Cap::Db), "findBy", [table, field, value]) = (&r, name.as_str(), &args[..]) {
                        self.check_find_by(table, field, value);
                    }
                    return t;
                }
                // an arrow function given to a missing method is not checked on its own
                for a in args.iter_mut().filter(|a| !matches!(a.kind, ExprKind::Lambda { .. })) {
                    self.infer(a, None);
                }
                if let Some((code, hint, fix)) = stdlib::missing_method_advice(&r, &name) {
                    let mut d = Diagnostic::new(code, span, format!("{} has no method .{name}()", rt.show()))
                        .ts(format!("Uses .{name}()."))
                        .hint(hint)
                        .fix(fix);
                    if let Some(edit) = missing_method_edit(&r, &name, span, recv.span, args) {
                        d = d.edit(edit);
                    }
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
                        Diagnostic::new("MARMOT-E205", span, format!("{} has no method .{name}()", rt.show()))
                            .hint("The available methods are listed in docs/marmot-rules.md sections 4 and 5."),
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
            d.ts("new Worker(\"worker.js\") starts another file and onmessage receives its replies.")
                .hint("A worker is one top-level function: it takes one message and returns one reply. Pass the capabilities that function uses to start as well.")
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
                self.err(shape(Diagnostic::new(
                    "MARMOT-E113",
                    span,
                    "workers.start takes the name of a top-level function",
                )));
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
                    "worker function `{name}` must not be generic and must take (message, …capabilities), and start must get those capabilities (got {} arguments for {} parameters)",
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
        for (what, t) in [("message", &msg), ("reply", &out)] {
            if !matches!(t, Ty::Unknown) && !plain(self, t) {
                self.err(
                    Diagnostic::new(
                        "MARMOT-E201",
                        span,
                        format!("the worker {what} type {} cannot be copied between threads", t.show()),
                    )
                    .ts("postMessage copies values by structured cloning (functions and class instance methods are lost).")
                    .hint("Messages and replies must be data types (numbers, strings, booleans, decimal, arrays, Map, records, unions).")
                    .fix("type Job = { id: string; n: int };"),
                );
            }
        }
        // the caller depends on the handler (effects, recursion)
        self.facts.calls.entry(self.current_fn.clone()).or_default().push((f, span));
        self.worker_starts.insert(span);
        if self.in_const_init {
            self.err(Diagnostic::new("MARMOT-E114", span, "module-level const cannot start a worker"));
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
        self.apply_sig_in(name, sig, args, want, span, explicit, false)
    }

    /// `user`: a generic function of the program, which takes function values (closures);
    /// a standard function runs its arrow function arguments in place.
    #[allow(clippy::too_many_arguments)]
    fn apply_sig_in(
        &mut self,
        name: &str,
        sig: &Sig,
        args: &mut [Expr],
        want: Option<&Ty>,
        span: Span,
        explicit: &[Ty],
        user: bool,
    ) -> Ty {
        let to_integer = std::mem::replace(&mut self.to_integer, false);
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
                    format!("{name} needs {} type arguments (got {})", sig.vars, explicit.len()),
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
                    format!("at least {}", sig.min)
                } else if sig.min < sig.params.len() {
                    format!("{} to {}", sig.min, sig.params.len())
                } else {
                    format!("{}", sig.params.len())
                };
                self.err(Diagnostic::new(
                    "MARMOT-E212",
                    span,
                    format!("{name} expects {want} arguments, got {}", args.len()),
                ));
                sig
            }
        };
        if let Some(w) = want {
            if contains_var(&sig.ret) {
                self.bind_from(&sig.ret, w, &mut s, 0);
            }
        }
        // `xs.map(f)`: `(x, i) => f(x)` (TS passes every argument; f reads its own)
        if !user {
            for (a, p) in args.iter_mut().zip(sig.params.iter()) {
                if let Ty::Fn(ps, _) = p {
                    if !matches!(a.kind, ExprKind::Lambda { .. }) {
                        self.eta_expand(a, ps.len(), name);
                    }
                }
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
            let int_var = contains_var(p) && self.resolve(&p_now) == Ty::Int;
            let t = if contains_var(&p_now) {
                self.infer(a, None)
            } else if int_var {
                // bound to `int` by an earlier argument; a `number` here makes it `number`
                self.infer(a, Some(&p_now))
            } else if to_integer && p_now == Ty::Int {
                self.expect_integer(a, "#num.toInteger")
            } else {
                self.expect(a, &p_now)
            };
            self.allowed_cap = None;
            if contains_cap(&t) && !cap_param {
                self.err(cap_leak(a.span, "passed here"));
            }
            if (contains_var(&p_now) && !self.unify(&p_now, &t, &mut s)) || (int_var && !self.unify(p, &t, &mut s)) {
                self.err(Diagnostic::new(
                    "MARMOT-E201",
                    a.span,
                    format!("argument type mismatch in {name}: expected {}, got {}", subst(p, &s).show(), t.show()),
                ));
            }
        }
        // `mapAll([1, 2], (x: number) => …)`: the written parameter types count (T is number)
        if user {
            for (a, p) in args.iter().zip(sig.params.iter()) {
                let (ExprKind::Lambda { params, .. }, Ty::Fn(ps, _)) = (&a.kind, p) else { continue };
                for (lp, pt) in params.iter().zip(ps.iter()) {
                    if let Some(t) = &lp.ty {
                        if contains_var(pt) {
                            self.unify(pt, t, &mut s);
                        }
                    }
                }
            }
        }
        // lambdas; again when an `int` type argument became `number` while checking them (the
        // arrow functions' parameters may have that type: `reduce((acc, x) => acc + x, 0)`)
        let saved: Vec<(usize, Expr)> = args
            .iter()
            .enumerate()
            .filter(|(_, a)| matches!(a.kind, ExprKind::Lambda { .. }))
            .map(|(i, a)| (i, a.clone()))
            .collect();
        for round in 0..2 {
            let snap = self.snapshot();
            let mut rerun = false;
            for (a, p) in args.iter_mut().zip(sig.params.iter()) {
                if !matches!(a.kind, ExprKind::Lambda { .. }) {
                    continue;
                }
                let p_now = subst(p, &s);
                let Ty::Fn(ps, r) = p_now else {
                    self.err(Diagnostic::new("MARMOT-E113", a.span, format!("{name} does not take a function")));
                    continue;
                };
                // a result bound to `int` may still turn out to be a `number`: infer it
                let r = match p {
                    Ty::Fn(_, pr) if contains_var(pr) && self.resolve(&r) == Ty::Int => (**pr).clone(),
                    _ => *r,
                };
                // a sort comparison is a function value the runtime calls (V8's order of calls)
                self.next_lambda_value = name == "toSorted";
                let t = self.lambda(a, &ps, &r);
                if let Ty::Fn(_, got_r) = &t {
                    if contains_var(&r) {
                        self.widened.set(false);
                        self.unify(&r, got_r, &mut s);
                        rerun |= self.widened.get();
                    }
                }
            }
            if !rerun || round == 1 {
                break;
            }
            self.restore(snap);
            for (i, a) in &saved {
                args[*i] = a.clone();
            }
        }
        // a generic function of the program gets function values, and so does a sort
        if user || name == "toSorted" {
            for (a, p) in args.iter_mut().zip(sig.params.iter()) {
                if matches!(a.kind, ExprKind::Lambda { .. }) {
                    let pf = subst(p, &s);
                    if !contains_var(&pf) {
                        self.fn_value_of_checked(a, &pf);
                    }
                }
            }
        }
        // arguments checked as `int` where the type argument became `number`
        for (a, p) in args.iter_mut().zip(sig.params.iter()) {
            if matches!(a.kind, ExprKind::Lambda { .. }) {
                continue;
            }
            let pf = subst(p, &s);
            if !contains_var(&pf) && !self.sub(&a.ty, &pf) {
                let at = a.ty.clone();
                self.coerce(a, &at, &pf);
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
                    (Ty::Option(a), Ty::Option(b))
                    | (Ty::Null(a), Ty::Null(b))
                    | (Ty::Array(a), Ty::Array(b))
                    | (Ty::Table(a), Ty::Table(b)) => self.bind_from(a, b, s, d + 1),
                    (Ty::Option(a), Ty::Null(b)) | (Ty::Null(a), Ty::Option(b)) => self.bind_from(a, b, s, d + 1),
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
                    } else if self.resolve(&bound) == Ty::Int && self.resolve(t) == Ty::Float {
                        // `Math.max(n, 0.5)`, `reduce((a, x) => a + x, 0)` over number[]: one
                        // number type in TS; the `int` arguments are converted after inference
                        s[*i as usize] = Some(Ty::Float);
                        self.widened.set(true);
                        true
                    } else {
                        self.resolve(&bound) == Ty::Float && self.resolve(t) == Ty::Int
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
                    (Ty::Option(a), Ty::Option(b))
                    | (Ty::Null(a), Ty::Null(b))
                    | (Ty::Array(a), Ty::Array(b))
                    | (Ty::Table(a), Ty::Table(b)) => self.unify(a, b, s),
                    (Ty::Result(a1, b1), Ty::Result(a2, b2))
                    | (Ty::Map(a1, b1), Ty::Map(a2, b2))
                    | (Ty::Worker(a1, b1), Ty::Worker(a2, b2)) => self.unify(a1, a2, s) && self.unify(b1, b2, s),
                    (_, Ty::Unknown) => true,
                    (Ty::Option(_) | Ty::Null(_), Ty::Union(_)) | (Ty::Result(..), Ty::Union(_)) => {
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
            self.err(arity(span, "the arrow function", ps.len(), params.len()));
        }
        self.lambda_floors.push(self.scopes.len());
        self.lambda_values.push(std::mem::replace(&mut self.next_lambda_value, false));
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
                            format!("parameter type mismatch: the argument is {}", want.show()),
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
        let mut declared_ret = ret.clone().or_else(|| if contains_var(r) { None } else { Some(r.clone()) });
        // a block body that returns no value is a `void` function (TS infers `void`)
        if let (None, LambdaBody::Block(b)) = (&declared_ret, &*body) {
            if !returns_value(b) {
                declared_ret = Some(Ty::void());
            }
        }
        // a function that returns `void` may end with any expression (TS ignores its value)
        if let (Some(rt), LambdaBody::Expr(x)) = (&declared_ret, &*body) {
            if rt.is_void() && !matches!(&x.kind, ExprKind::StdCall { name, .. } if name == "#nil.undefined") {
                let xspan = x.span;
                let LambdaBody::Expr(x) = std::mem::replace(body, LambdaBody::Block(Vec::new())) else {
                    unreachable!()
                };
                *body = LambdaBody::Block(vec![Stmt { kind: StmtKind::Expr(*x), span: xspan }]);
            }
        }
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
                if !exits && declared_ret.as_ref().is_some_and(|t| t.is_void()) {
                    b.push(void_return(Span::new(span.end.saturating_sub(1), span.end)));
                } else if !exits {
                    self.err(missing_return(span, "the arrow function"));
                }
                match &declared_ret {
                    Some(rt) => rt.clone(),
                    None => widen(&Ty::union(rets)),
                }
            }
        };
        self.pop();
        self.lambda_floors.pop();
        self.lambda_values.pop();
        *ret = Some(out_ret.clone());
        Ty::fun(ptys, out_ret)
    }

    /// An arrow function used as a value (a closure). Its parameter types come from the
    /// expected function type or are written; they must be those types exactly (a closure is
    /// called with the values as they are). It captures the enclosing locals it reads.
    fn value_lambda(&mut self, e: &mut Expr, want: Option<&Ty>) -> Ty {
        let span = e.span;
        let want = want.map(|w| match self.resolve(w) {
            Ty::Option(x) | Ty::Null(x) => self.resolve(&x),
            other => other,
        });
        let ExprKind::Lambda { params, ret, .. } = &mut e.kind else { return Ty::Unknown };
        let (ps, r, given) = match want {
            Some(Ty::Fn(ps, r)) => {
                // `(x) => …` where `(x, i) => …` is expected: the rest are not read (TS too)
                for (k, p) in ps.iter().enumerate().skip(params.len()) {
                    params.push(LambdaParam { name: format!("#unused{k}"), ty: Some(p.clone()), span });
                }
                (ps, *r, true)
            }
            _ => {
                let mut ps = Vec::new();
                let mut missing = Vec::new();
                for p in params.iter() {
                    match &p.ty {
                        Some(t) => ps.push(t.clone()),
                        None => {
                            missing.push((p.name.clone(), p.span));
                            ps.push(Ty::Unknown);
                        }
                    }
                }
                for (n, at) in missing {
                    self.err(
                        Diagnostic::new("MARMOT-E211", at, format!("parameter `{n}` of this arrow function has no type"))
                            .ts("A missing parameter type is any.")
                            .hint("An arrow function used as a value needs the types of its parameters, unless the place it goes to has a function type.")
                            .fix(format!("({n}: int) => …")),
                    );
                }
                (ps, Ty::Var(0), false)
            }
        };
        let written_ret = ret.clone();
        // the body runs when the function is called, not where it is written
        let const_init = std::mem::replace(&mut self.in_const_init, false);
        self.next_lambda_value = true;
        let t = self.lambda(e, &ps, &r);
        self.in_const_init = const_init;
        let Ty::Fn(got_ps, got_r) = &t else { return Ty::Unknown };
        if given {
            for ((p, want_p), got) in params_of(e).iter().zip(ps.iter()).zip(got_ps.iter()) {
                if !(self.sub(want_p, got) && self.sub(got, want_p)) {
                    self.err(
                        Diagnostic::new(
                            "MARMOT-E201",
                            p.1,
                            format!("parameter `{}` is {} here, written {}", p.0, want_p.show(), got.show()),
                        )
                        .ts("A parameter may have a wider type than the caller passes.")
                        .hint("A function value takes exactly the parameter types of the function type it is used as.")
                        .fix(format!("({}: {}) => …", p.0, want_p.show())),
                    );
                }
            }
            if written_ret.is_some() && !(self.sub(got_r, &r) && self.sub(&r, got_r)) {
                self.err(Diagnostic::new(
                    "MARMOT-E201",
                    span,
                    format!("this arrow function returns {}, where {} is expected", got_r.show(), r.show()),
                ));
            }
        }
        let t = if given { Ty::fun(ps.clone(), r.clone()) } else { t };
        self.wrap_fn_value(e, t)
    }

    /// An arrow function argument of a generic function of the program, checked with the
    /// parameter type `want` (all known): made a function value of exactly that type.
    fn fn_value_of_checked(&mut self, e: &mut Expr, want: &Ty) {
        let Ty::Fn(ps, _) = self.resolve(want) else { return };
        let span = e.span;
        let ExprKind::Lambda { params, .. } = &mut e.kind else { return };
        for (k, p) in ps.iter().enumerate().skip(params.len()) {
            params.push(LambdaParam { name: format!("#unused{k}"), ty: Some(p.clone()), span });
        }
        for (p, want_p) in params.iter().zip(ps.iter()) {
            let got = p.ty.clone().unwrap_or(Ty::Unknown);
            if !(self.sub(want_p, &got) && self.sub(&got, want_p)) {
                self.err(
                    Diagnostic::new(
                        "MARMOT-E201",
                        p.span,
                        format!("parameter `{}` is {} here, written {}", p.name, want_p.show(), got.show()),
                    )
                    .ts("A parameter may have a wider type than the caller passes.")
                    .hint("A function value takes exactly the parameter types of the function type it is used as.")
                    .fix(format!("({}: {}) => …", p.name, want_p.show())),
                );
            }
        }
        self.wrap_fn_value(e, want.clone());
    }

    /// A function argument of a standard function that is not written as an arrow function
    /// (`xs.map(f)`, `xs.map(o.f)`): `(a0, a1) => f(a0)`, so it runs in place like one.
    fn eta_expand(&mut self, a: &mut Expr, n: usize, name: &str) {
        let span = a.span;
        let (call, k) = match &a.kind {
            ExprKind::Var(f) if self.lookup(f).is_none() && self.fns.contains_key(f) => {
                let Some(sig) = self.fns.get(f) else { return };
                if !sig.tparams.is_empty() || self.is_method(f) || f.ends_with(".new") {
                    return; // refused as a value (E116)
                }
                (ExprKind::Call { name: f.clone(), args: Vec::new(), targs: Vec::new() }, sig.params.len())
            }
            _ => {
                let tt = self.trial_type(a);
                let Ty::Fn(ps, _) = self.resolve(&tt) else { return };
                if !is_path(a) {
                    self.err(
                        Diagnostic::new("MARMOT-E113", span, format!("store this function value in a const before passing it to {name}"))
                            .ts("The expression is evaluated once, before the call.")
                            .hint("Here a function argument runs in place, so the expression would be evaluated for each element.")
                            .fix("const f = ...;  xs.map(f)"),
                    );
                    return;
                }
                (ExprKind::Apply { callee: Box::new(a.clone()), args: Vec::new() }, ps.len())
            }
        };
        if k > n {
            self.err(arity(span, &format!("the function given to {name}"), n, k));
            return;
        }
        let params: Vec<LambdaParam> = (0..n).map(|i| LambdaParam { name: format!("#e{i}"), ty: None, span }).collect();
        let fwd: Vec<Expr> = params.iter().take(k).map(|p| Expr::new(ExprKind::Var(p.name.clone()), span)).collect();
        let call = match call {
            ExprKind::Call { name, targs, .. } => ExprKind::Call { name, args: fwd, targs },
            ExprKind::Apply { callee, .. } => ExprKind::Apply { callee, args: fwd },
            other => other,
        };
        a.kind = ExprKind::Lambda { params, ret: None, body: LambdaBody::Expr(Box::new(Expr::new(call, span))) };
    }

    /// Makes the checked arrow function `e` (of type `t`) a function value: it captures the
    /// enclosing locals it reads, by value.
    fn wrap_fn_value(&mut self, e: &mut Expr, t: Ty) -> Ty {
        let span = e.span;
        // the enclosing locals it reads
        let mut captures = Vec::new();
        for n in crate::closures::free_vars(e) {
            let Some(v) = self.lookup(&n) else { continue };
            if v.kind == VarKind::Global {
                continue;
            }
            if matches!(v.ty, Ty::Cap(_)) {
                self.err(
                    Diagnostic::new("MARMOT-E301", span, format!("a function value cannot capture the capability `{n}`"))
                        .ts("A closure may use any variable around it.")
                        .hint("Capabilities are passed as parameters, so the signature shows the side effects: take it as a parameter of the function type.")
                        .fix(format!("({n}: {}, …) => …", v.ty.show())),
                );
                continue;
            }
            captures.push((n, v.ty.clone()));
        }
        e.ty = t.clone();
        let lambda = std::mem::replace(e, Expr::new(ExprKind::Bool(false), span));
        *e = Expr {
            kind: ExprKind::FnValue { lambda: Box::new(lambda), captures, self_name: None },
            span,
            ty: t.clone(),
        };
        t
    }

    /// A top-level function used as a value: `(a0, …) => f(a0, …)`.
    fn fn_as_value(&mut self, e: &mut Expr, want: Option<&Ty>) -> Ty {
        let span = e.span;
        let ExprKind::Var(name) = &e.kind else { return Ty::Unknown };
        let name = name.clone();
        let Some(sig) = self.fns.get(&name).cloned() else { return Ty::Unknown };
        if !sig.tparams.is_empty() || self.is_method(&name) || name.ends_with(".new") {
            let shown = local_name(&name);
            self.err(
                Diagnostic::new(
                    "MARMOT-E116",
                    span,
                    format!("the generic function `{shown}` cannot be used as a value"),
                )
                .ts("A generic function value keeps its type parameters.")
                .hint("Wrap it in an arrow function with the types it is used with.")
                .fix(format!("(x: int) => {shown}(x)")),
            );
            return Ty::Unknown;
        }
        let params: Vec<LambdaParam> = sig
            .params
            .iter()
            .enumerate()
            .map(|(i, t)| LambdaParam { name: format!("#a{i}"), ty: Some(t.clone()), span })
            .collect();
        let args = params.iter().map(|p| Expr::new(ExprKind::Var(p.name.clone()), span)).collect();
        let call = Expr::new(ExprKind::Call { name, args, targs: Vec::new() }, span);
        e.kind = ExprKind::Lambda { params, ret: Some(sig.ret.clone()), body: LambdaBody::Expr(Box::new(call)) };
        self.value_lambda(e, want)
    }

    /// `f(args)` on a function value.
    fn apply_fn(&mut self, e: &mut Expr) -> Ty {
        let span = e.span;
        let ExprKind::Apply { callee, args } = &mut e.kind else { return Ty::Unknown };
        let ct = self.infer(callee, None);
        match self.resolve(&ct) {
            Ty::Fn(ps, r) => {
                if ps.len() != args.len() {
                    self.err(arity(span, "the function value", ps.len(), args.len()));
                }
                for (a, p) in args.iter_mut().zip(ps.iter()) {
                    if matches!(p, Ty::Cap(_)) {
                        if let ExprKind::Var(_) = a.kind {
                            self.allowed_cap = Some(a.span);
                        }
                    }
                    self.expect(a, p);
                    self.allowed_cap = None;
                }
                for a in args.iter_mut().skip(ps.len()) {
                    self.infer(a, None);
                }
                *r
            }
            Ty::Option(_) | Ty::Null(_) => {
                for a in args.iter_mut() {
                    self.infer(a, None);
                }
                self.err(
                    Diagnostic::new("MARMOT-E206", callee.span, "this function may be undefined")
                        .ts("Calling undefined throws a TypeError.")
                        .hint("Check it first; f?.() does not exist in marmot.")
                        .fix("if (f !== undefined) { f(x); }"),
                );
                Ty::Unknown
            }
            Ty::Unknown => {
                for a in args.iter_mut() {
                    self.infer(a, None);
                }
                Ty::Unknown
            }
            other => {
                for a in args.iter_mut() {
                    self.infer(a, None);
                }
                self.err(Diagnostic::new("MARMOT-E113", callee.span, format!("{} is not a function", other.show())));
                Ty::Unknown
            }
        }
    }

    /// After `const name = (…) => …` whose body names itself: the closure calls itself
    /// directly (not a capture), and that recursion must end like a function's (E405).
    fn self_closure(&mut self, name: &str, value: &mut Expr) {
        let ExprKind::FnValue { lambda, captures, self_name } = &mut value.kind else { return };
        let before = captures.len();
        captures.retain(|(n, _)| n != name);
        if captures.len() == before {
            return;
        }
        *self_name = Some(name.to_string());
        let ExprKind::Lambda { params, ret, body } = &lambda.kind else { return };
        let mut fbody = match body {
            LambdaBody::Block(b) => b.clone(),
            LambdaBody::Expr(x) => vec![Stmt { kind: StmtKind::Return((**x).clone()), span: x.span }],
        };
        crate::closures::calls_to_self(&mut fbody, name, name);
        let def = FnDef {
            name: name.to_string(),
            tparams: Vec::new(),
            exported: false,
            params: params
                .iter()
                .map(|p| Param { name: p.name.clone(), ty: p.ty.clone().unwrap_or(Ty::Unknown), span: p.span })
                .collect(),
            ret: ret.clone().unwrap_or(Ty::Unknown),
            body: fbody,
            external: false,
            span: lambda.span,
        };
        for d in crate::decreases::check(&def, name) {
            self.err(d);
        }
    }

    /// `db.findBy(t, "field", value)`: a literal name of a primitive field of the row type, and a
    /// value of that field's type.
    fn check_find_by(&mut self, table: &Expr, field: &Expr, value: &Expr) {
        let Ty::Table(row) = self.resolve(&table.ty) else { return };
        let ExprKind::Str(name) = &field.kind else {
            self.err(
                Diagnostic::new("MARMOT-E201", field.span, "the field name of findBy must be a string literal")
                    .hint("The checker verifies that the row type has the field and that the value has its type.")
                    .fix("db.findBy(todos, \"done\", false)"),
            );
            return;
        };
        let Ty::Record(fs) = self.resolve(&row) else { return };
        let Some((_, ft)) = fs.iter().find(|(n, _)| n == name) else {
            self.err(Diagnostic::new("MARMOT-E205", field.span, format!("{} has no field `{name}`", row.show())));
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
                    format!("findBy works only on fields of primitive types (`{name}`: {})", ft.show()),
                )
                .hint("Search by int, float, boolean or string fields, and filter the rest with filter."),
            );
            return;
        }
        let want = if matches!(ft, Ty::StrLit(_) | Ty::Union(_)) { Ty::Str } else { ft.clone() };
        if !self.sub(&value.ty, &want) {
            self.err(Diagnostic::new(
                "MARMOT-E201",
                value.span,
                format!("`{name}` is {}, but the value is {}", ft.show(), value.ty.show()),
            ));
        }
    }

    /// `http.match(req, method, "/todos/:id")`: `Option<{ id: string }>`, one field per `:name`
    /// of the pattern, which must be a string literal.
    fn route_type(&mut self, args: &[Expr], span: Span) -> Ty {
        let Some(ExprKind::Str(pattern)) = args.get(2).map(|a| &a.kind) else {
            self.err(
                Diagnostic::new("MARMOT-E201", span, "the pattern of http.match must be a string literal")
                    .hint("The `:name` segments of the pattern become the fields of the result record.")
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
                        format!("`:{n}` in the http.match pattern is empty or appears twice"),
                    ));
                    continue;
                }
                names.push(n.to_string());
            }
        }
        names.sort();
        Ty::opt(Ty::Record(names.into_iter().map(|n| (n, Ty::Str)).collect()))
    }

    /// The `#class` values of the error class type `class` and the classes below it.
    fn class_labels(&self, class: &Ty) -> Vec<String> {
        let r = self.resolve(class);
        let mut out: Vec<String> = self
            .variants(&r)
            .iter()
            .filter_map(|v| match v {
                Ty::Record(fs) => fs.iter().find(|(n, _)| n == crate::errors::CLASS_FIELD).and_then(|(_, t)| match t {
                    Ty::StrLit(s) => Some(s.clone()),
                    _ => None,
                }),
                _ => None,
            })
            .collect();
        out.sort();
        out
    }

    /// `x instanceof C`: `x` is an error and `C` an error class.
    fn instance_of(&mut self, x: &mut Expr, class: &Ty, span: Span) -> Ty {
        let t = self.infer(x, None);
        self.validate_ty(class, span, false);
        if self.class_labels(class).is_empty() {
            self.err(
                Diagnostic::new("MARMOT-E114", span, format!("instanceof takes an error class (got {})", class.show()))
                    .ts("Checks the class of a value at run time.")
                    .hint("Values other than errors have known types; split a union by its kind field.")
                    .fix("if (shape.kind === \"circle\") { ... }"),
            );
        } else if t != Ty::Unknown && !self.sub(&t, &crate::errors::error_ty()) {
            self.err(
                Diagnostic::new("MARMOT-E114", x.span, format!("instanceof works only on errors (got {})", t.show()))
                    .hint("Values other than errors have known types; split a union by its kind field.")
                    .fix("if (shape.kind === \"circle\") { ... }"),
            );
        }
        Ty::Bool
    }

    /// Does `t` reach the type `me` inside a function type (`in_fn`: already inside one)?
    fn fn_reaches(&self, t: &Ty, me: &str, seen: &mut BTreeSet<String>, in_fn: bool) -> bool {
        match t {
            Ty::Named(n) | Ty::App(n, _) => {
                if n == me && in_fn {
                    return true;
                }
                let key = format!("{}{}", t.show(), in_fn);
                if !seen.insert(key) {
                    return false;
                }
                if let Ty::App(_, xs) = t {
                    if xs.iter().any(|x| self.fn_reaches(x, me, seen, in_fn)) {
                        return true;
                    }
                }
                match self.resolve(t) {
                    Ty::Named(_) | Ty::App(..) | Ty::Unknown => false,
                    body => self.fn_reaches(&body, me, seen, in_fn),
                }
            }
            Ty::Fn(ps, r) => ps.iter().chain(std::iter::once(&**r)).any(|x| self.fn_reaches(x, me, seen, true)),
            Ty::Array(x) | Ty::Option(x) | Ty::Null(x) | Ty::Table(x) => self.fn_reaches(x, me, seen, in_fn),
            Ty::Map(a, b) | Ty::Result(a, b) | Ty::Worker(a, b) => {
                self.fn_reaches(a, me, seen, in_fn) || self.fn_reaches(b, me, seen, in_fn)
            }
            Ty::Record(fs) => fs.iter().any(|(_, x)| self.fn_reaches(x, me, seen, in_fn)),
            Ty::Union(xs) => xs.iter().any(|x| self.fn_reaches(x, me, seen, in_fn)),
            _ => false,
        }
    }

    /// Does a value of type `t` hold a function value?
    fn holds_fn(&self, t: &Ty, seen: &mut BTreeSet<String>) -> bool {
        match t {
            Ty::Fn(..) => true,
            Ty::Array(x) | Ty::Option(x) | Ty::Null(x) | Ty::Table(x) => self.holds_fn(x, seen),
            Ty::Map(a, b) | Ty::Result(a, b) => self.holds_fn(a, seen) || self.holds_fn(b, seen),
            Ty::Record(fs) => fs.iter().any(|(_, x)| self.holds_fn(x, seen)),
            Ty::Union(xs) => xs.iter().any(|x| self.holds_fn(x, seen)),
            Ty::Named(_) | Ty::App(..) => {
                if !seen.insert(t.show()) {
                    return false;
                }
                match self.resolve(t) {
                    Ty::Named(_) | Ty::App(..) => false,
                    body => self.holds_fn(&body, seen),
                }
            }
            _ => false,
        }
    }

    /// A type `json.decode` can read: data only, with no type parameter left.
    fn plain_data(&self, t: &Ty, seen: &mut Vec<String>) -> bool {
        match t {
            Ty::Int | Ty::Float | Ty::Decimal | Ty::Bool | Ty::Str | Ty::StrLit(_) => true,
            Ty::Array(x) | Ty::Option(x) | Ty::Null(x) => self.plain_data(x, seen),
            // a Map with number keys or a Set has no JSON object form
            Ty::Map(a, b) if self.resolve(a) == Ty::Float || **b == Ty::Never => false,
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
                        Diagnostic::new("MARMOT-E201", span, format!("{name} takes int or float (got {})", t.show()))
                            .hint("The arguments are all int or all float. Convert with toFloat(n) to mix them."),
                    );
                }
            }
            "json.encode" => {
                if args.first().is_some_and(|a| self.holds_fn(&a.ty, &mut BTreeSet::new())) {
                    self.err(
                        Diagnostic::new("MARMOT-E201", span, format!("{name} cannot take a function value"))
                            .ts("JSON.stringify leaves functions out.")
                            .hint("Encode only the data fields.")
                            .fix("json.encode({ name: x.name })"),
                    );
                }
                if args.first().is_some_and(|a| contains_param(&a.ty)) {
                    self.err(
                        Diagnostic::new(
                            "MARMOT-E201",
                            span,
                            format!("{name} cannot take a value whose type contains a type parameter (T)"),
                        )
                        .hint(
                            "JSON and database boundaries need concrete types. Call it outside generic functions, with a value of a concrete type.",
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
                            format!("json.decode cannot read {}", want.show()),
                        )
                        .hint("The target type must be a concrete data type (numbers, strings, booleans, decimal, arrays, Map, records, unions). Not type parameters, functions, capabilities, regular expressions, tables or classes (make class values with new).")
                        .fix("json.decode<{ title: string }>(text)"),
                    );
                }
            }
            "dec.lit" => {
                let ok = matches!(args.first().map(|a| &a.kind), Some(ExprKind::Str(s)) if is_decimal_text(s));
                if !ok {
                    self.err(
                        Diagnostic::new("MARMOT-E213", span, "dec.lit takes a decimal literal string")
                            .hint("Convert text received at run time with dec.parse(s) (Option<decimal>).")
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
                            "the row type of table cannot contain a type parameter (T)",
                        ));
                    }
                    let ok = matches!(self.expand(row), Ty::Record(ref fs) if fs.iter().any(|(n, ft)| n == "id" && *ft == Ty::Str));
                    if !ok {
                        self.err(
                            Diagnostic::new(
                                "MARMOT-E201",
                                span,
                                format!("the row type of Table needs an id: string field (got {})", row.show()),
                            )
                            .fix("type Note = { id: string; ... };  const notes: Table<Note> = table(\"notes\");"),
                        );
                    }
                }
                if !matches!(args.first().map(|a| &a.kind), Some(ExprKind::Str(_))) {
                    self.err(
                        Diagnostic::new("MARMOT-E213", span, "the table name must be a string literal")
                            .fix("table(\"notes\")"),
                    );
                }
            }
            "http.match" => {
                for a in args.iter().skip(1) {
                    if !matches!(a.kind, ExprKind::Str(_)) {
                        self.err(
                            Diagnostic::new(
                                "MARMOT-E213",
                                a.span,
                                "the method and path of http.match must be string literals",
                            )
                            .fix("http.match(req, \"GET\", \"/v1/notes/:id\")"),
                        );
                    }
                }
            }
            "equals" => {
                if let Some(a) = args.first() {
                    if matches!(self.resolve(&a.ty), Ty::Fn(..) | Ty::Regex | Ty::Table(_) | Ty::Worker(..)) {
                        self.err(Diagnostic::new("MARMOT-E201", span, "equals compares only data values"));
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

/// (name, span) of each parameter of a lambda.
fn params_of(e: &Expr) -> Vec<(String, Span)> {
    let lam = match &e.kind {
        ExprKind::FnValue { lambda, .. } => lambda,
        _ => e,
    };
    match &lam.kind {
        ExprKind::Lambda { params, .. } => params.iter().map(|p| (p.name.clone(), p.span)).collect(),
        _ => Vec::new(),
    }
}

fn kind_name(k: VarKind) -> &'static str {
    match k {
        VarKind::Const => "const",
        VarKind::Let => "let",
        VarKind::Param => "parameter",
        VarKind::Loop => "loop variable",
        VarKind::Global => "module-level const",
    }
}

fn unknown_name(span: Span, name: &str) -> Diagnostic {
    let hint = match name {
        "Set" => "Instead of a Set use a Map<string, boolean> or includes on an array.",
        "Exit" | "Cli" => "Exit and Cli are types. Build values with record literals.",
        _ => "This name is not declared. The standard functions are listed in docs/marmot-rules.md section 4.",
    };
    Diagnostic::new("MARMOT-E200", span, format!("unknown name: {name}")).hint(hint)
}

/// A variable or a field of one (`f`, `o.f`, `o.a.f`): reading it twice gives the same value.
fn is_path(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Var(_) => true,
        ExprKind::Field(x, _) => is_path(x),
        _ => false,
    }
}

fn arity(span: Span, name: &str, want: usize, got: usize) -> Diagnostic {
    Diagnostic::new("MARMOT-E212", span, format!("{name} expects {want} arguments, got {got}"))
}

fn cannot_infer(span: Span) -> Diagnostic {
    Diagnostic::new("MARMOT-E211", span, "cannot infer the type")
        .ts("Infers the type of an empty array, an empty Map or none() from later uses.")
        .hint("Write the type on the variable.")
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
    Diagnostic::new("MARMOT-E203", span, format!("{op} cannot be used on decimal"))
        .ts("Uses the number operators (0.1 + 0.2 errors in money calculations).")
        .hint("Compute with dec.add, dec.sub, dec.mul and dec.cmp. There is no division.")
        .fix(fix)
}

fn str_index(span: Span) -> Diagnostic {
    Diagnostic::new("MARMOT-E107", span, "string indexing s[i] does not exist")
        .ts("s[i] is one UTF-16 unit.")
        .hint("Use s.at(i) (Option<string>) or s.charAt(i), named as in TS. The list of characters (code points) is str.chars(s).")
        .fix("s.at(0)")
}

fn regex_pos(span: Span) -> Diagnostic {
    Diagnostic::new("MARMOT-E115", span, "regular expressions may only be used as re.test(s) or s.split(re)")
        .hint("Do not store regular expressions in variables or pass them to other functions.")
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
    Diagnostic::new("MARMOT-E301", span, format!("a capability value cannot be {what}"))
        .ts("Dependencies are stored in objects or globals and used anywhere.")
        .hint("Take capabilities as parameters, and only call their methods or pass them on as capability parameters of other functions, so the signature shows every side effect.")
        .fix("function save(db: Db, note: Note): Result<Note, DbError> { return db.insert(notes, note); }")
}

/// The body of a `forEach` callback as a loop body: each `return` becomes `continue` (a
/// returned call is still made). `false` when a `return` is inside a loop of the body, where
/// `continue` would mean that loop.
fn returns_to_continue(b: &mut Block, in_loop: bool) -> bool {
    let mut i = 0;
    while i < b.len() {
        let span = b[i].span;
        let ok = match &mut b[i].kind {
            StmtKind::Return(v) => {
                if in_loop {
                    return false;
                }
                let call = matches!(
                    v.kind,
                    ExprKind::Call { .. } | ExprKind::Method { .. } | ExprKind::StdCall { .. } | ExprKind::Apply { .. }
                ) && !matches!(&v.kind, ExprKind::StdCall { name, .. } if name == "#nil.undefined");
                if call {
                    let v = v.clone();
                    b[i].kind = StmtKind::Expr(v);
                    b.insert(i + 1, Stmt { kind: StmtKind::Continue, span });
                    i += 1;
                } else {
                    b[i].kind = StmtKind::Continue;
                }
                true
            }
            StmtKind::If { then, els, .. } => {
                returns_to_continue(then, in_loop) && els.as_mut().is_none_or(|e| returns_to_continue(e, in_loop))
            }
            StmtKind::Switch { cases, default, .. } => {
                // `continue` inside a `switch` continues the loop around it, as TS does
                cases.iter_mut().all(|c| returns_to_continue(&mut c.body, in_loop))
                    && default.as_mut().is_none_or(|d| returns_to_continue(d, in_loop))
            }
            StmtKind::ForOf { body, .. } | StmtKind::ForRange { body, .. } | StmtKind::While { body, .. } => {
                returns_to_continue(body, true)
            }
            StmtKind::Try { body, catch, finally } => {
                returns_to_continue(body, in_loop)
                    && catch.as_mut().is_none_or(|c| returns_to_continue(&mut c.body, in_loop))
                    && finally.as_mut().is_none_or(|f| returns_to_continue(f, in_loop))
            }
            _ => true,
        };
        if !ok {
            return false;
        }
        i += 1;
    }
    true
}

/// A `break` in `b` that leaves it (not inside a loop or `switch` of its own).
fn inner_break(b: &[Stmt]) -> bool {
    b.iter().any(|s| match &s.kind {
        StmtKind::Break => true,
        StmtKind::If { then, els, .. } => inner_break(then) || els.as_ref().is_some_and(|e| inner_break(e)),
        StmtKind::Try { body, catch, finally } => {
            inner_break(body)
                || catch.as_ref().is_some_and(|c| inner_break(&c.body))
                || finally.as_ref().is_some_and(|f| inner_break(f))
        }
        _ => false,
    })
}

fn mid_break(span: Span) -> Diagnostic {
    Diagnostic::new("MARMOT-E208", span, "a `break` before the end of a case in a switch on a number")
        .hint("End the case there with an if / else instead of an early break.")
        .fix("if (cond) { … } else { … }")
}

/// `return undefined;` (the end of a `void` function).
fn void_return(span: Span) -> Stmt {
    let value = Expr {
        kind: ExprKind::StdCall { name: "#nil.undefined".into(), args: Vec::new(), targs: Vec::new() },
        span,
        ty: Ty::void(),
    };
    Stmt { kind: StmtKind::Return(value), span }
}

/// Whether a `return` in `b` (not in a nested arrow function) gives a value other than
/// `undefined`.
fn returns_value(b: &[Stmt]) -> bool {
    let mut found = false;
    crate::closures::for_each_stmt(b, &mut |s| {
        if let StmtKind::Return(e) = &s.kind {
            if !matches!(&e.kind, ExprKind::StdCall { name, .. } if name == "#nil.undefined") {
                found = true;
            }
        }
    });
    found
}

fn missing_return(span: Span, name: &str) -> Diagnostic {
    Diagnostic::new("MARMOT-E404", span, format!("not all code paths of {name} return a value"))
        .ts("Running off the end returns undefined.")
        .hint("Return a value on every path. A switch that handles every case does not run off the end.")
        .fix("return ...;")
}

/// Names assigned anywhere inside a block (for loop-bound checks).
/// Calls `f` on each direct sub-expression of `e` (not inside block-bodied arrow functions).
pub fn for_each_child(e: &mut Expr, f: &mut dyn FnMut(&mut Expr)) {
    match &mut e.kind {
        ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Str(_) | ExprKind::Bool(_) | ExprKind::Regex { .. } => {}
        ExprKind::Var(_) => {}
        ExprKind::Template { exprs, .. } => exprs.iter_mut().for_each(f),
        ExprKind::Field(x, _) | ExprKind::Unary(_, x) => f(x),
        ExprKind::Index(a, b) | ExprKind::Binary(_, a, b) => {
            f(a);
            f(b);
        }
        ExprKind::Call { args, .. } | ExprKind::StdCall { args, .. } => args.iter_mut().for_each(f),
        ExprKind::Method { recv, args, .. } => {
            f(recv);
            args.iter_mut().for_each(f);
        }
        ExprKind::Record(fs) => {
            for x in fs {
                match x {
                    RecField::Field(_, v) | RecField::Spread(v) => f(v),
                }
            }
        }
        ExprKind::Array(xs) => {
            for x in xs {
                match x {
                    ArrElem::Item(v) | ArrElem::Spread(v) => f(v),
                }
            }
        }
        ExprKind::Cond(a, b, c) => {
            f(a);
            f(b);
            f(c);
        }
        ExprKind::Lambda { body, .. } => {
            if let LambdaBody::Expr(x) = body {
                f(x);
            }
        }
        ExprKind::Apply { callee, args } => {
            f(callee);
            args.iter_mut().for_each(f);
        }
        ExprKind::FnValue { lambda, .. } => f(lambda),
        ExprKind::Closure { captures, .. } => captures.iter_mut().for_each(f),
    }
}

/// Writes the types `widened` (by statement span) on the `let`/`const` statements of `b`,
/// arrow function bodies included.
fn annotate_lets(b: &mut Block, widened: &[(Span, Ty)]) {
    fn expr(e: &mut Expr, w: &[(Span, Ty)]) {
        for_each_child(e, &mut |x| expr(x, w));
        if let ExprKind::Lambda { body: LambdaBody::Block(b), .. } = &mut e.kind {
            annotate_lets(b, w);
        }
    }
    for s in b.iter_mut() {
        match &mut s.kind {
            StmtKind::Let { ty, value, .. } => {
                if let Some((_, t)) = widened.iter().find(|(at, _)| *at == s.span) {
                    *ty = Some(t.clone());
                }
                expr(value, widened);
            }
            StmtKind::Assign { value, .. }
            | StmtKind::Return(value)
            | StmtKind::Expr(value)
            | StmtKind::Throw(value) => expr(value, widened),
            StmtKind::Try { body, catch, finally } => {
                annotate_lets(body, widened);
                if let Some(c) = catch {
                    annotate_lets(&mut c.body, widened);
                }
                if let Some(f) = finally {
                    annotate_lets(f, widened);
                }
            }
            StmtKind::If { then, els, .. } => {
                annotate_lets(then, widened);
                if let Some(e) = els {
                    annotate_lets(e, widened);
                }
            }
            StmtKind::Switch { cases, default, .. } => {
                for c in cases {
                    annotate_lets(&mut c.body, widened);
                }
                if let Some(d) = default {
                    annotate_lets(d, widened);
                }
            }
            StmtKind::ForOf { body, iter, .. } => {
                expr(iter, widened);
                annotate_lets(body, widened);
            }
            StmtKind::ForRange { body, .. } | StmtKind::While { body, .. } => annotate_lets(body, widened),
            StmtKind::Break | StmtKind::Continue => {}
        }
    }
}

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
                StmtKind::ForOf { body, .. } | StmtKind::ForRange { body, .. } | StmtKind::While { body, .. } => {
                    walk(body, out)
                }
                StmtKind::Try { body, catch, finally } => {
                    walk(body, out);
                    if let Some(c) = catch {
                        walk(&c.body, out);
                    }
                    if let Some(f) = finally {
                        walk(f, out);
                    }
                }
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
        ExprKind::Apply { callee, args } => {
            free_vars(callee, out);
            args.iter().for_each(|a| free_vars(a, out));
        }
        ExprKind::FnValue { captures, .. } => out.extend(captures.iter().map(|(n, _)| n.clone())),
        ExprKind::Closure { captures, .. } => captures.iter().for_each(|a| free_vars(a, out)),
        _ => {}
    }
}

/// An exact edit for a TS string method marmot does not have: `s.substr(a, n)` with
/// non-negative literals is `s.slice(a, a + n)`; `s.charCodeAt(i)` is `s.codePointAt(i)` (an
/// `Option<int>`: none instead of NaN, the whole code point of a surrogate pair).
fn missing_method_edit(recv_ty: &Ty, name: &str, span: Span, recv: Span, args: &[Expr]) -> Option<Edit> {
    if !matches!(recv_ty, Ty::Str | Ty::StrLit(_)) {
        return None;
    }
    let lit = |e: &Expr| match e.kind {
        ExprKind::Int(k) if k >= 0 => Some(k),
        _ => None,
    };
    match (name, args) {
        ("substr", [a]) => lit(a).map(|a| Edit::new(span).s(recv).t(format!(".slice({a})"))),
        ("substr", [a, n]) => {
            let (a, n) = (lit(a)?, lit(n)?);
            Some(Edit::new(span).s(recv).t(format!(".slice({a}, {})", a.checked_add(n)?)))
        }
        ("charCodeAt", [i]) => Some(Edit::new(span).s(recv).t(".codePointAt(").s(i.span).t(")").changing_ts(
            "it gives an Option<int>: none instead of NaN past the end, and the whole code point of a surrogate pair",
        )),
        _ => None,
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
