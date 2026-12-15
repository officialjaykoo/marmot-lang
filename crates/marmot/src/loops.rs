//! Termination of `while` and `do…while` (MARMOT-E400), Dafny-style without proofs: an integer
//! measure that is at least 0 whenever the loop condition holds and that gets smaller by at
//! least 1 on every way through the body that goes round again (the end of the body and every
//! `continue`). `break` and `return` leave the loop, so they need nothing. (For `do…while`
//! the same check works: every round after the first starts with the condition true.)
//!
//! - The measure is written as the body's first statement, `decreases(e);`, or guessed from
//!   the condition: each `a < b` / `a <= b` / `a > b` / `a >= b` / `xs.length !== 0` among
//!   the `&&`-joined parts gives one (`b - a`; Dafny guesses the same), and the sum of all of
//!   them is tried last. This approximates a linear ranking function (Podelski–Rybalchenko).
//! - "At least 0" comes from those parts of the condition (`a < b` says `b - a - 1 >= 0`) and
//!   from `.length` being at least 0 (`linear::provable`).
//! - "Drops by at least 1" follows one round of the body on every path (each `if`/`switch`
//!   branch separately), keeping each `int` variable's value as a linear form of the values at
//!   the start of the round: `i++`, `lo = mid + 1` with `const mid = lo + intDiv(hi - lo, 2)`
//!   (`intDiv(a, k)` with `k >= 2` is a value from 0 to `a - 1` when `a >= 1`; `a % b` one from
//!   0 to `b - 1`), and an array's length through `push`, `unshift`, `pop`, `shift` (one
//!   shorter when it is surely not empty), `sort`, `reverse`, `xs[i] = v`, and a string's
//!   through `s = s.slice(k)`. `if` conditions on the way add facts. A value that cannot be
//!   followed (a `?:`, a call, a change inside an inner loop) is unknown.
//! - `while (true)` needs no measure: it leaves by `break` or `return`, or, with neither, runs
//!   until the program stops (a server loop). Both are allowed.
//!
//! A loop not shown to end is a warning, not an error (the checker may miss the measure):
//! the author writes `decreases(…)` or a clearer condition. `--strict` makes it an error.

use std::collections::{BTreeMap, BTreeSet};

use crate::diag::{Diagnostic, Span};
use crate::ir::{ArrElem, BinOp, Block, Expr, ExprKind, Stmt, StmtKind, Ty, UnOp};

/// `c + Σ k·atom`; an atom is an `int` variable `v` or `xs.length`.
type Lin = crate::linear::Lin<String>;

/// Atoms are shown as they are written.
fn text(l: &Lin) -> String {
    l.show(&|a: &String| a.clone())
}

fn is_len(a: &str) -> bool {
    a.ends_with(".length")
}

fn bounded(l: &Lin, facts: &[Lin]) -> bool {
    crate::linear::provable(l, facts, &|a| is_len(a))
}

/// `decreases(e);` as the first statement of a loop body: the call.
pub fn written(body: &[Stmt]) -> Option<&Expr> {
    match body.first().map(|s| &s.kind) {
        Some(StmtKind::Expr(e)) => match &e.kind {
            ExprKind::Call { name, args, .. } if name == "decreases" && args.len() == 1 => Some(e),
            _ => None,
        },
        _ => None,
    }
}

/// `e` as a measure: a linear form over variables and lengths (no `intDiv` or `%`, whose
/// value is not one).
fn lin(e: &Expr) -> Option<Lin> {
    Path::default().eval(e).filter(plain)
}

fn plain(l: &Lin) -> bool {
    !l.terms.keys().any(|a| a.starts_with('#'))
}

/// One way through the loop body: the current values of the variables (and lengths) changed
/// or declared so far, as linear forms over the values at the start of the round (`None`:
/// unknown), and facts `f >= 0` known on the way.
#[derive(Clone, Default)]
struct Path {
    vals: BTreeMap<String, Option<Lin>>,
    facts: Vec<Lin>,
    /// Names for the unknown results of `intDiv` and `%`.
    fresh: u32,
}

impl Path {
    /// The current value of atom `a` (a variable or `xs.length`).
    fn get(&self, a: &str) -> Option<Lin> {
        match self.vals.get(a) {
            Some(v) => v.clone(),
            None => Some(Lin::atom(a.to_string())),
        }
    }

