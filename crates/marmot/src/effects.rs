//! Effects: what each function does to the outside world, inferred by the compiler, and the
//! package permissions of `marmot.json` that bound it (MARMOT-E304).
//!
//! Inference follows Koka (Leijen, "Koka: Programming with Row-Polymorphic Effect Types",
//! 2014) without annotations: a function's effect is what its body does plus the effects of
//! what it calls, to a fixed point over the call graph. A function-typed parameter is an
//! effect variable: calling it adds "whatever the caller passes", filled in at each call site
//! with the effects of the arrow function or function given there (effect polymorphism, so a
//! higher-order function such as `each(xs, f)` takes the effects of its `f`). A function value
//! the analysis cannot follow (taken out of a record, an array, a returned closure) may be any
//! function value of that many parameters in the program: the program is closed (every file
//! and package is compiled together), so their joined effects bound it.
//!
//! Effects are reached only through capability values (`fs: Fs` …; no global I/O), so every
//! effect starts at a capability method call (`fs.readToString(p)`) or a C function call; the
//! analysis needs no other source. Each effect keeps what the checker can tell about its
//! argument (the path, the URL, the variable or program name): literal text, the text of a
//! parameter (filled in at call sites), or unknown from some point on. Permissions are checked
//! against that: `"read": ["data"]` allows `fs.readToString(\`data/${name}\`)` because the runtime
//! refuses `..` (`OUTSIDE_ROOT`), so the path stays in `data/`.
//!
//! Permission names and scopes follow Deno (`--allow-read=<paths>`, `--allow-write`,
//! `--allow-net=<host[:port]>`, `--allow-env=<names>`, `--allow-run=<programs>`,
//! `--allow-ffi`), checked at compile time instead of at run time; `clock`, `rand` and `db` are
//! marmot's own (Deno does not gate them). There is no run-time sandbox.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde_json::Value;

use crate::diag::{Diagnostic, Edit, OtherFile, Span};
use crate::ir::*;
use crate::program::{NameKind, Program, PACKAGE_PREFIX};

/// A piece of a string value as the checker knows it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Seg {
    Lit(String),
    /// The text of the enclosing function's parameter `i` (filled in at call sites).
    Param(u32),
    /// The text of parameter `i` of the arrow function being followed.
    LParam(u32),
    /// Not known at compile time (only last: a known prefix, then anything).
    Unknown,
}

pub type Val = Vec<Seg>;

fn unknown() -> Val {
    vec![Seg::Unknown]
}

/// Merges literals, drops what follows an unknown piece, and bounds the size (longer values
/// become a prefix and unknown, which keeps the fixed point finite).
fn norm(v: Val) -> Val {
    let mut out: Val = Vec::new();
    let mut lit_len = 0usize;
    for s in v {
        match s {
            Seg::Lit(t) if t.is_empty() => {}
            Seg::Lit(t) => {
                lit_len += t.chars().count();
                if let Some(Seg::Lit(prev)) = out.last_mut() {
                    prev.push_str(&t);
                } else {
                    out.push(Seg::Lit(t));
                }
            }
            Seg::Unknown => {
                out.push(Seg::Unknown);
                break;
            }
            s => out.push(s),
        }
        if out.len() > 8 || lit_len > 256 {
            if let Some(Seg::Lit(t)) = out.last_mut() {
                *t = t.chars().take(256).collect();
            }
            out.truncate(8);
            out.push(Seg::Unknown);
            break;
        }
    }
    out
}

/// At most this many alternatives of one value; more become unknown.
const MAX_ALTS: usize = 16;
/// At most this many effects with an argument of one kind in one function; more become one
/// effect with an unknown argument.
const MAX_ATOMS: usize = 32;

fn cat(a: &[Val], b: &[Val]) -> Vec<Val> {
    if a.len() * b.len() > MAX_ALTS {
        // keep the common known start of `a` only when there is one alternative
        return if a.len() == 1 { vec![norm([a[0].clone(), unknown()].concat())] } else { vec![unknown()] };
    }
    let mut out = Vec::new();
    for x in a {
        for y in b {
            let v = norm([x.clone(), y.clone()].concat());
            if !out.contains(&v) {
                out.push(v);
            }
        }
    }
    out
}

/// At a call inside a recursive group, a value built from a parameter keeps the parameter and
/// what follows up to the first `/` only (`${dir}/sub/x` → `${dir}/*`), so recursion that
/// builds longer and longer paths settles.
fn widen_rec(v: Val) -> Val {
    let Some(i) = v.iter().position(|s| matches!(s, Seg::Param(_) | Seg::LParam(_))) else { return v };
    if i + 1 == v.len() {
        return v;
    }
    let mut out = v[..=i].to_vec();
    if let Some(Seg::Lit(t)) = v.get(i + 1) {
        if let Some(k) = t.find(['/', '\\']) {
            out.push(Seg::Lit(t[..=k].to_string()));
        }
    }
    out.push(Seg::Unknown);
    norm(out)
}

/// Functions each function calls (directly, also inside its arrow functions).
fn callees(f: &FnDef, fns: &BTreeSet<String>) -> BTreeSet<String> {
    fn expr(e: &Expr, fns: &BTreeSet<String>, out: &mut BTreeSet<String>) {
        match &e.kind {
            ExprKind::Call { name, .. } if fns.contains(name) => {
                out.insert(name.clone());
            }
            ExprKind::Var(name) if fns.contains(name) => {
                out.insert(name.clone());
            }
            _ => {}
        }
        crate::closures::each_child(e, &mut |c| expr(c, fns, out));
        match &e.kind {
            ExprKind::Lambda { body: LambdaBody::Block(b), .. } => {
                crate::closures::for_each_stmt_expr(b, &mut |x| expr(x, fns, out))
            }
            ExprKind::Lambda { body: LambdaBody::Expr(x), .. } => expr(x, fns, out),
            ExprKind::FnValue { lambda, .. } => expr(lambda, fns, out),
            _ => {}
        }
    }
    let mut out = BTreeSet::new();
    crate::closures::for_each_stmt_expr(&f.body, &mut |x| expr(x, fns, &mut out));
    out
}

fn concrete(v: &Val) -> bool {
    !v.iter().any(|s| matches!(s, Seg::Param(_) | Seg::LParam(_)))
}

/// Replaces `Param(i)` (`lambda`: `LParam(i)`) by the alternatives `args[i]` gives.
fn subst(v: &Val, lambda: bool, args: &dyn Fn(u32) -> Vec<Val>) -> Vec<Val> {
    let mut acc: Vec<Val> = vec![Vec::new()];
    for s in v {
        let piece = match s {
            Seg::Param(i) if !lambda => args(*i),
            Seg::LParam(i) if lambda => args(*i),
            s => vec![vec![s.clone()]],
        };
        acc = cat(&acc, &piece);
    }
    acc
}

