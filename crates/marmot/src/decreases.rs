//! Termination of self-recursive functions (MARMOT-E405), Dafny-style but without proofs: every
//! call of a function to itself must make one measure strictly smaller, the same measure for
//! all of the function's self-calls:
//!
//! - structural: the argument for some parameter `p` is a proper part of `p` (a field path, a
//!   field of `p` narrowed by `switch`/`if`, an `Option`'s `.value`, an element of an array
//!   inside `p` reached by `for…of` or by an array method's arrow function). Values are
//!   immutable and acyclic, so a part is always smaller.
//! - linear: an integer measure over the parameters (`n`, `xs.length`, `hi - lo`, or the one
//!   written with `decreases(…)` as the body's first statement) that is at least 0 where the
//!   call happens (from the conditions on the way to it) and smaller by at least 1 with the
//!   call's arguments. `xs.slice(k)` is `xs.length - k` when `xs.length >= k`; `intDiv(x, k)`
//!   (k ≥ 2) is `0..x - 1` when `x >= 1`; `x % y` is at most `y - 1` when `y >= 1`.
//!
//! Anything not understood counts as not shown (the safe side): the author adds a condition
//! or a `decreases(…)` measure.

use std::collections::{HashMap, HashSet};

use crate::diag::{Diagnostic, Span};
use crate::ir::{ArrElem, BinOp, Block, Expr, ExprKind, FnDef, LambdaBody, RecField, Stmt, StmtKind, Ty, UnOp};

/// A value the linear measures speak of.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Atom {
    /// An `int` parameter.
    Param(String),
    /// `.length` of an array or string parameter.
    Len(String),
    /// `intDiv(x, k)` or `x % y` in a `const` or an argument (its start offset and text): an
    /// unknown number with facts (`0 <= q`, `q <= x - 1`) recorded where it is computed.
    Div(u32, String),
}

/// `c + Σ k·atom`.
type Lin = crate::linear::Lin<Atom>;

/// What a local name stands for.
#[derive(Clone)]
struct Local {
    /// `(parameter, proper part)`: the value is the parameter or a part of it.
    part: Option<(String, bool)>,
    /// Its value as a linear form (an `int` `const`).
    lin: Option<Lin>,
}

struct Ctx<'a> {
    f: &'a FnDef,
    /// The functions whose calls count: `f` itself, or the whole group of mutually recursive
    /// functions.
    group: HashSet<String>,
    /// Parameter name → its position and type.
    params: HashMap<String, (usize, Ty)>,
    calls: Vec<Call>,
    /// Where `decreases(…)` is called.
    written: Vec<Span>,
}

/// One self-call: the argument expressions and what was known there.
struct Call {
    span: Span,
    /// The function called (a name as calls spell it).
    callee: String,
    args: Vec<Expr>,
    /// Facts `lin >= 0` on the way to the call.
    facts: Vec<Lin>,
    env: HashMap<String, Local>,
}

/// The diagnostics for `f` (empty when it does not call itself or every self-call decreases).
/// `me` is the name calls use for `f` (qualified with its module).
pub fn check(f: &FnDef, me: &str) -> Vec<Diagnostic> {
    let group: HashSet<String> = HashSet::from([me.to_string()]);
    let mut cx = Ctx {
        f,
        group: group.clone(),
        params: f.params.iter().enumerate().map(|(i, p)| (p.name.clone(), (i, p.ty.clone()))).collect(),
        calls: Vec::new(),
        written: Vec::new(),
    };
    let mut env: HashMap<String, Local> = HashMap::new();
    for p in &f.params {
        env.insert(p.name.clone(), Local { part: Some((p.name.clone(), false)), lin: None });
    }
    let mut out = Vec::new();
    // `decreases(e);` as the first statement
    let mut written: Option<(Lin, String)> = None;
    let mut first = None;
    if let Some(StmtKind::Expr(e)) = f.body.first().map(|s| &s.kind) {
        if let ExprKind::Call { name, args, .. } = &e.kind {
            if name == "decreases" {
                first = Some(e.span);
                let shown = args.first().map(show).unwrap_or_default();
                match args.first().and_then(|a| lin_param(&cx, &env, a)) {
                    Some(l) => written = Some((l, shown)),
                    None => out.push(
                        Diagnostic::new("MARMOT-E405", e.span, format!("cannot read the measure of decreases({shown})"))
                            .hint("Use only parameters, `.length` and integer literals, combined with +, - and integer multiples.")
                            .fix("decreases(hi - lo)"),
                    ),
                }
            }
        }
    }
    walk_block(&mut cx, &f.body, &[], &mut env);
    for span in cx.written.iter().filter(|s| Some(**s) != first) {
        out.push(
            Diagnostic::new(
                "MARMOT-E405",
                *span,
                "decreases(…) may only be the first statement of a function or loop body",
            )
            .hint("Write one measure per function or loop, as the statement right after `{`.")
            .fix("function f(lo: int, hi: int): int {\n  decreases(hi - lo);\n  …\n}"),
        );
    }
    if cx.calls.is_empty() || !out.is_empty() {
        return out;
    }
    let fails = unshown(&cx, written);
    if fails.is_empty() {
        return out;
    }
    // Not shown is a warning (the checker may miss a measure), unless no path can return
    // without calling the function again: then it never ends, whatever the measure.
    if always_recurses(&f.body, &group) {
        let first = &fails[0];
        out.push(
            Diagnostic::new(
                "MARMOT-E405",
                first.span,
                format!("every path through `{}` calls it again, so it can never return ({})", f.name, first.message),
            )
            .ts("TS accepts recursion that never ends (stack overflow).")
            .hint("Add a path that returns without calling the function again (a base case), checked before the recursive call.")
            .fix("if (n <= 0) { return 0; }"),
        );
    } else {
        out.extend(fails.into_iter().map(Diagnostic::warn));
    }
    out
}