    fn know(&mut self, f: Option<Lin>) {
        if let Some(f) = f {
            if !self.facts.contains(&f) {
                self.facts.push(f);
            }
        }
    }

    fn holds(&self, l: &Lin) -> bool {
        bounded(l, &self.facts)
    }

    /// An unknown value `q` (named `#n`, never shown) of `intDiv` or `%`.
    fn opaque(&mut self) -> Lin {
        self.fresh += 1;
        Lin::atom(format!("#{}", self.fresh))
    }

    /// `e`'s current value as a linear form.
    fn eval(&mut self, e: &Expr) -> Option<Lin> {
        match &e.kind {
            ExprKind::Int(k) => Some(Lin::konst(*k)),
            ExprKind::Var(v) if e.ty == Ty::Int => self.get(v),
            ExprKind::Field(r, f) if f == "length" => match &r.kind {
                ExprKind::Var(v) => self.get(&format!("{v}.length")),
                _ => None,
            },
            ExprKind::Binary(BinOp::Add, a, b) => self.eval(a)?.add(&self.eval(b)?, 1),
            ExprKind::Binary(BinOp::Sub, a, b) => self.eval(a)?.add(&self.eval(b)?, -1),
            ExprKind::Binary(BinOp::Mul, a, b) => {
                let (a, b) = (self.eval(a)?, self.eval(b)?);
                match (a.as_const(), b.as_const()) {
                    (Some(k), _) => b.scale(k),
                    (_, Some(k)) => a.scale(k),
                    _ => None,
                }
            }
            ExprKind::Unary(UnOp::Neg, a) => self.eval(a)?.scale(-1),
            ExprKind::Call { name, args, .. } | ExprKind::StdCall { name, args, .. }
                if name == "intDiv" && args.len() == 2 =>
            {
                // `q = intDiv(a, k)`, `k >= 2`: `0 <= q <= a` when `a >= 0`, `q <= a - 1` when `a >= 1`
                let a = self.eval(&args[0])?;
                self.eval(&args[1])?.as_const().filter(|k| *k >= 2)?;
                let q = self.opaque();
                if self.holds(&a) {
                    self.know(Some(q.clone()));
                    self.know(a.add(&q, -1));
                }
                let a1 = a.add(&Lin::konst(1), -1)?;
                if self.holds(&a1) {
                    self.know(a1.add(&q, -1));
                }
                Some(q)
            }
            // `r = a % b`, `b >= 1`: `r <= b - 1`, and `0 <= r` when `a >= 0` (TS keeps a's sign)
            ExprKind::Binary(BinOp::Rem, a, b) => {
                let (a, b) = (self.eval(a)?, self.eval(b)?);
                let b1 = b.add(&Lin::konst(1), -1)?;
                if !self.holds(&b1) {
                    return None;
                }
                let r = self.opaque();
                self.know(b1.add(&r, -1));
                if self.holds(&a) {
                    self.know(Some(r.clone()));
                }
                Some(r)
            }
            _ => None,
        }
    }