/// Kinds of effects. `name` is how `marmot check --effects` shows them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Read,
    Write,
    Net,
    Env,
    Run,
    Ffi,
    Clock,
    Rand,
    DbRead,
    DbWrite,
    Log,
    Io,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Read => "read",
            Kind::Write => "write",
            Kind::Net => "net",
            Kind::Env => "env",
            Kind::Run => "run",
            Kind::Ffi => "ffi",
            Kind::Clock => "clock",
            Kind::Rand => "rand",
            Kind::DbRead => "db.read",
            Kind::DbWrite => "db.write",
            Kind::Log => "log",
            Kind::Io => "io",
        }
    }
    /// The `marmot.json` permission that allows it (`log` needs none: like Deno's console,
    /// it only writes the program's own stderr).
    pub fn permission(self) -> Option<&'static str> {
        match self {
            Kind::Read => Some("read"),
            Kind::Write => Some("write"),
            Kind::Net => Some("net"),
            Kind::Env => Some("env"),
            Kind::Run => Some("run"),
            Kind::Ffi => Some("ffi"),
            Kind::Clock => Some("clock"),
            Kind::Rand => Some("rand"),
            Kind::DbRead | Kind::DbWrite => Some("db"),
            Kind::Log | Kind::Io => None,
        }
    }
}

/// Permission names: those taking a list (scoped like Deno's `--allow-read=a,b`) and those
/// only `true`.
pub const SCOPED: [&str; 6] = ["env", "ffi", "net", "read", "run", "write"];
pub const UNSCOPED: [&str; 3] = ["clock", "db", "rand"];

/// One effect: its kind and, for kinds with an argument, what is known of it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Atom {
    pub kind: Kind,
    pub arg: Option<Val>,
}

/// Where an effect shows in a function: the earliest place in its body (the operation, or the
/// call that brings it in), whether that place is the operation itself, and the packages whose
/// code it passed through before its argument was known (their permissions must allow it too).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Meta {
    pub span: Span,
    pub direct: bool,
    pub via: BTreeSet<String>,
}

/// A call of the function's own function-typed parameter `fparam` with these string
/// arguments (alternatives per argument; empty for arguments that are not strings).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct CallVar {
    pub fparam: u32,
    pub args: Vec<Vec<Val>>,
}

/// The effects of a function (or of an arrow function being followed).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Eff {
    pub atoms: BTreeMap<Atom, Meta>,
    pub calls: BTreeMap<CallVar, Span>,
}

impl Eff {
    fn add(&mut self, a: Atom, m: Meta) {
        match self.atoms.get_mut(&a) {
            Some(old) => {
                if m.span < old.span {
                    old.span = m.span;
                }
                old.direct |= m.direct;
                old.via.extend(m.via);
            }
            None => {
                let kind = a.kind;
                self.atoms.insert(a, m);
                self.bound(kind);
            }
        }
    }

    /// Too many arguments of one kind: keep one effect with an unknown argument.
    fn bound(&mut self, kind: Kind) {
        let n = self.atoms.keys().filter(|a| a.kind == kind && a.arg.is_some()).count();
        if n <= MAX_ATOMS {
            return;
        }
        let mut meta: Option<Meta> = None;
        self.atoms.retain(|a, m| {
            if a.kind != kind || a.arg.is_none() {
                return true;
            }
            match &mut meta {
                Some(x) => {
                    x.span = x.span.min(m.span);
                    x.direct |= m.direct;
                    x.via.extend(m.via.iter().cloned());
                }
                None => meta = Some(m.clone()),
            }
            false
        });
        if let Some(m) = meta {
            self.atoms.insert(Atom { kind, arg: Some(unknown()) }, m);
        }
    }

    fn add_call(&mut self, c: CallVar, span: Span) {
        let e = self.calls.entry(c).or_insert(span);
        if span < *e {
            *e = span;
        }
        if self.calls.len() > MAX_ATOMS * 4 {
            // keep one call per parameter, with unknown arguments
            let old = std::mem::take(&mut self.calls);
            for (c, s) in old {
                let args = c.args.iter().map(|a| if a.is_empty() { Vec::new() } else { vec![unknown()] }).collect();
                let e = self.calls.entry(CallVar { fparam: c.fparam, args }).or_insert(s);
                *e = (*e).min(s);
            }
        }
    }

    fn join(&mut self, other: &Eff) {
        for (a, m) in &other.atoms {
            self.add(a.clone(), m.clone());
        }
        for (c, s) in &other.calls {
            self.add_call(c.clone(), *s);
        }
    }
}

/// What a function-typed value does when called.
#[derive(Clone, Debug)]
enum FnAbs {
    /// An arrow function: its effects with `LParam`s for its parameters.
    Lam(Eff),
    /// The enclosing function's function-typed parameter.
    FParam(u32),
    /// Not followed: any function value with this many parameters.
    Any(usize),
}

/// What an argument is, as far as the effects care.
enum Arg {
    Str(Vec<Val>),
    Fn(FnAbs),
    Other,
}

/// The inferred effects of every function (qualified name) and of every function value by
/// number of parameters (with unknown arguments).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Effects {
    pub fns: BTreeMap<String, Eff>,
    pub pool: BTreeMap<usize, Eff>,
}

/// The package a module belongs to: `""` for the project itself, the package name for
/// `marmot:name/…` files; `None` for the standard module.
pub fn package_of(p: &Program, m: usize) -> Option<String> {
    let path = &p.files[m].path;
    if p.files[m].id == crate::errors::STD_ID {
        return None;
    }
    Some(match path.strip_prefix(PACKAGE_PREFIX) {
        Some(rest) => rest.split('/').next().unwrap_or("").to_string(),
        None => String::new(),
    })
}

struct FnInfo<'a> {
    m: usize,
    f: &'a FnDef,
    pkg: String,
}