/// The self-calls no measure is shown for (empty when one measure fits them all).
fn unshown(cx: &Ctx, written: Option<(Lin, String)>) -> Vec<Diagnostic> {
    let f = cx.f;
    let mut out = Vec::new();
    if let Some((m, shown)) = written {
        for c in &cx.calls {
            if let Err(why) = linear_ok(cx, &m, c) {
                out.push(
                    Diagnostic::new(
                        "MARMOT-E405",
                        c.span,
                        format!(
                            "cannot show that decreases({shown}) decreases at the recursive call `{}`: {why}",
                            call_text(f, c)
                        ),
                    )
                    .hint("The measure must drop by at least 1 at every call and be at least 0 where the call is made (shown by the conditions before it).")
                    .fix("if (hi <= lo) { return …; }"),
                );
            }
        }
        return out;
    }
    // one measure for every self-call
    for i in 0..f.params.len() {
        if cx.calls.iter().all(|c| structural(cx, i, c)) {
            return out;
        }
    }
    let cands = candidates(cx);
    if cands.iter().any(|m| cx.calls.iter().all(|c| linear_ok(cx, m, c).is_ok())) {
        return out;
    }
    // the first call no measure fits, else: calls disagree
    let fits = |c: &Call| {
        (0..f.params.len()).any(|i| structural(cx, i, c)) || cands.iter().any(|m| linear_ok(cx, m, c).is_ok())
    };
    match cx.calls.iter().find(|c| !fits(c)) {
        Some(c) => {
            let reasons: Vec<String> =
                f.params.iter().enumerate().map(|(i, p)| format!("`{}`: {}", p.name, why_not(cx, i, c))).collect();
            out.push(
                Diagnostic::new(
                    "MARMOT-E405",
                    c.span,
                    format!("cannot show a decreasing argument at the recursive call `{}`: {}", call_text(f, c), reasons.join("; ")),
                )
                .ts("TS accepts recursion that never ends (stack overflow).")
                .hint("One argument must get smaller every time: a field or child of a parameter, `n - 1` guarded by a condition (after `if (n <= 0) return …;`), or `xs.slice(1)` after a length check. If the checker cannot find it, write `decreases(measure);` as the first statement of the body.")
                .fix("if (n <= 0) { return 0; }  or  decreases(hi - lo);"),
            );
        }
        None => {
            let c = &cx.calls[0];
            out.push(
                Diagnostic::new(
                    "MARMOT-E405",
                    c.span,
                    format!(
                        "the recursive calls of `{}` decrease different arguments: all calls need the same measure",
                        f.name
                    ),
                )
                .hint("Write a measure that decreases at every self-call as the first statement of the body: `decreases(measure);`.")
                .fix("decreases(a + b);"),
            );
        }
    }
    out
}

// ---------- functions that call each other ----------

/// The measure shared by a group of mutually recursive functions: a parameter position, so
/// the same measure applies in every function.
#[derive(Clone, Copy, Debug)]
enum Measure {
    /// The argument at this position is a proper part of the parameter (a smaller value).
    Part(usize),
    /// The `int` at this position gets smaller (and stays at least 0).
    Value(usize),
    /// The length of the string or array at this position gets smaller.
    Length(usize),
}