    /// Adds the facts that hold when `cond` is `truth`.
    fn assume(&mut self, cond: &Expr, truth: bool) {
        match &cond.kind {
            ExprKind::Unary(UnOp::Not, x) => self.assume(x, !truth),
            ExprKind::Binary(BinOp::And, a, b) if truth => {
                self.assume(a, true);
                self.assume(b, true);
            }
            ExprKind::Binary(BinOp::Or, a, b) if !truth => {
                self.assume(a, false);
                self.assume(b, false);
            }
            ExprKind::Binary(op @ (BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge | BinOp::Eq | BinOp::Ne), a, b) => {
                let (Some(x), Some(y)) = (self.eval(a), self.eval(b)) else { return };
                let op = match (op, truth) {
                    (op, true) => *op,
                    (BinOp::Lt, false) => BinOp::Ge,
                    (BinOp::Le, false) => BinOp::Gt,
                    (BinOp::Gt, false) => BinOp::Le,
                    (BinOp::Ge, false) => BinOp::Lt,
                    (BinOp::Eq, false) => BinOp::Ne,
                    (_, false) => BinOp::Eq,
                };
                // `l - r - shift >= 0`
                let ge = |l: &Lin, r: &Lin, shift: i64| l.add(r, -1).and_then(|d| d.add(&Lin::konst(shift), -1));
                let only_len =
                    |l: &Lin| l.c == 0 && l.terms.len() == 1 && l.terms.iter().all(|(a, k)| is_len(a) && *k == 1);
                match op {
                    BinOp::Lt => self.know(ge(&y, &x, 1)),
                    BinOp::Le => self.know(ge(&y, &x, 0)),
                    BinOp::Gt => self.know(ge(&x, &y, 1)),
                    BinOp::Ge => self.know(ge(&x, &y, 0)),
                    BinOp::Eq => {
                        self.know(ge(&x, &y, 0));
                        self.know(ge(&y, &x, 0));
                    }
                    // `xs.length !== 0`: a length is never negative
                    _ => match (only_len(&x), y.as_const(), only_len(&y), x.as_const()) {
                        (true, Some(0), _, _) => self.know(ge(&x, &y, 1)),
                        (_, _, true, Some(0)) => self.know(ge(&y, &x, 1)),
                        _ => {}
                    },
                }
            }
            _ => {}
        }
    }

    /// `name = value`: the new value of `name` if it is an `int`, and of `name.length` if it
    /// is an array or string.
    fn assign(&mut self, name: &str, value: &Expr) {
        if value.ty == Ty::Int {
            let v = self.eval(value);
            self.vals.insert(name.to_string(), v);
            return;
        }
        let len = format!("{name}.length");
        let v = self.new_len(name, &len, value);
        self.vals.insert(len, v);
    }

    fn new_len(&mut self, name: &str, len: &str, value: &Expr) -> Option<Lin> {
        let me = |e: &Expr| matches!(&e.kind, ExprKind::Var(v) if v == name);
        let old = self.get(len)?;
        match &value.kind {
            // `xs.push(a, b)` → `[...xs, a, b]`, `xs.unshift(a)` → `[a, ...xs]`
            ExprKind::Array(items) => {
                let own = items.iter().filter(|i| matches!(i, ArrElem::Spread(x) if me(x))).count();
                if own != 1 || items.iter().any(|i| matches!(i, ArrElem::Spread(x) if !me(x))) {
                    return None;
                }
                old.add(&Lin::konst(i64::try_from(items.len() - 1).ok()?), 1)
            }
            // shorter by one when surely not empty
            ExprKind::StdCall { name: f, args, .. } if (f == "#arr.pop" || f == "#arr.shift") && args.len() == 1 => {
                let shorter = old.add(&Lin::konst(1), -1)?;
                (me(&args[0]) && self.holds(&shorter)).then_some(shorter)
            }
            ExprKind::Method { recv, name: f, args, .. } if me(recv) => match (f.as_str(), &args[..]) {
                ("toSorted" | "toReversed" | "with", _) => Some(old),
                // `s.slice(k)`: shorter by `k` when it is at least that long
                ("slice" | "substring", [k]) => {
                    let k = self.eval(k)?.as_const().filter(|k| *k >= 0)?;
                    let shorter = old.add(&Lin::konst(k), -1)?;
                    self.holds(&shorter).then_some(shorter)
                }
                // `s.slice(0, -k)` and `s.slice(0, s.length - k)`: shorter by `k` when it is at least that long
                ("slice", [a, b]) if self.eval(a)?.as_const() == Some(0) => {
                    let end = self.eval(b)?;
                    let k = match end.as_const() {
                        Some(c) if c < 0 => -c,
                        _ => old.add(&end, -1)?.as_const().filter(|k| *k >= 1)?,
                    };
                    let shorter = old.add(&Lin::konst(k), -1)?;
                    self.holds(&shorter).then_some(shorter)
                }
                _ => None,
            },
            _ => None,
        }
    }

    /// Everything a block assigns becomes unknown (an inner loop: any number of rounds).
    fn forget(&mut self, body: &[Stmt]) {
        let mut names = BTreeSet::new();
        assigned(body, &mut names);
        for n in names {
            self.vals.insert(format!("{n}.length"), None);
            self.vals.insert(n, None);
        }
    }
}