/// Infers every function's effects, to a fixed point.
pub fn infer(p: &Program) -> Effects {
    let mut fns: BTreeMap<String, FnInfo> = BTreeMap::new();
    for (m, module) in p.modules.iter().enumerate() {
        let Some(pkg) = package_of(p, m) else { continue };
        for it in &module.items {
            if let Item::Fn(f) = it {
                fns.insert(p.qualify(m, &f.name), FnInfo { m, f, pkg: pkg.clone() });
            }
        }
    }
    // which calls are inside a recursive group: the callee reaches the caller again
    let names: BTreeSet<String> = fns.keys().cloned().collect();
    let edges: BTreeMap<String, BTreeSet<String>> =
        fns.iter().map(|(q, i)| (q.clone(), callees(i.f, &names))).collect();
    let mut reach: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for q in fns.keys() {
        let mut seen = BTreeSet::new();
        let mut todo: Vec<&String> = edges.get(q).into_iter().flatten().collect();
        while let Some(n) = todo.pop() {
            if seen.insert(n.clone()) {
                todo.extend(edges.get(n).into_iter().flatten());
            }
        }
        reach.insert(q.clone(), seen);
    }
    let mut cur = Effects::default();
    let mut widen = false;
    for round in 0.. {
        if round == 60 {
            // not settled (values that keep growing through recursion): every argument becomes
            // unknown, which settles in a few rounds
            widen = true;
        }
        let mut next = Effects::default();
        for (q, info) in &fns {
            let mut w = Walk {
                p,
                me: q.clone(),
                reach: &reach,
                prev: &cur,
                fns: &fns,
                m: info.m,
                pkg: info.pkg.clone(),
                params: info
                    .f
                    .params
                    .iter()
                    .enumerate()
                    .map(|(i, x)| (x.name.clone(), (i as u32, x.ty.clone())))
                    .collect(),
                scopes: vec![HashMap::new()],
                out: vec![Eff::default()],
                pool: BTreeMap::new(),
                widen,
                depth: 0,
            };
            if info.f.external {
                w.external(info.f);
            } else {
                w.block(&info.f.body);
            }
            let eff = w.out.pop().unwrap_or_default();
            for (n, e) in w.pool {
                next.pool.entry(n).or_default().join(&e);
            }
            next.fns.insert(q.clone(), eff);
        }
        // arrow functions in module constants (no capability exists there, but they may call
        // the function values they are given) join the pool too
        for (m, module) in p.modules.iter().enumerate() {
            let Some(pkg) = package_of(p, m) else { continue };
            for it in &module.items {
                let Item::Const(c) = it else { continue };
                let mut w = Walk {
                    p,
                    me: String::new(),
                    reach: &reach,
                    prev: &cur,
                    fns: &fns,
                    m,
                    pkg: pkg.clone(),
                    params: HashMap::new(),
                    scopes: vec![HashMap::new()],
                    out: vec![Eff::default()],
                    pool: BTreeMap::new(),
                    widen,
                    depth: 0,
                };
                match fn_arity(&c.value.ty) {
                    Some(n) => {
                        w.fn_abs(&c.value, n);
                    }
                    None => w.expr(&c.value),
                }
                for (n, e) in w.pool {
                    next.pool.entry(n).or_default().join(&e);
                }
            }
        }
        // (a function type takes exactly its own number of parameters, see `Checker::sub`, so
        // the pools of different counts stay apart)
        if next == cur || round > 200 {
            return next;
        }
        cur = next;
    }
    cur
}

/// Bindings a name can have inside a body.
#[derive(Clone)]
enum Bind {
    Str(Vec<Val>),
    Fn(FnAbs),
    /// A parameter of the arrow function at lambda depth `.1`, index `.0`.
    LParam(u32, u32),
    /// Something else (hides a parameter or constant of the same name).
    Other,
}

struct Walk<'a> {
    p: &'a Program,
    /// The function being walked, and what each function reaches by calls.
    me: String,
    reach: &'a BTreeMap<String, BTreeSet<String>>,
    prev: &'a Effects,
    fns: &'a BTreeMap<String, FnInfo<'a>>,
    m: usize,
    pkg: String,
    params: HashMap<String, (u32, Ty)>,
    scopes: Vec<HashMap<String, Bind>>,
    /// Where effects go: the function, then arrow functions being followed.
    out: Vec<Eff>,
    /// Effects of the function values made here (unknown arguments), by parameter count.
    pool: BTreeMap<usize, Eff>,
    widen: bool,
    /// How many arrow functions deep the walk is (for `Bind::LParam`).
    depth: u32,
}

fn fn_arity(t: &Ty) -> Option<usize> {
    match t {
        Ty::Fn(ps, _) => Some(ps.len()),
        _ => None,
    }
}

impl<'a> Walk<'a> {
    fn emit(&mut self, kind: Kind, arg: Option<Val>, span: Span) {
        let arg = arg.map(|v| if self.widen { unknown() } else { v });
        let via = BTreeSet::from([self.pkg.clone()]);
        if let Some(o) = self.out.last_mut() {
            o.add(Atom { kind, arg }, Meta { span, direct: true, via });
        }
    }

    fn lookup(&self, n: &str) -> Option<&Bind> {
        self.scopes.iter().rev().find_map(|s| s.get(n))
    }

    fn bind(&mut self, n: &str, b: Bind) {
        if let Some(s) = self.scopes.last_mut() {
            s.insert(n.to_string(), b);
        }
    }

    // ---------- string values ----------

    fn str_alts(&self, e: &Expr) -> Vec<Val> {
        if self.widen {
            return vec![unknown()];
        }
        match &e.kind {
            ExprKind::Str(s) => vec![vec![Seg::Lit(s.clone())]],
            ExprKind::Int(n) => vec![vec![Seg::Lit(n.to_string())]],
            ExprKind::Template { quasis, exprs } => {
                let mut acc = vec![Vec::new()];
                for (i, q) in quasis.iter().enumerate() {
                    acc = cat(&acc, &[vec![Seg::Lit(q.clone())]]);
                    if let Some(x) = exprs.get(i) {
                        let piece = if matches!(x.ty, Ty::Str | Ty::StrLit(_) | Ty::Int)
                            || matches!(x.kind, ExprKind::Str(_))
                        {
                            self.str_alts(x)
                        } else {
                            vec![unknown()]
                        };
                        acc = cat(&acc, &piece);
                    }
                }
                acc
            }
            ExprKind::Binary(BinOp::Add, a, b) if matches!(e.ty, Ty::Str) => {
                let side = |x: &Expr| {
                    if matches!(x.ty, Ty::Str | Ty::StrLit(_)) || matches!(x.kind, ExprKind::Str(_) | ExprKind::Int(_))
                    {
                        self.str_alts(x)
                    } else {
                        vec![unknown()]
                    }
                };
                cat(&side(a), &side(b))
            }
            ExprKind::Cond(_, a, b) => {
                let mut out = self.str_alts(a);
                for v in self.str_alts(b) {
                    if !out.contains(&v) {
                        out.push(v);
                    }
                }
                if out.len() > MAX_ALTS {
                    vec![unknown()]
                } else {
                    out
                }
            }
            ExprKind::Var(n) => match self.lookup(n) {
                Some(Bind::Str(v)) => v.clone(),
                Some(Bind::LParam(i, d)) if *d == self.depth => vec![vec![Seg::LParam(*i)]],
                Some(_) => vec![unknown()],
                None => match self.params.get(n) {
                    Some((i, Ty::Str | Ty::StrLit(_))) => vec![vec![Seg::Param(*i)]],
                    Some(_) => vec![unknown()],
                    None => self.const_alts(n),
                },
            },
            _ => vec![unknown()],
        }
    }

    /// A module constant's text (`const DATA = "data/";` at the top level, or imported).
    fn const_alts(&self, n: &str) -> Vec<Val> {
        let find = |m: usize, name: &str| {
            self.p.modules[m].items.iter().find_map(|it| match it {
                Item::Const(c) if c.name == name => Some(c),
                _ => None,
            })
        };
        let c = find(self.m, n).or_else(|| match self.p.imports[self.m].get(n) {
            Some((t, NameKind::Const)) => find(*t, n),
            _ => None,
        });
        match c {
            Some(c) => match &c.value.kind {
                ExprKind::Str(s) => vec![vec![Seg::Lit(s.clone())]],
                ExprKind::Template { exprs, quasis } if exprs.is_empty() => vec![vec![Seg::Lit(quasis.concat())]],
                _ => vec![unknown()],
            },
            None => vec![unknown()],
        }
    }