/// Termination of functions that call each other (`members`: qualified name and definition of
/// each function of one cycle in the call graph). One parameter position has to get smaller at
/// every call from a member to a member, and the measure for that position is the same in all
/// functions (`isEven(n)` calls `isOdd(n - 1)` after `n === 0`; `sumTree(t)` calls
/// `sumForest(t.kids)`). Each diagnostic comes with the index of its member.
pub fn check_group(members: &[(String, &FnDef)]) -> Vec<(usize, Diagnostic)> {
    let group: HashSet<String> = members.iter().map(|(n, _)| n.clone()).collect();
    let mut ctxs: Vec<Ctx> = Vec::new();
    for (_, f) in members {
        let mut cx = Ctx {
            f,
            group: group.clone(),
            params: f.params.iter().enumerate().map(|(i, p)| (p.name.clone(), (i, p.ty.clone()))).collect(),
            calls: Vec::new(),
            written: Vec::new(),
        };
        let mut env: HashMap<String, Local> = HashMap::new();
        for p in &f.params {
            env.insert(p.name.clone(), Local { part: Some((p.name.clone(), false)), lin: None });
        }
        walk_block(&mut cx, &f.body, &[], &mut env);
        ctxs.push(cx);
    }
    let width = members.iter().map(|(_, f)| f.params.len()).min().unwrap_or(0);
    let mut measures: Vec<Measure> = Vec::new();
    for i in 0..width {
        measures.push(Measure::Part(i));
        measures.push(Measure::Value(i));
        measures.push(Measure::Length(i));
    }
    let fits = |m: Measure, cx: &Ctx, c: &Call| -> bool {
        let i = match m {
            Measure::Part(i) | Measure::Value(i) | Measure::Length(i) => i,
        };
        let Some(p) = cx.f.params.get(i) else { return false };
        if c.args.len() <= i {
            return false;
        }
        match m {
            Measure::Part(_) => structural(cx, i, c),
            Measure::Value(_) => p.ty == Ty::Int && linear_ok(cx, &Lin::atom(Atom::Param(p.name.clone())), c).is_ok(),
            Measure::Length(_) => {
                matches!(p.ty, Ty::Str | Ty::Array(_))
                    && linear_ok(cx, &Lin::atom(Atom::Len(p.name.clone())), c).is_ok()
            }
        }
    };
    if measures.iter().any(|m| ctxs.iter().all(|cx| cx.calls.iter().all(|c| fits(*m, cx, c)))) {
        return Vec::new();
    }
    let names: Vec<&str> =
        members.iter().map(|(n, _)| n.rsplit_once(crate::ir::QUAL).map_or(n.as_str(), |(_, l)| l)).collect();
    let mut out = Vec::new();
    let mut disagreement_reported = false;
    for (k, cx) in ctxs.iter().enumerate() {
        // the group never ends when no path of any member returns without calling a member
        let never_returns = ctxs.iter().all(|c| !c.calls.is_empty() && always_recurses(&c.f.body, &group));
        // the first call no measure fits, else the first call (the measures disagree between calls)
        let bad = cx.calls.iter().find(|c| !measures.iter().any(|m| fits(*m, cx, c))).or_else(|| cx.calls.first());
        let Some(c) = bad else { continue };
        let all_fit_somewhere = cx.calls.iter().all(|c| measures.iter().any(|m| fits(*m, cx, c)));
        // report where a call fits nothing, and (once per group) the disagreement between measures
        if all_fit_somewhere && disagreement_reported && !never_returns {
            continue;
        }
        disagreement_reported |= all_fit_somewhere;
        let d = if all_fit_somewhere {
            Diagnostic::new(
                "MARMOT-E405",
                c.span,
                format!("the functions {} call each other, but no one parameter position gets smaller in every call", names.join(", ")),
            )
        } else {
            let reasons: Vec<String> = cx
                .f
                .params
                .iter()
                .enumerate()
                .map(|(i, p)| format!("`{}`: {}", p.name, why_not(cx, i, c)))
                .collect();
            Diagnostic::new(
                "MARMOT-E405",
                c.span,
                format!(
                    "cannot show a decreasing argument at the call `{}` between the mutually recursive functions {}: {}",
                    call_text(cx.f, c),
                    names.join(", "),
                    reasons.join("; ")
                ),
            )
        }
        .ts("TS accepts recursion that never ends (stack overflow).")
        .hint("For functions that call each other, the same parameter position (`n`, `xs.length`, or a field or child of the parameter) must get smaller in every call between them, checked after a base case such as `if (n <= 0) return …;`.")
        .fix("if (n === 0) { return true; }  …  return isOdd(n - 1);");
        out.push((k, if never_returns { d } else { Diagnostic::warn(d) }));
    }
    out
}

// ---------- recursion that can never end ----------

/// No path through the body returns without first calling `me` (outside arrow functions,
/// and only where the call surely runs: not behind `&&`, `||`, `?:` or inside a loop body).
fn always_recurses(body: &Block, me: &HashSet<String>) -> bool {
    !returns_plain(body, false, me)
}

/// Whether some path through `b`, entered with `called` (a self-call surely made already),
/// returns or runs off the end without a self-call. Paths that leave by `break`/`continue`
/// count as returning plainly (the safe side).
fn returns_plain(b: &[Stmt], mut called: bool, me: &HashSet<String>) -> bool {
    for s in b {
        match &s.kind {
            StmtKind::Let { value: e, .. } | StmtKind::Assign { value: e, .. } | StmtKind::Expr(e) => {
                called |= calls(e, me);
            }
            // a `throw` ends the function without returning: like a `return`, a way out
            StmtKind::Return(e) | StmtKind::Throw(e) => return !(called || calls(e, me)),
            StmtKind::Break | StmtKind::Continue => return !called,
            // a call in `body` may throw to `catch` before any self-call: the safe side
            StmtKind::Try { body, catch, finally } => {
                if returns_plain(body, called, me)
                    || catch.as_ref().is_some_and(|c| returns_plain(&c.body, called, me))
                    || finally.as_ref().is_some_and(|f| returns_plain(f, called, me))
                {
                    return true;
                }
            }
            StmtKind::If { cond, then, els } => {
                called |= calls(cond, me);
                let t = returns_plain(then, called, me);
                let e = match els {
                    Some(e) => returns_plain(e, called, me),
                    None => false,
                };
                if t || e {
                    return true;
                }
                // both sides fall through only after a self-call, or leave
                called |=
                    falls_after_call(then, called, me) && els.as_ref().is_some_and(|e| falls_after_call(e, called, me));
            }
            StmtKind::Switch { on, cases, default } => {
                called |= calls(on, me);
                let bodies = cases.iter().map(|c| &c.body).chain(default);
                if bodies.into_iter().any(|x| returns_plain(x, called, me)) {
                    return true;
                }
            }
            StmtKind::ForOf { iter: e, body, .. } | StmtKind::While { cond: e, body, .. } => {
                called |= calls(e, me);
                if returns_plain(body, called, me) {
                    return true;
                }
            }
            StmtKind::ForRange { start, end, body, .. } => {
                called |= calls(start, me) || calls(end, me);
                if returns_plain(body, called, me) {
                    return true;
                }
            }
        }
    }
    !called
}

/// The block surely calls `me` if it runs to its end.
fn falls_after_call(b: &[Stmt], called: bool, me: &HashSet<String>) -> bool {
    called
        || b.iter().any(|s| match &s.kind {
            StmtKind::Let { value: e, .. } | StmtKind::Assign { value: e, .. } | StmtKind::Expr(e) => calls(e, me),
            _ => false,
        })
}