/// The names a block assigns, inner loops included.
fn assigned(b: &[Stmt], out: &mut BTreeSet<String>) {
    for s in b {
        match &s.kind {
            StmtKind::Assign { name, .. } => {
                out.insert(name.clone());
            }
            StmtKind::If { then, els, .. } => {
                assigned(then, out);
                if let Some(e) = els {
                    assigned(e, out);
                }
            }
            StmtKind::Switch { cases, default, .. } => {
                for c in cases {
                    assigned(&c.body, out);
                }
                if let Some(d) = default {
                    assigned(d, out);
                }
            }
            StmtKind::ForOf { body, .. } | StmtKind::ForRange { body, .. } | StmtKind::While { body, .. } => {
                assigned(body, out)
            }
            StmtKind::Try { body, catch, finally } => {
                assigned(body, out);
                if let Some(c) = catch {
                    assigned(&c.body, out);
                }
                if let Some(f) = finally {
                    assigned(f, out);
                }
            }
            StmtKind::Let { .. }
            | StmtKind::Return(_)
            | StmtKind::Break
            | StmtKind::Continue
            | StmtKind::Expr(_)
            | StmtKind::Throw(_) => {}
        }
    }
}

/// The names a block declares (`let`, `const`, loop variables), inner blocks included.
fn declared(b: &[Stmt], out: &mut BTreeSet<String>) {
    for s in b {
        match &s.kind {
            StmtKind::Let { name, .. } => {
                out.insert(name.clone());
            }
            StmtKind::If { then, els, .. } => {
                declared(then, out);
                if let Some(e) = els {
                    declared(e, out);
                }
            }
            StmtKind::Switch { cases, default, .. } => {
                for c in cases {
                    declared(&c.body, out);
                }
                if let Some(d) = default {
                    declared(d, out);
                }
            }
            StmtKind::ForOf { pat, body, .. } => {
                match pat {
                    crate::ir::ForPat::One(x) => out.insert(x.clone()),
                    crate::ir::ForPat::Pair(k, v) => out.insert(k.clone()) | out.insert(v.clone()),
                };
                declared(body, out);
            }
            StmtKind::ForRange { var, body, .. } => {
                out.insert(var.clone());
                declared(body, out);
            }
            StmtKind::While { body, .. } => declared(body, out),
            StmtKind::Try { body, catch, finally } => {
                declared(body, out);
                if let Some(c) = catch {
                    out.insert(c.name.clone());
                    declared(&c.body, out);
                }
                if let Some(f) = finally {
                    declared(f, out);
                }
            }
            StmtKind::Assign { .. }
            | StmtKind::Return(_)
            | StmtKind::Break
            | StmtKind::Continue
            | StmtKind::Expr(_)
            | StmtKind::Throw(_) => {}
        }
    }
}

/// More ways through one round than this are not followed (the loop is then not shown).
const MAX_PATHS: usize = 256;

/// How a block ends: the paths falling through its end, and (inside a `switch`) those leaving
/// the `switch` by `break`.
#[derive(Default)]
struct Flow {
    fall: Vec<Path>,
    brk: Vec<Path>,
}

struct Walk<'a> {
    m: &'a Lin,
    shown: &'a str,
}

/// Why the measure is not shown to decrease, and where.
type Fail = (Span, String);