    /// What an argument is; also walks it (an argument may itself do something).
    fn arg(&mut self, e: &Expr) -> Arg {
        if let Some(n) = fn_arity(&e.ty) {
            return Arg::Fn(self.fn_abs(e, n));
        }
        self.expr(e);
        if matches!(e.ty, Ty::Str | Ty::StrLit(_)) || matches!(e.kind, ExprKind::Str(_)) {
            return Arg::Str(self.str_alts(e));
        }
        Arg::Other
    }

    // ---------- function values ----------

    /// What calling `e` (a function value of `n` parameters) does. Also walks `e` itself.
    fn fn_abs(&mut self, e: &Expr, n: usize) -> FnAbs {
        match &e.kind {
            ExprKind::FnValue { lambda, .. } => self.lambda_abs(lambda),
            ExprKind::Var(name) => match self.lookup(name) {
                Some(Bind::Fn(f)) => f.clone(),
                Some(_) => FnAbs::Any(n),
                None => match self.params.get(name) {
                    Some((i, t)) if fn_arity(t).is_some() => FnAbs::FParam(*i),
                    _ => FnAbs::Any(n),
                },
            },
            _ => {
                self.expr(e);
                FnAbs::Any(n)
            }
        }
    }

    /// Follows an arrow function used as a value: its effects (parameters as `LParam`s), which
    /// also join the pool of its parameter count with unknown arguments.
    fn lambda_abs(&mut self, lambda: &Expr) -> FnAbs {
        let ExprKind::Lambda { params, body, .. } = &lambda.kind else { return FnAbs::Any(0) };
        self.depth += 1;
        let mut scope = HashMap::new();
        for (i, prm) in params.iter().enumerate() {
            let b = match prm.ty.as_ref().and_then(fn_arity) {
                Some(k) => Bind::Fn(FnAbs::Any(k)),
                None => Bind::LParam(i as u32, self.depth),
            };
            scope.insert(prm.name.clone(), b);
        }
        self.scopes.push(scope);
        self.out.push(Eff::default());
        match body {
            LambdaBody::Expr(x) => self.expr(x),
            LambdaBody::Block(b) => self.block(b),
        }
        let eff = self.out.pop().unwrap_or_default();
        self.scopes.pop();
        self.depth -= 1;
        // anywhere it goes, called with unknown arguments
        let any = self.applied(&eff, true, &|_| vec![unknown()], lambda.span);
        let mut loose = Eff::default();
        for (a, m) in any.atoms {
            for v in a
                .arg
                .as_ref()
                .map_or_else(|| vec![None], |v| subst(v, false, &|_| vec![unknown()]).into_iter().map(Some).collect())
            {
                loose.add(Atom { kind: a.kind, arg: v }, m.clone());
            }
        }
        // calls of the enclosing function's own parameters: any value of theirs
        for c in any.calls.keys() {
            let k = self.params.values().find(|(i, _)| *i == c.fparam).and_then(|(_, t)| fn_arity(t)).unwrap_or(0);
            if let Some(pe) = self.prev.pool.get(&k) {
                loose.join(pe);
            }
        }
        self.pool.entry(params.len()).or_default().join(&loose);
        FnAbs::Lam(eff)
    }

    /// The effects of `eff` (of an arrow function when `lambda`, else of a function) with its
    /// parameters filled in by `args`, as seen at `span`.
    fn applied(&self, eff: &Eff, lambda: bool, args: &dyn Fn(u32) -> Vec<Val>, span: Span) -> Eff {
        let mut out = Eff::default();
        for (a, m) in &eff.atoms {
            let alts = match &a.arg {
                Some(v) => subst(v, lambda, args).into_iter().map(Some).collect(),
                None => vec![None],
            };
            for v in alts {
                let meta = Meta { span, direct: false, via: m.via.clone() };
                out.add(Atom { kind: a.kind, arg: v }, meta);
            }
        }
        for c in eff.calls.keys() {
            let cargs = c.args.iter().map(|alts| alts.iter().flat_map(|v| subst(v, lambda, args)).collect()).collect();
            out.add_call(CallVar { fparam: c.fparam, args: cargs }, span);
        }
        out
    }

    /// Adds what calling `f` with `args` (string alternatives per argument) does.
    fn call_abs(&mut self, f: &FnAbs, args: Vec<Vec<Val>>, span: Span) {
        let eff = match f {
            FnAbs::Lam(eff) => {
                let get =
                    |i: u32| args.get(i as usize).filter(|a| !a.is_empty()).cloned().unwrap_or_else(|| vec![unknown()]);
                self.applied(eff, true, &get, span)
            }
            FnAbs::FParam(i) => {
                let mut e = Eff::default();
                e.add_call(CallVar { fparam: *i, args }, span);
                e
            }
            FnAbs::Any(n) => self.any(*n, span),
        };
        if let Some(o) = self.out.last_mut() {
            o.join(&eff);
        }
    }

    /// Any function value with `n` parameters, called at `span`.
    fn any(&self, n: usize, span: Span) -> Eff {
        let mut e = Eff::default();
        if let Some(pe) = self.prev.pool.get(&n) {
            for (a, m) in &pe.atoms {
                e.add(a.clone(), Meta { span, direct: false, via: m.via.clone() });
            }
        }
        e
    }

    // ---------- calls ----------

    /// A call of the top-level function `q` with these arguments.
    fn call_fn(&mut self, q: &str, args: &[Expr], span: Span) {
        let abs: Vec<Arg> = args.iter().map(|a| self.arg(a)).collect();
        self.instantiate(q, &abs, span);
    }

    fn instantiate(&mut self, q: &str, abs: &[Arg], span: Span) {
        let Some(info) = self.fns.get(q) else { return };
        let callee_pkg = info.pkg.clone();
        let Some(eff) = self.prev.fns.get(q) else { return };
        let recursive = self.reach.get(q).is_some_and(|r| r.contains(&self.me));
        let get = |i: u32| match abs.get(i as usize) {
            Some(Arg::Str(v)) if recursive => v.iter().cloned().map(widen_rec).collect(),
            Some(Arg::Str(v)) => v.clone(),
            _ => vec![unknown()],
        };
        let mut out = Eff::default();
        for (a, m) in &eff.atoms {
            let mut via = m.via.clone();
            if a.arg.as_ref().is_some_and(|v| !concrete(v)) {
                via.insert(callee_pkg.clone());
            }
            let alts = match &a.arg {
                Some(v) => subst(v, false, &get).into_iter().map(Some).collect(),
                None => vec![None],
            };
            for v in alts {
                out.add(Atom { kind: a.kind, arg: v }, Meta { span, direct: false, via: via.clone() });
            }
        }
        if let Some(o) = self.out.last_mut() {
            o.join(&out);
        }
        // calls of the callee's function parameters: what this call passes there
        for c in eff.calls.keys() {
            let cargs: Vec<Vec<Val>> =
                c.args.iter().map(|alts| alts.iter().flat_map(|v| subst(v, false, &get)).collect()).collect();
            match abs.get(c.fparam as usize) {
                Some(Arg::Fn(f)) => {
                    let f = f.clone();
                    self.call_abs(&f, cargs, span);
                }
                _ => {
                    let n = info.f.params.get(c.fparam as usize).and_then(|x| fn_arity(&x.ty)).unwrap_or(0);
                    let e = self.any(n, span);
                    if let Some(o) = self.out.last_mut() {
                        o.join(&e);
                    }
                }
            }
        }
    }