/// `e` surely calls `me` when evaluated.
fn calls(e: &Expr, me: &HashSet<String>) -> bool {
    let all = |xs: &[Expr]| xs.iter().any(|x| calls(x, me));
    match &e.kind {
        ExprKind::Call { name, args, .. } => me.contains(name) || all(args),
        ExprKind::StdCall { args, .. } => all(args),
        ExprKind::Method { recv, args, .. } => calls(recv, me) || all(args),
        ExprKind::Binary(BinOp::And | BinOp::Or, a, _) | ExprKind::Cond(a, _, _) => calls(a, me),
        ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) => calls(a, me) || calls(b, me),
        ExprKind::Unary(_, x) | ExprKind::Field(x, _) => calls(x, me),
        ExprKind::Template { exprs, .. } => all(exprs),
        ExprKind::Record(fs) => fs.iter().any(|f| match f {
            RecField::Field(_, x) | RecField::Spread(x) => calls(x, me),
        }),
        ExprKind::Array(items) => items.iter().any(|i| match i {
            ArrElem::Item(x) | ArrElem::Spread(x) => calls(x, me),
        }),
        ExprKind::Lambda { .. } | ExprKind::FnValue { .. } => false,
        ExprKind::Apply { callee, args } => calls(callee, me) || all(args),
        ExprKind::Closure { captures, .. } => all(captures),
        ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Str(_) | ExprKind::Bool(_) => false,
        ExprKind::Regex { .. } | ExprKind::Var(_) => false,
    }
}

// ---------- walking the body ----------

fn walk_block(cx: &mut Ctx, b: &[Stmt], facts: &[Lin], env: &mut HashMap<String, Local>) {
    let mut facts = facts.to_vec();
    let mark = env.clone();
    for s in b {
        match &s.kind {
            StmtKind::Let { name, rebindable, value, .. } => {
                walk_expr(cx, value, &facts, env);
                let local = if *rebindable {
                    Local { part: None, lin: None }
                } else {
                    let mut more = Vec::new();
                    let lin = lin_def(cx, env, value, &facts, &mut more);
                    facts.extend(more);
                    Local { part: part_of(env, value), lin }
                };
                env.insert(name.clone(), local);
            }
            StmtKind::Assign { name, value, .. } => {
                walk_expr(cx, value, &facts, env);
                env.insert(name.clone(), Local { part: None, lin: None });
            }
            StmtKind::If { cond, then, els } => {
                walk_expr(cx, cond, &facts, env);
                let (yes, no) = (cond_facts(cx, env, cond, true), cond_facts(cx, env, cond, false));
                walk_block(cx, then, &[facts.clone(), yes.clone()].concat(), &mut env.clone());
                if let Some(e) = els {
                    walk_block(cx, e, &[facts.clone(), no.clone()].concat(), &mut env.clone());
                }
                // after `if (c) { … return; }` the rest runs only when `c` is false
                if exits(then) {
                    facts.extend(no);
                } else if els.as_ref().is_some_and(exits) {
                    facts.extend(yes);
                }
            }
            StmtKind::Switch { on, cases, default } => {
                walk_expr(cx, on, &facts, env);
                for c in cases {
                    walk_block(cx, &c.body, &facts, &mut env.clone());
                }
                if let Some(d) = default {
                    walk_block(cx, d, &facts, &mut env.clone());
                }
            }
            StmtKind::ForOf { pat, iter, body } => {
                walk_expr(cx, iter, &facts, env);
                let mut inner = env.clone();
                let elem = part_of(env, iter).map(|(p, _)| (p, true));
                match pat {
                    crate::ir::ForPat::One(x) => {
                        inner.insert(x.clone(), Local { part: elem, lin: None });
                    }
                    crate::ir::ForPat::Pair(k, v) => {
                        inner.insert(k.clone(), Local { part: None, lin: None });
                        inner.insert(v.clone(), Local { part: elem, lin: None });
                    }
                }
                walk_block(cx, body, &facts, &mut inner);
            }
            StmtKind::ForRange { var, start, end, body } => {
                walk_expr(cx, start, &facts, env);
                walk_expr(cx, end, &facts, env);
                let mut inner = env.clone();
                inner.insert(var.clone(), Local { part: None, lin: None });
                walk_block(cx, body, &facts, &mut inner);
            }
            StmtKind::While { cond, body, do_while } => {
                walk_expr(cx, cond, &facts, env);
                // the loop's own `decreases(…)` (its first statement) is checked by `loops.rs`
                let skip = usize::from(crate::loops::written(body).is_some());
                // `cond` speaks only of parameters and constants here, which the body cannot
                // change: it holds whenever a `while` body runs
                let yes = if *do_while { Vec::new() } else { cond_facts(cx, env, cond, true) };
                walk_block(cx, &body[skip..], &[facts.clone(), yes].concat(), &mut env.clone());
            }
            StmtKind::Return(e) | StmtKind::Expr(e) | StmtKind::Throw(e) => walk_expr(cx, e, &facts, env),
            StmtKind::Try { body, catch, finally } => {
                walk_block(cx, body, &facts, &mut env.clone());
                if let Some(c) = catch {
                    let mut inner = env.clone();
                    inner.insert(c.name.clone(), Local { part: None, lin: None });
                    walk_block(cx, &c.body, &facts, &mut inner);
                }
                if let Some(f) = finally {
                    walk_block(cx, f, &facts, &mut env.clone());
                }
            }
            StmtKind::Break | StmtKind::Continue => {}
        }
    }
    *env = mark;
}