impl Walk<'_> {
    /// Runs `b` from each of `paths`.
    fn block(&self, b: &[Stmt], mut paths: Vec<Path>, in_switch: bool) -> Result<Flow, Fail> {
        let mut flow = Flow::default();
        // names declared here go out of scope at the end (they may shadow outer ones)
        let mut decl = BTreeSet::new();
        for s in b {
            if let StmtKind::Let { name, .. } = &s.kind {
                decl.insert(name.clone());
            }
        }
        let outer: Vec<(String, Option<Option<Lin>>)> = match paths.first() {
            Some(p) => decl.iter().map(|n| (n.clone(), p.vals.get(n).cloned())).collect(),
            None => Vec::new(),
        };
        for s in b {
            if paths.is_empty() {
                break;
            }
            if paths.len() > MAX_PATHS {
                return Err((s.span, "the loop body has too many branches to follow".into()));
            }
            match &s.kind {
                StmtKind::Let { name, value, .. } | StmtKind::Assign { name, value, .. } => {
                    for p in &mut paths {
                        p.assign(name, value);
                    }
                }
                StmtKind::If { cond, then, els } => {
                    let (mut yes, mut no) = (paths.clone(), paths);
                    yes.iter_mut().for_each(|p| p.assume(cond, true));
                    no.iter_mut().for_each(|p| p.assume(cond, false));
                    let a = self.block(then, yes, in_switch)?;
                    let b = match els {
                        Some(e) => self.block(e, no, in_switch)?,
                        None => Flow { fall: no, brk: Vec::new() },
                    };
                    flow.brk.extend(a.brk.into_iter().chain(b.brk));
                    paths = a.fall.into_iter().chain(b.fall).collect();
                }
                StmtKind::Switch { cases, default, .. } => {
                    let mut next = Vec::new();
                    for body in cases.iter().map(|c| &c.body).chain(default) {
                        let f = self.block(body, paths.clone(), true)?;
                        next.extend(f.fall.into_iter().chain(f.brk));
                    }
                    if default.is_none() {
                        next.extend(paths);
                    }
                    paths = next;
                }
                StmtKind::ForOf { body, .. } | StmtKind::ForRange { body, .. } | StmtKind::While { body, .. } => {
                    paths.iter_mut().for_each(|p| p.forget(body));
                }
                StmtKind::Continue => {
                    for p in &paths {
                        self.check_end(p, s.span, "where `continue` goes round again")?;
                    }
                    paths = Vec::new();
                }
                StmtKind::Break if in_switch => flow.brk.append(&mut paths),
                StmtKind::Break | StmtKind::Return(_) | StmtKind::Throw(_) => paths = Vec::new(),
                // an exception may leave `body` anywhere: not followed (the loop is not shown)
                StmtKind::Try { .. } => {
                    return Err((s.span, "the loop body has a `try` statement, which is not followed".into()))
                }
                StmtKind::Expr(_) => {}
            }
        }
        flow.fall = paths;
        for p in flow.fall.iter_mut().chain(flow.brk.iter_mut()) {
            for (n, v) in &outer {
                match v {
                    Some(v) => p.vals.insert(n.clone(), v.clone()),
                    None => p.vals.remove(n),
                };
            }
        }
        Ok(flow)
    }

    /// At a way round again: the measure now is at least 1 below its value at the start.
    fn check_end(&self, p: &Path, span: Span, at: &str) -> Result<(), Fail> {
        let mut now = Lin::konst(self.m.c);
        for (a, k) in &self.m.terms {
            let Some(v) = p.get(a) else {
                let what = match a.strip_suffix(".length") {
                    Some(x) => format!("the length of `{x}`"),
                    None => format!("`{a}`"),
                };
                return Err((span, format!("{at}, cannot follow how {what} changed (measure `{}`)", self.shown)));
            };
            now = v.scale(*k).and_then(|v| now.add(&v, 1)).ok_or((span, "number too large".to_string()))?;
        }
        let drop = self.m.add(&now, -1).and_then(|d| d.add(&Lin::konst(1), -1));
        if drop.is_some_and(|d| p.holds(&d)) {
            return Ok(());
        }
        Err((span, format!("{at}, `{}` may not have decreased", self.shown)))
    }
}

/// Checks one measure; `Ok` when it is shown, else where and why not.
fn try_measure(m: &Lin, shown: &str, start: &Path, body: &[Stmt], span: Span) -> Result<(), Fail> {
    let mut decl = BTreeSet::new();
    declared(body, &mut decl);
    for a in m.terms.keys() {
        let v = a.strip_suffix(".length").unwrap_or(a);
        if decl.contains(v) {
            return Err((span, format!("`{v}` is declared again inside the loop")));
        }
    }
    if !start.holds(m) {
        return Err((span, format!("cannot show that `{shown}` is at least 0 while the condition holds")));
    }
    let w = Walk { m, shown };
    for p in w.block(body, vec![start.clone()], false)?.fall {
        w.check_end(&p, span, "at the end of the body")?;
    }
    Ok(())
}