    /// `declare function f(ffi: Ffi, …caps, …values)`: calling C, plus everything the other
    /// capabilities it declares allow (the declaration is the only statement of what C does).
    fn external(&mut self, f: &FnDef) {
        self.emit(Kind::Ffi, Some(vec![Seg::Lit(local_name(&f.name).to_string())]), f.span);
        for prm in f.params.iter().skip(1) {
            if let Ty::Cap(c) = prm.ty {
                for k in cap_kinds(c) {
                    let arg = k_has_arg(*k).then(unknown);
                    self.emit(*k, arg, f.span);
                }
            }
        }
    }

    fn method(&mut self, recv: &Expr, name: &str, args: &[Expr], span: Span) {
        let Ty::Cap(c) = recv.ty else {
            // a standard method: function values given to it may be called
            self.expr(recv);
            self.std_args(args);
            return;
        };
        for a in args {
            self.expr(a);
        }
        let first = args.first().map(|a| self.str_alts(a)).unwrap_or_else(|| vec![unknown()]);
        let with = |w: &mut Self, k: Kind| {
            for v in first.clone() {
                w.emit(k, Some(v), span);
            }
        };
        match (c, name) {
            (
                Cap::Fs,
                "readToString" | "listFiles" | "lines" | "jsonLines" | "tryExists" | "metadata" | "readDir"
                | "readBytes",
            ) => with(self, Kind::Read),
            (
                Cap::Fs,
                "writeString" | "createWriter" | "appendWriter" | "createDirAll" | "removeFile" | "removeDirAll"
                | "writeBytes",
            ) => with(self, Kind::Write),
            // both paths change
            (Cap::Fs, "renameTo") => {
                for a in args.iter().take(2) {
                    for v in self.str_alts(a) {
                        self.emit(Kind::Write, Some(v), span);
                    }
                }
            }
            (Cap::Io, _) => self.emit(Kind::Io, None, span),
            (Cap::Net, "get") => with(self, Kind::Net),
            (Cap::Env, "get") => with(self, Kind::Env),
            (Cap::Proc, "run") => with(self, Kind::Run),
            (Cap::Clock, _) => self.emit(Kind::Clock, None, span),
            (Cap::Rand, "uuidV7") => {
                self.emit(Kind::Rand, None, span);
                self.emit(Kind::Clock, None, span);
            }
            (Cap::Rand, _) => self.emit(Kind::Rand, None, span),
            (Cap::Db, "get" | "all" | "findBy") => self.emit(Kind::DbRead, None, span),
            (Cap::Db, _) => self.emit(Kind::DbWrite, None, span),
            (Cap::Log, _) => self.emit(Kind::Log, None, span),
            (Cap::Workers, "start") => {
                // the worker runs `f` for every message (unknown arguments)
                let target = match args.first().map(|a| &a.kind) {
                    Some(ExprKind::Var(n)) => Some(n.clone()),
                    Some(ExprKind::Call { name, .. }) => Some(name.clone()),
                    _ => None,
                };
                if let Some(q) = target.and_then(|n| self.qualified_fn(&n)) {
                    let k = self.fns.get(&q).map_or(0, |i| i.f.params.len());
                    let abs: Vec<Arg> = (0..k).map(|_| Arg::Other).collect();
                    self.instantiate(&q, &abs, span);
                }
            }
            _ => {}
        }
    }

    /// `n` as a top-level function name: already qualified, or local to this module, or imported.
    fn qualified_fn(&self, n: &str) -> Option<String> {
        if self.fns.contains_key(n) {
            return Some(n.to_string());
        }
        let q = self.p.qualify(self.m, n);
        if self.fns.contains_key(&q) {
            return Some(q);
        }
        match self.p.imports[self.m].get(n) {
            Some((t, NameKind::Fn)) => Some(self.p.qualify(*t, n)),
            _ => None,
        }
    }

    /// Arguments of a standard function: an arrow function written there runs in place (its
    /// parameters are elements, unknown); a function value is called by the standard function.
    fn std_args(&mut self, args: &[Expr]) {
        for a in args {
            match &a.kind {
                ExprKind::Lambda { params, body, .. } => {
                    let scope = params.iter().map(|p| (p.name.clone(), Bind::Other)).collect();
                    self.scopes.push(scope);
                    match body {
                        LambdaBody::Expr(x) => self.expr(x),
                        LambdaBody::Block(b) => self.block(b),
                    }
                    self.scopes.pop();
                }
                _ => match fn_arity(&a.ty) {
                    Some(n) => {
                        let f = self.fn_abs(a, n);
                        self.call_abs(&f, vec![vec![unknown()]; n], a.span);
                    }
                    None => self.expr(a),
                },
            }
        }
    }

    // ---------- walking ----------

    fn expr(&mut self, e: &Expr) {
        match &e.kind {
            ExprKind::Method { recv, name, args, .. } => self.method(recv, name, args, e.span),
            ExprKind::Call { name, args, .. } => {
                if self.fns.contains_key(name) {
                    self.call_fn(name, args, e.span);
                } else {
                    self.std_args(args);
                }
            }
            ExprKind::StdCall { name, args, .. } => {
                if name == "crypto.randomUUID" {
                    self.emit(Kind::Rand, None, e.span);
                }
                self.std_args(args)
            }
            ExprKind::Apply { callee, args } => {
                let n = args.len();
                let f = self.fn_abs(callee, n);
                let mut alts = Vec::new();
                for a in args {
                    alts.push(match self.arg(a) {
                        Arg::Str(v) => v,
                        _ => Vec::new(),
                    });
                }
                self.call_abs(&f, alts, e.span);
            }
            ExprKind::FnValue { lambda, .. } => {
                // made here; what it does counts where it is called
                self.lambda_abs(lambda);
            }
            ExprKind::Lambda { .. } => self.std_args(std::slice::from_ref(e)),
            _ => crate::closures::each_child(e, &mut |c| self.expr(c)),
        }
    }

    fn block(&mut self, b: &[Stmt]) {
        self.scopes.push(HashMap::new());
        for s in b {
            self.stmt(s);
        }
        self.scopes.pop();
    }