/// The block always leaves the function (ends in `return`, or an `if` whose two sides do).
fn exits(b: &Block) -> bool {
    match b.last().map(|s| &s.kind) {
        Some(StmtKind::Return(_) | StmtKind::Throw(_)) => true,
        Some(StmtKind::If { then, els: Some(e), .. }) => exits(then) && exits(e),
        Some(StmtKind::Switch { cases, default, .. }) => {
            cases.iter().all(|c| exits(&c.body)) && default.as_ref().is_none_or(exits)
        }
        _ => false,
    }
}

/// Array methods whose arrow function gets the elements (the element is the last parameter
/// for `reduce`, the first otherwise).
const ELEM_METHODS: &[&str] =
    &["map", "filter", "some", "every", "find", "findLast", "findIndex", "findLastIndex", "flatMap", "toSorted"];

fn walk_expr(cx: &mut Ctx, e: &Expr, facts: &[Lin], env: &HashMap<String, Local>) {
    match &e.kind {
        ExprKind::Call { name, args, .. } => {
            for a in args {
                walk_expr(cx, a, facts, env);
            }
            if name == "decreases" {
                cx.written.push(e.span);
            }
            if cx.group.contains(name) {
                cx.calls.push(Call {
                    span: e.span,
                    callee: name.clone(),
                    args: args.clone(),
                    facts: facts.to_vec(),
                    env: env.clone(),
                });
            }
        }
        ExprKind::Method { recv, name, args, .. } => {
            walk_expr(cx, recv, facts, env);
            let elem = part_of(env, recv).map(|(p, _)| (p, true));
            for a in args {
                if let ExprKind::Lambda { params, body, .. } = &a.kind {
                    let mut inner = env.clone();
                    for (k, lp) in params.iter().enumerate() {
                        let is_elem = match name.as_str() {
                            "reduce" | "reduceRight" => k == 1,
                            "toSorted" => true,
                            n if ELEM_METHODS.contains(&n) => k == 0,
                            _ => false,
                        };
                        let part = if is_elem { elem.clone() } else { None };
                        inner.insert(lp.name.clone(), Local { part, lin: None });
                    }
                    walk_lambda(cx, body, facts, &inner);
                } else {
                    walk_expr(cx, a, facts, env);
                }
            }
        }
        ExprKind::StdCall { name, args, .. } => {
            // `list.map(xs, (x) => …)`, `list.filter`, `list.fold(xs, init, (acc, x) => …)`
            let elem = args.first().and_then(|a| part_of(env, a)).map(|(p, _)| (p, true));
            for a in args {
                if let ExprKind::Lambda { params, body, .. } = &a.kind {
                    let mut inner = env.clone();
                    for (k, lp) in params.iter().enumerate() {
                        let is_elem = match name.as_str() {
                            "list.map" | "list.filter" => k == 0,
                            "list.fold" => k == 1,
                            _ => false,
                        };
                        inner.insert(
                            lp.name.clone(),
                            Local { part: if is_elem { elem.clone() } else { None }, lin: None },
                        );
                    }
                    walk_lambda(cx, body, facts, &inner);
                } else {
                    walk_expr(cx, a, facts, env);
                }
            }
        }
        ExprKind::Lambda { params, body, .. } => {
            let mut inner = env.clone();
            for lp in params {
                inner.insert(lp.name.clone(), Local { part: None, lin: None });
            }
            walk_lambda(cx, body, facts, &inner);
        }
        ExprKind::Cond(c, a, b) => {
            walk_expr(cx, c, facts, env);
            walk_expr(cx, a, &[facts.to_vec(), cond_facts(cx, env, c, true)].concat(), env);
            walk_expr(cx, b, &[facts.to_vec(), cond_facts(cx, env, c, false)].concat(), env);
        }
        ExprKind::Binary(op, a, b) => {
            walk_expr(cx, a, facts, env);
            let more = match op {
                BinOp::And => cond_facts(cx, env, a, true),
                BinOp::Or => cond_facts(cx, env, a, false),
                _ => Vec::new(),
            };
            walk_expr(cx, b, &[facts.to_vec(), more].concat(), env);
        }
        ExprKind::Unary(_, x) | ExprKind::Field(x, _) => walk_expr(cx, x, facts, env),
        ExprKind::Index(a, b) => {
            walk_expr(cx, a, facts, env);
            walk_expr(cx, b, facts, env);
        }
        ExprKind::Template { exprs, .. } => exprs.iter().for_each(|x| walk_expr(cx, x, facts, env)),
        ExprKind::Record(fs) => fs.iter().for_each(|f| match f {
            RecField::Field(_, x) | RecField::Spread(x) => walk_expr(cx, x, facts, env),
        }),
        ExprKind::Array(items) => items.iter().for_each(|i| match i {
            ArrElem::Item(x) | ArrElem::Spread(x) => walk_expr(cx, x, facts, env),
        }),
        ExprKind::Apply { callee, args } => {
            walk_expr(cx, callee, facts, env);
            args.iter().for_each(|x| walk_expr(cx, x, facts, env));
        }
        // a closure's body is a function of its own: its `decreases(…)` is not this one's
        ExprKind::FnValue { lambda, .. } => {
            let mark = cx.written.len();
            walk_expr(cx, lambda, facts, env);
            cx.written.truncate(mark);
        }
        ExprKind::Closure { captures, .. } => captures.iter().for_each(|x| walk_expr(cx, x, facts, env)),
        ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Str(_) | ExprKind::Bool(_) => {}
        ExprKind::Regex { .. } | ExprKind::Var(_) => {}
    }
}

fn walk_lambda(cx: &mut Ctx, body: &LambdaBody, facts: &[Lin], env: &HashMap<String, Local>) {
    match body {
        LambdaBody::Expr(x) => walk_expr(cx, x, facts, env),
        LambdaBody::Block(b) => walk_block(cx, b, facts, &mut env.clone()),
    }
}