/// What [`check`] found about one loop.
pub enum Verdict {
    /// It ends (or is an intended endless `while (true)`): why, for the editor's hover.
    Ends(String),
    /// Not shown to end: a warning, or an error for a `decreases(…)` that cannot be read.
    NotShown(Diagnostic),
}

/// Checks the loop `while (cond) body` (or `do body while (cond)`) at `span`.
pub fn check(cond: &Expr, body: &Block, do_while: bool, span: Span) -> Verdict {
    let kw = if do_while { "do…while" } else { "while" };
    let written = written(body);
    match (&cond.kind, written) {
        (ExprKind::Bool(false), _) if do_while => return Verdict::Ends("ends: the body runs once".into()),
        (ExprKind::Bool(false), _) => return Verdict::Ends("ends: the body never runs".into()),
        (ExprKind::Bool(true), None) => {
            return Verdict::Ends(if crate::flow::loop_can_leave(body) {
                format!("{kw} (true): leaves by break or return (not checked to end)")
            } else {
                format!("{kw} (true) without break or return: runs until the program stops")
            })
        }
        _ => {}
    }
    // a round starts with the condition true (for `do…while`: every round after the first)
    let mut start = Path::default();
    start.assume(cond, true);
    let fs = start.facts.clone();
    if let Some(e) = written {
        let arg = match &e.kind {
            ExprKind::Call { args, .. } => &args[0],
            _ => e,
        };
        let Some(m) = lin(arg) else {
            return Verdict::NotShown(Diagnostic::new("MARMOT-E400", e.span, "cannot read the measure of decreases(…)")
                .hint("Use only int local variables, `.length` of a local and integer literals, combined with +, - and integer multiples.")
                .fix("decreases(n - i);"));
        };
        let shown = text(&m);
        return match try_measure(&m, &shown, &start, body, span) {
            Ok(()) => Verdict::Ends(format!("ends: decreases({shown}) is at least 0 while the loop runs and drops each time round")),
            Err((at, why)) => Verdict::NotShown(warning(at, &why, Some(&shown))
                .hint("This is a warning: the program still builds (`--strict` makes it an error). The written value must be at least 0 by the condition and drop by at least 1 on every way round the loop.")),
        };
    }
    let mut cands: Vec<Lin> = fs.iter().filter(|m| !m.terms.is_empty() && plain(m)).cloned().collect();
    if cands.len() > 1 {
        cands.extend(cands.iter().try_fold(Lin::konst(0), |acc, f| acc.add(f, 1)));
    }
    let mut first: Option<(Fail, String)> = None;
    for m in &cands {
        // a fact `n - i - 1 >= 0` is shown as the measure `n - i`
        let shown = m.add(&Lin::konst(1), 1).map(|x| text(&x)).unwrap_or_else(|| text(m));
        match try_measure(m, &shown, &start, body, span) {
            Ok(()) => {
                return Verdict::Ends(format!(
                    "ends: `{shown}` is at least 0 while the loop runs and drops each time round"
                ))
            }
            Err(f) => {
                first.get_or_insert((f, shown));
            }
        }
    }
    Verdict::NotShown(match first {
        Some(((at, why), shown)) => warning(at, &why, Some(&shown)).hint(
            "This is a warning: the program still builds (`--strict` makes it an error). The decreasing value was guessed from the comparisons in the condition. If another value decreases, write decreases(value); as the first statement of the body.",
        ),
        None => warning(span, "the condition has no `<`, `<=`, `>` or `>=` between integers to take a decreasing value from", None).hint(
            "This is a warning: the program still builds (`--strict` makes it an error). Compare integers in the condition (while (i < n)), or write the decreasing value as the first statement of the body: decreases(value);. A loop meant to run until the program stops is written while (true).",
        ),
    })
}

fn warning(at: Span, why: &str, measure: Option<&str>) -> Diagnostic {
    Diagnostic::new("MARMOT-E400", at, format!("cannot show that this loop ends: {why}"))
        .ts("Loops until the condition is false, even if that never happens.")
        .fix(match measure {
            Some(m) => format!("decreases({m});  (as the first statement of the loop body)"),
            None => "while (i < n) { …; i++; }  or  decreases(value); as the first statement of the loop body".into(),
        })
        .warn()
}