    fn stmt(&mut self, s: &Stmt) {
        match &s.kind {
            StmtKind::Let { name, rebindable, value, .. } => {
                let b = match fn_arity(&value.ty) {
                    Some(n) if !rebindable => Bind::Fn(self.fn_abs(value, n)),
                    Some(n) => {
                        self.fn_abs(value, n);
                        Bind::Fn(FnAbs::Any(n))
                    }
                    None => {
                        self.expr(value);
                        if !rebindable && matches!(value.ty, Ty::Str | Ty::StrLit(_)) {
                            Bind::Str(self.str_alts(value))
                        } else {
                            Bind::Other
                        }
                    }
                };
                self.bind(name, b);
            }
            StmtKind::Assign { value, .. }
            | StmtKind::Return(value)
            | StmtKind::Expr(value)
            | StmtKind::Throw(value) => {
                if let Some(n) = fn_arity(&value.ty) {
                    self.fn_abs(value, n);
                } else {
                    self.expr(value);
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
                let mut scope = HashMap::new();
                match pat {
                    ForPat::One(n) => {
                        scope.insert(n.clone(), Bind::Other);
                    }
                    ForPat::Pair(k, v) => {
                        scope.insert(k.clone(), Bind::Other);
                        scope.insert(v.clone(), Bind::Other);
                    }
                }
                self.scopes.push(scope);
                self.block(body);
                self.scopes.pop();
            }
            StmtKind::ForRange { var, start, end, body } => {
                self.expr(start);
                self.expr(end);
                self.scopes.push(HashMap::from([(var.clone(), Bind::Other)]));
                self.block(body);
                self.scopes.pop();
            }
            StmtKind::While { cond, body, .. } => {
                self.expr(cond);
                self.block(body);
            }
            StmtKind::Try { body, catch, finally } => {
                self.block(body);
                if let Some(c) = catch {
                    self.scopes.push(HashMap::from([(c.name.clone(), Bind::Other)]));
                    self.block(&c.body);
                    self.scopes.pop();
                }
                if let Some(f) = finally {
                    self.block(f);
                }
            }
            StmtKind::Break | StmtKind::Continue => {}
        }
    }
}

/// What a capability given to a C function allows it (the declaration states it).
fn cap_kinds(c: Cap) -> &'static [Kind] {
    match c {
        Cap::Fs => &[Kind::Read, Kind::Write],
        Cap::Net => &[Kind::Net],
        Cap::Env => &[Kind::Env],
        Cap::Proc => &[Kind::Run],
        Cap::Clock => &[Kind::Clock],
        Cap::Rand => &[Kind::Rand],
        Cap::Db => &[Kind::DbRead, Kind::DbWrite],
        Cap::Log => &[Kind::Log],
        Cap::Io => &[Kind::Io],
        Cap::Ffi | Cap::Workers => &[],
    }
}

fn k_has_arg(k: Kind) -> bool {
    matches!(k, Kind::Read | Kind::Write | Kind::Net | Kind::Env | Kind::Run | Kind::Ffi)
}

// ---------- showing effects ----------

/// `"data/${name}"`, `"data/*"`, `*`.
pub fn show_val(v: &Val, params: &[String]) -> String {
    if v == &unknown() {
        return "*".into();
    }
    let mut s = String::new();
    for seg in v {
        match seg {
            Seg::Lit(t) => s.push_str(&t.replace('\\', "\\\\").replace('"', "\\\"")),
            Seg::Param(i) => s.push_str(&format!("${{{}}}", params.get(*i as usize).map_or("?", |x| x.as_str()))),
            Seg::LParam(_) => s.push_str("${?}"),
            Seg::Unknown => s.push('*'),
        }
    }
    format!("\"{s}\"")
}

pub fn show_atom(a: &Atom, params: &[String]) -> String {
    match &a.arg {
        Some(v) => format!("{} {}", a.kind.name(), show_val(v, params)),
        None => a.kind.name().to_string(),
    }
}

/// `marmot check --effects`: one line per function of module `m`, `name(params): effects`.
pub fn report(p: &Program, effects: &Effects, m: usize) -> String {
    let mut lines = Vec::new();
    for it in &p.modules[m].items {
        let Item::Fn(f) = it else { continue };
        let names: Vec<String> = f.params.iter().map(|x| x.name.clone()).collect();
        let eff = effects.fns.get(&p.qualify(m, &f.name));
        let mut parts: Vec<String> =
            eff.map(|e| e.atoms.keys().map(|a| show_atom(a, &names)).collect()).unwrap_or_default();
        for c in eff.map(|e| e.calls.keys().collect::<Vec<_>>()).unwrap_or_default() {
            let n = names.get(c.fparam as usize).map_or("?", |x| x.as_str());
            let shown = format!("calls {n}");
            if !parts.contains(&shown) {
                parts.push(shown);
            }
        }
        let shown = if parts.is_empty() { "(pure)".to_string() } else { parts.join(", ") };
        lines.push(format!("{}({}): {shown}\n", f.name, names.join(", ")));
    }
    lines.sort();
    lines.concat()
}

// ---------- permissions ----------

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Grant {
    All,
    List(Vec<String>),
}

/// The permissions in `marmot.json`: per package (`""` = the project), per permission name.
#[derive(Clone, Debug)]
pub struct Policy {
    /// `marmot.json` as the command line names it, and its text (an edit replaces it).
    pub path: String,
    pub text: String,
    manifest: Value,
    grants: BTreeMap<String, BTreeMap<String, Grant>>,
}

fn parse_grants(v: &Value, at: &str, packages: bool) -> Result<BTreeMap<String, Grant>, String> {
    let mut out = BTreeMap::new();
    let Some(o) = v.as_object() else { return Err(format!("{at} must be an object")) };
    for (k, x) in o {
        if k == "packages" && packages {
            continue;
        }
        let scoped = SCOPED.contains(&k.as_str());
        if !scoped && !UNSCOPED.contains(&k.as_str()) {
            let mut names: Vec<&str> = SCOPED.iter().chain(UNSCOPED.iter()).copied().collect();
            if packages {
                names.push("packages");
            }
            names.sort();
            return Err(format!("{at}: unknown permission `{k}` (known: {})", names.join(", ")));
        }
        match x {
            Value::Bool(true) => {
                out.insert(k.clone(), Grant::All);
            }
            Value::Bool(false) => {}
            Value::Array(items) if scoped => {
                let mut list = Vec::new();
                for i in items {
                    match i.as_str() {
                        Some(s) => list.push(s.to_string()),
                        None => return Err(format!("{at}.{k} must list strings")),
                    }
                }
                out.insert(k.clone(), Grant::List(list));
            }
            _ if scoped => return Err(format!("{at}.{k} must be true, false or a list of strings")),
            _ => return Err(format!("{at}.{k} must be true or false")),
        }
    }
    Ok(out)
}

impl Policy {
    /// Reads the permissions of `marmot.json` (`text`). Without `"permissions"`, nothing is
    /// allowed (as Deno without flags).
    pub fn parse(path: &str, text: &str) -> Result<Policy, String> {
        let manifest: Value = serde_json::from_str(text).map_err(|e| format!("{path}: {e}"))?;
        let mut grants = BTreeMap::new();
        if let Some(perms) = manifest.get("permissions") {
            grants.insert(String::new(), parse_grants(perms, &format!("{path}: permissions"), true)?);
            if let Some(pk) = perms.get("packages") {
                let Some(o) = pk.as_object() else {
                    return Err(format!("{path}: permissions.packages must be an object"));
                };
                for (name, g) in o {
                    grants
                        .insert(name.clone(), parse_grants(g, &format!("{path}: permissions.packages.{name}"), false)?);
                }
            }
        }
        Ok(Policy { path: path.to_string(), text: text.to_string(), manifest, grants })
    }

