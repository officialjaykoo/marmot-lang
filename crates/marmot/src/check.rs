//! Verification on Marmot IR: names and types, Option/Result opening, exhaustive switch, immutability.
//! Fills `Expr::ty`, final `let` types and lambda parameter types for the backend.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::diag::{Diagnostic, Edit, Span};
use crate::ir::*;
use crate::program::{NameKind, Program};
use crate::std::{self as stdlib, Sig};
use crate::syntax::FORBIDDEN_GLOBALS;

mod bits;
mod call_checks;
mod calls;
mod expressions;
mod helpers;
mod index;
mod json_out;
mod lambdas;
mod narrowing;
mod operators;
mod program;
mod shapes;
mod statements;
mod text;
mod typed;
mod types;
mod workers;

pub use helpers::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VarKind {
    Const,
    Let,
    Param,
    Loop,
    Global,
}

#[derive(Clone, Debug)]
pub(crate) struct VarInfo {
    ty: Ty,
    kind: VarKind,
    /// The `let`/`const` statement of a local declared without a type: an `int` in it may
    /// become a `number` (float) when a float is stored later (`let s = 0; s += 0.5;`).
    origin: Option<Span>,
    /// Paths below this name known not to be `null`/`undefined` (`[]` is the name itself):
    /// reading one reads the value inside (`if (x !== null) x.a`).
    some: Vec<Vec<String>>,
    /// The checked object or array literal a `const` was initialised with (the key order
    /// `JSON.stringify` writes, `json_out.rs`); valid while the name is never changed.
    lit: Option<Box<Expr>>,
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
    /// The module of the built-in `tensor` functions (they build tensors from records).
    tensor_mod: Option<usize>,
    local_fns: HashSet<String>,
    /// The features the program's packages provide (`Program::features`).
    features: BTreeSet<String>,
    /// Features whose packages the program really uses (`Program::used_features`).
    used: BTreeSet<String>,
    /// (module, feature) pairs already reported as missing (E305): once per file.
    gated: BTreeSet<(usize, String)>,
    /// Spans of `new Worker(…)`: an edge to the module's `onmessage` that is not a call, so a
    /// handler that starts its own worker is not a self-call `decreases` can check (E401).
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
    /// Facts `f >= 0` from the counted loops around the expression being checked (`index.rs`).
    range_facts: Vec<crate::linear::Lin<String>>,
    /// Names the function being checked changes anywhere (`index::changed_names`).
    changed_in_fn: BTreeSet<String>,
    /// `fn\0name` of Option/Result variables whose status field was already refused (`.ok`):
    /// later `.value` / `.error` reads of them add no second error.
    kind_refused: BTreeSet<String>,
    /// `range_facts.len()` when each open scope started (a scope's facts end with it).
    fact_marks: Vec<usize>,
    /// Set by `a ?? b` when `a` can never be missing: the expression becomes `a`.
    or_is_left: bool,
    /// Facts an `if` leaves for the rest of its block (`if (xs.length === 0) return …;`).
    after_facts: Vec<crate::linear::Lin<String>>,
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
        // a tensor dimension stays what it is
        Ty::StrLit(_) if t.is_dim() => t.clone(),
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
        Ty::WorkerScope(x) => Ty::WorkerScope(Box::new(subst_params(x, names, args))),
        Ty::Worker(a, b) => Ty::Worker(Box::new(subst_params(a, names, args)), Box::new(subst_params(b, names, args))),
        Ty::Coll(k, a, b) => {
            Ty::Coll(*k, Box::new(subst_params(a, names, args)), Box::new(subst_params(b, names, args)))
        }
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
        Ty::Array(x) | Ty::Option(x) | Ty::Null(x) | Ty::Table(x) | Ty::WorkerScope(x) => contains_param(x),
        Ty::Worker(a, b) | Ty::Coll(_, a, b) => contains_param(a) || contains_param(b),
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
        Ty::Array(x) | Ty::Option(x) | Ty::Null(x) | Ty::Table(x) | Ty::WorkerScope(x) => contains_var(x),
        Ty::Worker(a, b) | Ty::Coll(_, a, b) => contains_var(a) || contains_var(b),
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
        Ty::Array(x) | Ty::Option(x) | Ty::Null(x) | Ty::Table(x) | Ty::WorkerScope(x) => contains_cap(x),
        Ty::Worker(a, b) | Ty::Coll(_, a, b) => contains_cap(a) || contains_cap(b),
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
        Ty::WorkerScope(x) => Ty::WorkerScope(Box::new(subst(x, s))),
        Ty::Worker(a, b) => Ty::Worker(Box::new(subst(a, s)), Box::new(subst(b, s))),
        Ty::Coll(k, a, b) => Ty::Coll(*k, Box::new(subst(a, s)), Box::new(subst(b, s))),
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
            tensor_mod: None,
            local_fns: HashSet::new(),
            features: BTreeSet::new(),
            used: BTreeSet::new(),
            gated: BTreeSet::new(),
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
            range_facts: Vec::new(),
            changed_in_fn: BTreeSet::new(),
            kind_refused: BTreeSet::new(),
            fact_marks: Vec::new(),
            or_is_left: false,
            after_facts: Vec::new(),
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
        if self.tensor_check(e, t, want) {
            return true;
        }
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
}

impl Default for Checker {
    fn default() -> Self {
        Self::new()
    }
}