// ---------- parts and linear forms ----------

/// The parameter `e` is (a part of), and whether it is a proper part.
fn part_of(env: &HashMap<String, Local>, e: &Expr) -> Option<(String, bool)> {
    match &e.kind {
        ExprKind::Var(x) => env.get(x).and_then(|l| l.part.clone()),
        ExprKind::Field(r, f) if f != "length" && f != "size" => part_of(env, r).map(|(p, _)| (p, true)),
        _ => None,
    }
}

/// `e` as a linear form over the parameters (as they were when the function was called).
fn lin_param(cx: &Ctx, env: &HashMap<String, Local>, e: &Expr) -> Option<Lin> {
    match &e.kind {
        ExprKind::Int(k) => Some(Lin::konst(*k)),
        ExprKind::Var(x) => {
            if let Some(l) = env.get(x).and_then(|l| l.lin.clone()) {
                return Some(l);
            }
            let unchanged = env.get(x).is_some_and(|l| l.part == Some((x.clone(), false)));
            match cx.params.get(x) {
                Some((_, Ty::Int)) if unchanged => Some(Lin::atom(Atom::Param(x.clone()))),
                _ => None,
            }
        }
        ExprKind::Field(r, f) if f == "length" => match &r.kind {
            ExprKind::Var(x)
                if env.get(x).is_some_and(|l| l.part == Some((x.clone(), false)))
                    && matches!(cx.params.get(x), Some((_, Ty::Str | Ty::Array(_)))) =>
            {
                Some(Lin::atom(Atom::Len(x.clone())))
            }
            _ => None,
        },
        ExprKind::Binary(BinOp::Add, a, b) => lin_param(cx, env, a)?.add(&lin_param(cx, env, b)?, 1),
        ExprKind::Binary(BinOp::Sub, a, b) => lin_param(cx, env, a)?.add(&lin_param(cx, env, b)?, -1),
        ExprKind::Binary(BinOp::Mul, a, b) => {
            let (x, y) = (lin_param(cx, env, a)?, lin_param(cx, env, b)?);
            match (x.as_const(), y.as_const()) {
                (Some(k), _) => y.scale(k),
                (_, Some(k)) => x.scale(k),
                _ => None,
            }
        }
        ExprKind::Unary(UnOp::Neg, x) => lin_param(cx, env, x)?.scale(-1),
        _ => None,
    }
}

/// A `const`'s value as a linear form, like [`lin_param`], where `intDiv(x, k)` (`k >= 2`)
/// may also appear: it becomes an unknown `q` with `0 <= q` when `x >= 0` follows from
/// `known`, and `q <= x - 1` when `x >= 1` does (pushed to `new`); likewise `x % y`. This is
/// what lets `const mid = lo + intDiv(hi - lo, 2)` split a range and `gcd(b, a % b)` end.
fn lin_def(cx: &Ctx, env: &HashMap<String, Local>, e: &Expr, known: &[Lin], new: &mut Vec<Lin>) -> Option<Lin> {
    match &e.kind {
        ExprKind::Binary(op @ (BinOp::Add | BinOp::Sub), a, b) => {
            let x = lin_def(cx, env, a, known, new)?;
            x.add(&lin_def(cx, env, b, known, new)?, if *op == BinOp::Add { 1 } else { -1 })
        }
        ExprKind::Call { name, args, .. } | ExprKind::StdCall { name, args, .. }
            if name == "intDiv" && args.len() == 2 =>
        {
            let x = lin_param(cx, env, &args[0])?;
            lin_param(cx, env, &args[1])?.as_const().filter(|k| *k >= 2)?;
            let q = Lin::atom(Atom::Div(e.span.start, show(e)));
            if provable(&x, known) {
                new.push(q.clone());
            }
            let x1 = x.add(&Lin::konst(1), -1)?;
            if provable(&x1, known) {
                new.push(x1.add(&q, -1)?);
            }
            Some(q)
        }
        // `x % y` (`y >= 1`): `r <= y - 1`, and `0 <= r` when `x >= 0` (TS keeps the sign of `x`)
        ExprKind::Binary(BinOp::Rem, a, b) => {
            let (x, y) = (lin_param(cx, env, a)?, lin_param(cx, env, b)?);
            let y1 = y.add(&Lin::konst(1), -1)?;
            if !provable(&y1, known) {
                return None;
            }
            let r = Lin::atom(Atom::Div(e.span.start, show(e)));
            new.push(y1.add(&r, -1)?);
            if provable(&x, known) {
                new.push(r.clone());
            }
            Some(r)
        }
        _ => lin_param(cx, env, e),
    }
}