    fn grant(&self, pkg: &str, perm: &str) -> Option<&Grant> {
        self.grants.get(pkg).and_then(|g| g.get(perm))
    }
}

/// The path's components the checker is sure of, and whether that is the whole path.
fn path_parts(v: &Val) -> (Vec<String>, bool) {
    let mut text = String::new();
    let mut exact = true;
    for s in v {
        match s {
            Seg::Lit(t) => text.push_str(t),
            _ => {
                exact = false;
                break;
            }
        }
    }
    let mut parts: Vec<&str> = text.split(['/', '\\']).collect();
    if !exact {
        // the last piece may continue
        parts.pop();
    }
    (parts.into_iter().filter(|c| !c.is_empty() && *c != ".").map(str::to_string).collect(), exact)
}

fn entry_parts(e: &str) -> Vec<String> {
    e.split(['/', '\\']).filter(|c| !c.is_empty() && *c != ".").map(str::to_string).collect()
}

/// (host, port) of a URL whose scheme and host are known.
fn url_host(v: &Val) -> Option<(String, Option<u16>)> {
    let mut text = String::new();
    let mut exact = true;
    for s in v {
        match s {
            Seg::Lit(t) => text.push_str(t),
            _ => {
                exact = false;
                break;
            }
        }
    }
    let lower = text.to_ascii_lowercase();
    let rest = lower.strip_prefix("https://").or_else(|| lower.strip_prefix("http://"))?;
    let authority = match rest.find(['/', '?', '#', '\\']) {
        Some(i) => &rest[..i],
        None if exact => rest,
        None => return None,
    };
    let hostport = authority.rsplit('@').next().unwrap_or("");
    let (host, port) = if let Some(r) = hostport.strip_prefix('[') {
        let (h, after) = r.split_once(']')?;
        (format!("[{h}]"), after.strip_prefix(':'))
    } else {
        match hostport.rsplit_once(':') {
            Some((h, p)) => (h.to_string(), Some(p)),
            None => (hostport.to_string(), None),
        }
    };
    let ok =
        !host.is_empty() && host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '[' | ']' | ':'));
    if !ok {
        return None;
    }
    let port = match port {
        Some("") | None => None,
        Some(p) => Some(p.parse::<u16>().ok()?),
    };
    Some((host, port))
}

fn default_port(v: &Val) -> u16 {
    match v.first() {
        Some(Seg::Lit(t)) if t.to_ascii_lowercase().starts_with("http://") => 80,
        _ => 443,
    }
}

fn exact_text(v: &Val) -> Option<String> {
    match v.as_slice() {
        [] => Some(String::new()),
        [Seg::Lit(t)] => Some(t.clone()),
        _ => None,
    }
}

/// Whether the grant allows the (concrete) effect.
fn allows(g: Option<&Grant>, a: &Atom) -> bool {
    let Some(g) = g else { return false };
    let Grant::List(entries) = g else { return true };
    let Some(v) = &a.arg else { return false };
    match a.kind {
        Kind::Read | Kind::Write => {
            let (parts, _) = path_parts(v);
            entries.iter().any(|e| {
                let ep = entry_parts(e);
                ep.len() <= parts.len() && ep[..] == parts[..ep.len()]
            })
        }
        Kind::Net => match url_host(v) {
            Some((host, port)) => entries.iter().any(|e| {
                let (eh, ep) = match e.rsplit_once(':').filter(|(_, p)| p.parse::<u16>().is_ok()) {
                    Some((h, p)) => (h, p.parse::<u16>().ok()),
                    None => (e.as_str(), None),
                };
                eh.eq_ignore_ascii_case(&host) && ep.is_none_or(|ep| ep == port.unwrap_or(default_port(v)))
            }),
            None => false,
        },
        _ => exact_text(v).is_some_and(|t| entries.contains(&t)),
    }
}

/// What to add to a permission so the effect is allowed: an entry, or `true`.
fn needed(a: &Atom) -> Grant {
    let Some(v) = &a.arg else { return Grant::All };
    match a.kind {
        Kind::Read | Kind::Write => {
            let (parts, _) = path_parts(v);
            match (parts.is_empty(), v.iter().all(|s| matches!(s, Seg::Lit(_)))) {
                (false, _) => Grant::List(vec![parts.join("/")]),
                (true, true) => Grant::List(vec![".".into()]),
                (true, false) => Grant::All,
            }
        }
        Kind::Net => match url_host(v) {
            Some((h, Some(p))) => Grant::List(vec![format!("{h}:{p}")]),
            Some((h, None)) => Grant::List(vec![h]),
            None => Grant::All,
        },
        _ => exact_text(v).map_or(Grant::All, |t| Grant::List(vec![t])),
    }
}

fn what(a: &Atom) -> String {
    let known = |v: &Val| if v == &unknown() { None } else { Some(show_val(v, &[])) };
    let arg = a.arg.as_ref().and_then(known);
    match (a.kind, arg) {
        (Kind::Read, Some(v)) => format!("reads the file {v}"),
        (Kind::Read, None) => "reads a file whose path is known only at run time".into(),
        (Kind::Write, Some(v)) => format!("writes the file {v}"),
        (Kind::Write, None) => "writes a file whose path is known only at run time".into(),
        (Kind::Net, Some(v)) => format!("connects to {v}"),
        (Kind::Net, None) => "connects to a URL known only at run time".into(),
        (Kind::Env, Some(v)) => format!("reads the environment variable {v}"),
        (Kind::Env, None) => "reads an environment variable whose name is known only at run time".into(),
        (Kind::Run, Some(v)) => format!("runs the program {v}"),
        (Kind::Run, None) => "runs a program whose name is known only at run time".into(),
        (Kind::Ffi, Some(v)) => format!("calls the C function {v}"),
        (Kind::Ffi, None) => "calls a C function".into(),
        (Kind::Clock, _) => "reads the clock".into(),
        (Kind::Rand, _) => "uses randomness".into(),
        (Kind::DbRead, _) => "reads the database".into(),
        (Kind::DbWrite, _) => "writes the database".into(),
        (Kind::Log, _) => "writes the log".into(),
        (Kind::Io, _) => "uses standard input or output".into(),
    }
}

fn show_grant(g: &Grant) -> String {
    match g {
        Grant::All => "true".into(),
        Grant::List(xs) => format!("[{}]", xs.iter().map(|x| crate::json::quote(x)).collect::<Vec<_>>().join(", ")),
    }
}

fn pkg_name(pkg: &str) -> String {
    if pkg.is_empty() {
        "this project".into()
    } else {
        format!("package `{pkg}`")
    }
}

/// `"permissions"` (the project) or `"permissions"."packages"."name"`.
fn where_in(pkg: &str) -> String {
    if pkg.is_empty() {
        "\"permissions\"".into()
    } else {
        format!("\"permissions\".\"packages\".\"{pkg}\"")
    }
}

/// `marmot.json` with the grants added, keys in code point order (as `marmot add` writes it).
fn with_grants(manifest: &Value, add: &BTreeMap<(String, &'static str), Grant>) -> String {
    let mut v = manifest.clone();
    for ((pkg, perm), g) in add {
        if !v.is_object() {
            v = Value::Object(Default::default());
        }
        let perms =
            v.as_object_mut().map(|o| o.entry("permissions").or_insert_with(|| Value::Object(Default::default())));
        let Some(mut target) = perms else { continue };
        if !pkg.is_empty() {
            let Some(o) = target.as_object_mut() else { continue };
            let pk = o.entry("packages").or_insert_with(|| Value::Object(Default::default()));
            let Some(o) = pk.as_object_mut() else { continue };
            target = o.entry(pkg.clone()).or_insert_with(|| Value::Object(Default::default()));
        }
        let Some(o) = target.as_object_mut() else { continue };
        let slot = o.entry(perm.to_string()).or_insert(Value::Bool(false));
        match (g, &mut *slot) {
            (_, Value::Bool(true)) => {}
            (Grant::All, s) => *s = Value::Bool(true),
            (Grant::List(xs), Value::Array(items)) => {
                for x in xs {
                    if !items.iter().any(|i| i.as_str() == Some(x)) {
                        items.push(Value::String(x.clone()));
                    }
                }
                items.sort_by(|a, b| a.as_str().cmp(&b.as_str()));
            }
            (Grant::List(xs), s) => *s = Value::Array(xs.iter().map(|x| Value::String(x.clone())).collect()),
        }
    }
    fn sorted(v: &Value) -> Value {
        match v {
            Value::Object(o) => {
                let m: BTreeMap<&String, Value> = o.iter().map(|(k, x)| (k, sorted(x))).collect();
                serde_json::to_value(m).unwrap_or(Value::Null)
            }
            Value::Array(xs) => Value::Array(xs.iter().map(sorted).collect()),
            x => x.clone(),
        }
    }
    format!("{}\n", serde_json::to_string_pretty(&sorted(&v)).unwrap_or_default())
}

/// The effects that `marmot.json` does not allow (MARMOT-E304), by module. Functions of test
/// files are left out (their capabilities are fakes: a fixed clock, seeded randomness, a fresh
/// in-memory database); what they call is checked as part of its own function.
pub fn enforce(p: &Program, effects: &Effects, policy: &Policy) -> Vec<(usize, Diagnostic)> {
    struct Found {
        m: usize,
        span: Span,
        direct: bool,
        atom: Atom,
        fn_name: String,
    }
    // (package, permission, shown effect) → the best place to report it
    let mut found: BTreeMap<(String, &'static str, String), Found> = BTreeMap::new();
    for (m, module) in p.modules.iter().enumerate() {
        let Some(pkg) = package_of(p, m) else { continue };
        if p.files[m].id.ends_with(".test.marmot.ts") {
            continue;
        }
        // an exported function of the entry file is called from outside: its parameters
        // are unknown
        let entry = m == p.entry;
        for it in &module.items {
            let Item::Fn(f) = it else { continue };
            let Some(eff) = effects.fns.get(&p.qualify(m, &f.name)) else { continue };
            for (a, meta) in &eff.atoms {
                let args: Vec<Option<Val>> = match &a.arg {
                    Some(v) if concrete(v) => vec![Some(v.clone())],
                    Some(v) if entry && f.exported => {
                        subst(v, false, &|_| vec![unknown()]).into_iter().map(Some).collect()
                    }
                    Some(_) => continue,
                    None => vec![None],
                };
                let Some(perm) = a.kind.permission() else { continue };
                for arg in args {
                    let atom = Atom { kind: a.kind, arg };
                    let pkgs = meta.via.iter().cloned().chain(std::iter::once(pkg.clone()));
                    for owner in pkgs.collect::<BTreeSet<_>>() {
                        if allows(policy.grant(&owner, perm), &atom) {
                            continue;
                        }
                        let key = (owner, perm, show_atom(&atom, &[]));
                        let better = |old: &Found| {
                            (!old.direct && meta.direct)
                                || (old.direct == meta.direct && (m, meta.span) < (old.m, old.span))
                        };
                        if found.get(&key).is_none_or(better) {
                            let fn_name = local_name(&f.name).to_string();
                            found.insert(
                                key,
                                Found { m, span: meta.span, direct: meta.direct, atom: atom.clone(), fn_name },
                            );
                        }
                    }
                }
            }
        }
    }
    if found.is_empty() {
        return Vec::new();
    }
    // one edit adds every missing permission (the same text for each diagnostic, applied once)
    let mut add: BTreeMap<(String, &'static str), Grant> = BTreeMap::new();
    for ((pkg, perm, _), f) in &found {
        let g = needed(&f.atom);
        let slot = add.entry((pkg.clone(), perm));
        match (slot, g) {
            (std::collections::btree_map::Entry::Vacant(e), g) => {
                e.insert(g);
            }
            (std::collections::btree_map::Entry::Occupied(mut e), g) => {
                let merged = match (e.get(), g) {
                    (Grant::All, _) | (_, Grant::All) => Grant::All,
                    (Grant::List(a), Grant::List(b)) => {
                        let mut xs = a.clone();
                        for x in b {
                            if !xs.contains(&x) {
                                xs.push(x);
                            }
                        }
                        Grant::List(xs)
                    }
                };
                e.insert(merged);
            }
        }
    }
    let new_text = with_grants(&policy.manifest, &add);
    let mut out = Vec::new();
    for ((pkg, perm, _), f) in found {
        let need = needed(&f.atom);
        let have = policy.grant(&pkg, perm).map_or("nothing".to_string(), |g| format!("\"{perm}\": {}", show_grant(g)));
        let message = format!(
            "`{}` {}, which the permissions of {} in {} do not allow",
            f.fn_name,
            what(&f.atom),
            pkg_name(&pkg),
            policy.path
        );
        let fix = format!(
            "add \"{perm}\": {} to {} in {} (it allows {have} now)",
            show_grant(&need),
            where_in(&pkg),
            policy.path
        );
        let mut hint = "Effects are inferred (through calls and closures); a package may do only what \"permissions\" in marmot.json allows, as Deno's --allow-read, --allow-net and so on, checked at compile time.".to_string();
        if need == Grant::All && f.atom.arg.is_some() {
            hint.push_str(" To keep the permission narrow, start the value with known text: `data/${name}` for a folder, `https://host/` for a host.");
        }
        let mut d = Diagnostic::new("MARMOT-E304", f.span, message)
            .ts("Code may read files, use the network, environment variables and other programs without any declaration.")
            .hint(hint)
            .fix(fix);
        let edit = Edit {
            span: Span::new(0, policy.text.len() as u32),
            parts: vec![crate::diag::Part::Text(new_text.clone())],
            resolves: &[],
            changes_ts: None,
            other_file: Some(Box::new(OtherFile { path: policy.path.clone(), old: policy.text.clone() })),
        };
        d = d.edit(edit);
        out.push((f.m, d));
    }
    out
}