/// Facts (`lin >= 0`) that hold when `c` is `truth`.
fn cond_facts(cx: &Ctx, env: &HashMap<String, Local>, c: &Expr, truth: bool) -> Vec<Lin> {
    let lin = |e: &Expr| lin_param(cx, env, e);
    let len_of_str = |e: &Expr| match &e.kind {
        ExprKind::Var(x) if matches!(cx.params.get(x), Some((_, Ty::Str))) => {
            lin(&Expr { kind: ExprKind::Field(Box::new(e.clone()), "length".into()), span: e.span, ty: Ty::Int })
        }
        _ => None,
    };
    match &c.kind {
        ExprKind::Unary(UnOp::Not, x) => cond_facts(cx, env, x, !truth),
        ExprKind::Binary(BinOp::And, a, b) if truth => {
            [cond_facts(cx, env, a, true), cond_facts(cx, env, b, true)].concat()
        }
        ExprKind::Binary(BinOp::Or, a, b) if !truth => {
            [cond_facts(cx, env, a, false), cond_facts(cx, env, b, false)].concat()
        }
        ExprKind::Binary(op @ (BinOp::Eq | BinOp::Ne), a, b) if matches!(b.kind, ExprKind::Str(ref s) if s.is_empty()) =>
        {
            // `s === ""` / `s !== ""`
            let Some(len) = len_of_str(a) else { return Vec::new() };
            match (*op == BinOp::Eq) == truth {
                true => vec![len.scale(-1).unwrap_or(Lin::konst(-1))],
                false => len.add(&Lin::konst(1), -1).into_iter().collect(),
            }
        }
        ExprKind::Binary(op, a, b) => {
            let (Some(x), Some(y)) = (lin(a), lin(b)) else { return Vec::new() };
            // x - y as a fact `>= 0` after shifting
            let ge = |l: &Lin, r: &Lin, shift: i64| l.add(r, -1).and_then(|d| d.add(&Lin::konst(shift), -1));
            let op = if truth {
                *op
            } else {
                match op {
                    BinOp::Lt => BinOp::Ge,
                    BinOp::Le => BinOp::Gt,
                    BinOp::Gt => BinOp::Le,
                    BinOp::Ge => BinOp::Lt,
                    BinOp::Eq => BinOp::Ne,
                    BinOp::Ne => BinOp::Eq,
                    o => *o,
                }
            };
            let facts: Vec<Option<Lin>> = match op {
                BinOp::Lt => vec![ge(&y, &x, 1)],
                BinOp::Le => vec![ge(&y, &x, 0)],
                BinOp::Gt => vec![ge(&x, &y, 1)],
                BinOp::Ge => vec![ge(&x, &y, 0)],
                BinOp::Eq => vec![ge(&x, &y, 0), ge(&y, &x, 0)],
                // `xs.length !== 0`: a length is never negative
                BinOp::Ne => match (only_len(&x), y.as_const(), only_len(&y), x.as_const()) {
                    (true, Some(0), _, _) => vec![x.add(&Lin::konst(1), -1)],
                    (_, _, true, Some(0)) => vec![y.add(&Lin::konst(1), -1)],
                    _ => Vec::new(),
                },
                _ => Vec::new(),
            };
            facts.into_iter().flatten().collect()
        }
        _ => Vec::new(),
    }
}

/// A single `.length` atom with coefficient 1 and no constant.
fn only_len(l: &Lin) -> bool {
    l.c == 0 && l.terms.len() == 1 && l.terms.iter().all(|(a, k)| matches!(a, Atom::Len(_)) && *k == 1)
}

/// `l >= 0` follows from the facts (lengths are never negative).
fn provable(l: &Lin, facts: &[Lin]) -> bool {
    crate::linear::provable(l, facts, &|a| matches!(a, Atom::Len(_)))
}

// ---------- the measures ----------

/// The argument for parameter `i` is a proper part of it.
fn structural(cx: &Ctx, i: usize, c: &Call) -> bool {
    let p = &cx.f.params[i].name;
    c.args.get(i).and_then(|a| part_of(&c.env, a)) == Some((p.clone(), true))
}

/// Measures to try when none is written: each `int` parameter, each length, each bound
/// minus an `int` parameter.
fn candidates(cx: &Ctx) -> Vec<Lin> {
    let mut ints = Vec::new();
    let mut lens = Vec::new();
    for p in &cx.f.params {
        match p.ty {
            Ty::Int => ints.push(Lin::atom(Atom::Param(p.name.clone()))),
            Ty::Str | Ty::Array(_) => lens.push(Lin::atom(Atom::Len(p.name.clone()))),
            _ => {}
        }
    }
    let mut out: Vec<Lin> = ints.iter().chain(&lens).cloned().collect();
    for i in &ints {
        for b in ints.iter().chain(&lens) {
            if b != i {
                if let Some(d) = b.add(i, -1) {
                    out.push(d);
                }
            }
        }
    }
    out
}

/// Measure `m` (over the parameters) with the call's arguments in place of the parameters;
/// also the facts the substitution needs (`xs.slice(k)` needs `xs.length >= k`) and the facts
/// it brings (an `intDiv` in an argument).
fn substitute(cx: &Ctx, m: &Lin, c: &Call) -> Result<(Lin, Vec<Lin>, Vec<Lin>), String> {
    let mut out = Lin::konst(m.c);
    let (mut needs, mut more) = (Vec::new(), Vec::new());
    for (a, k) in &m.terms {
        let (name, is_len) = match a {
            Atom::Param(n) => (n, false),
            Atom::Len(n) => (n, true),
            Atom::Div(..) => return Err("intDiv cannot be used in a measure".into()),
        };
        let (i, _) = cx.params[name];
        let arg = &c.args[i];
        let v = if is_len { len_arg(cx, c, arg, &mut needs) } else { lin_def(cx, &c.env, arg, &c.facts, &mut more) };
        let v = v.ok_or_else(|| {
            format!("cannot read the {} of the argument `{}`", if is_len { "length" } else { "value" }, show(arg))
        })?;
        out = out.add(&v.scale(*k).ok_or("number too large")?, 1).ok_or("number too large")?;
    }
    Ok((out, needs, more))
}

/// The length of array/string argument `arg`.
fn len_arg(cx: &Ctx, c: &Call, arg: &Expr, needs: &mut Vec<Lin>) -> Option<Lin> {
    let len = |x: &Expr| {
        lin_param(
            cx,
            &c.env,
            &Expr { kind: ExprKind::Field(Box::new(x.clone()), "length".into()), span: x.span, ty: Ty::Int },
        )
    };
    match &arg.kind {
        ExprKind::Var(_) => len(arg),
        // `xs.slice(k)` / `substring(k)` (k ≥ 0), `xs.slice(0, -k)`
        ExprKind::Method { recv, name, args, .. } if name == "slice" || name == "substring" => {
            let whole = len(recv)?;
            let k = match &args[..] {
                [a] => lin_param(cx, &c.env, a)?.as_const().filter(|k| *k >= 0)?,
                [a, b] if name == "slice" && lin_param(cx, &c.env, a)?.as_const() == Some(0) => {
                    let e = lin_param(cx, &c.env, b)?;
                    match e.as_const() {
                        Some(c) if c < 0 => -c,
                        // `s.slice(0, s.length - k)`
                        _ => whole.add(&e, -1)?.as_const().filter(|k| *k >= 1)?,
                    }
                }
                _ => return None,
            };
            needs.push(whole.add(&Lin::konst(k), -1)?);
            whole.add(&Lin::konst(k), -1)
        }
        _ => None,
    }
}

/// Whether measure `m` is ≥ 0 at call `c` and smaller by at least 1 with its arguments.
fn linear_ok(cx: &Ctx, m: &Lin, c: &Call) -> Result<(), String> {
    let (after, needs, more) = substitute(cx, m, c)?;
    let facts = [c.facts.clone(), more].concat();
    for need in &needs {
        if !provable(need, &facts) {
            return Err(format!("no condition shows `{}`", show_fact(need)));
        }
    }
    // smaller by at least 1: `m - after - 1 >= 0`
    let drop = m.add(&after, -1).and_then(|d| d.add(&Lin::konst(1), -1)).ok_or("number too large")?;
    if !provable(&drop, &facts) {
        return Err(match after.add(m, -1).and_then(|d| d.as_const()) {
            Some(_) => format!("`{}` does not decrease", show_lin(m)),
            None => format!("cannot show that `{}` decreases (after the call: `{}`)", show_lin(m), show_lin(&after)),
        });
    }
    if !provable(m, &facts) {
        return Err(format!("no condition shows `{}`", show_fact(m)));
    }
    Ok(())
}

/// Why parameter `i` does not decrease at call `c` (for the message).
fn why_not(cx: &Ctx, i: usize, c: &Call) -> String {
    let p = &cx.f.params[i];
    let Some(arg) = c.args.get(i) else { return "no argument".into() };
    let a = show(arg);
    if matches!(&arg.kind, ExprKind::Var(x) if *x == p.name) {
        return "passed unchanged".into();
    }
    match p.ty {
        Ty::Int => {
            let m = Lin::atom(Atom::Param(p.name.clone()));
            match linear_ok(cx, &m, c) {
                Ok(()) => "decreases".into(),
                Err(e) => format!("`{a}`: {e}"),
            }
        }
        Ty::Str | Ty::Array(_) => {
            let m = Lin::atom(Atom::Len(p.name.clone()));
            match linear_ok(cx, &m, c) {
                Ok(()) => "decreases".into(),
                Err(e) => format!("length of `{a}`: {e}"),
            }
        }
        // `n - 1` of a huge number is `n` again, so no float measure can be shown
        Ty::Float => format!(
            "`{a}`: a `number` is a double (`n - 1` can leave `n` unchanged); declare it `int` to show it decreases"
        ),
        _ => match part_of(&c.env, arg) {
            Some((q, true)) if q != p.name => format!("`{a}`: part of `{q}`, not of `{}`", p.name),
            _ => format!("`{a}`: cannot show it is a field or element (a part) of `{}`", p.name),
        },
    }
}

// ---------- text for messages ----------

fn atom_name(a: &Atom) -> String {
    match a {
        Atom::Param(n) => n.clone(),
        Atom::Len(n) => format!("{n}.length"),
        Atom::Div(_, t) => t.clone(),
    }
}

fn show_lin(l: &Lin) -> String {
    l.show(&atom_name)
}

/// `l >= 0` as the reader would write it (`n >= 1`).
fn show_fact(l: &Lin) -> String {
    l.show_fact(&atom_name)
}

fn call_text(_f: &FnDef, c: &Call) -> String {
    let name = c.callee.rsplit_once(crate::ir::QUAL).map_or(c.callee.as_str(), |(_, n)| n);
    format!("{name}({})", c.args.iter().map(show).collect::<Vec<_>>().join(", "))
}

/// Short source-like text of an expression.
fn show(e: &Expr) -> String {
    match &e.kind {
        ExprKind::Int(k) => k.to_string(),
        ExprKind::Str(s) => format!("{s:?}"),
        ExprKind::Bool(b) => b.to_string(),
        ExprKind::Var(x) => x.clone(),
        ExprKind::Field(r, f) => format!("{}.{f}", show(r)),
        ExprKind::Binary(op, a, b) => format!("{} {} {}", show(a), op.text(), show(b)),
        ExprKind::Unary(UnOp::Neg, x) => format!("-{}", show(x)),
        ExprKind::Unary(UnOp::Not, x) => format!("!{}", show(x)),
        ExprKind::Call { name, args, .. } | ExprKind::StdCall { name, args, .. } => {
            let name = name.rsplit_once(crate::ir::QUAL).map_or(name.as_str(), |(_, n)| n);
            format!("{name}({})", args.iter().map(show).collect::<Vec<_>>().join(", "))
        }
        ExprKind::Method { recv, name, args, .. } => {
            format!("{}.{name}({})", show(recv), args.iter().map(show).collect::<Vec<_>>().join(", "))
        }
        _ => "…".into(),
    }
}
