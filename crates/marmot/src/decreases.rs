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

use std::collections::{BTreeMap, HashMap};

use crate::diag::{Diagnostic, Span};
use crate::ir::{ArrElem, BinOp, Block, Expr, ExprKind, FnDef, LambdaBody, RecField, StmtKind, Ty, UnOp};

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
#[derive(Clone, Debug, PartialEq, Eq)]
struct Lin {
    c: i64,
    terms: BTreeMap<Atom, i64>,
}

impl Lin {
    fn konst(c: i64) -> Self {
        Lin { c, terms: BTreeMap::new() }
    }

    fn atom(a: Atom) -> Self {
        Lin { c: 0, terms: BTreeMap::from([(a, 1)]) }
    }

    fn add(&self, o: &Lin, sign: i64) -> Option<Lin> {
        let mut r = self.clone();
        r.c = r.c.checked_add(o.c.checked_mul(sign)?)?;
        for (a, k) in &o.terms {
            let e = r.terms.entry(a.clone()).or_insert(0);
            *e = e.checked_add(k.checked_mul(sign)?)?;
        }
        r.terms.retain(|_, k| *k != 0);
        Some(r)
    }

    fn scale(&self, s: i64) -> Option<Lin> {
        let mut r = Lin::konst(self.c.checked_mul(s)?);
        for (a, k) in &self.terms {
            r.terms.insert(a.clone(), k.checked_mul(s)?);
        }
        r.terms.retain(|_, k| *k != 0);
        Some(r)
    }

    fn as_const(&self) -> Option<i64> {
        self.terms.is_empty().then_some(self.c)
    }
}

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
    me: String,
    /// Parameter name → its position and type.
    params: HashMap<String, (usize, Ty)>,
    calls: Vec<Call>,
    /// Where `decreases(…)` is called.
    written: Vec<Span>,
}

/// One self-call: the argument expressions and what was known there.
struct Call {
    span: Span,
    args: Vec<Expr>,
    /// Facts `lin >= 0` on the way to the call.
    facts: Vec<Lin>,
    env: HashMap<String, Local>,
}

/// The diagnostics for `f` (empty when it does not call itself or every self-call decreases).
/// `me` is the name calls use for `f` (qualified with its module).
pub fn check(f: &FnDef, me: &str) -> Vec<Diagnostic> {
    let mut cx = Ctx {
        f,
        me: me.to_string(),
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
                        Diagnostic::new("MARMOT-E405", e.span, format!("decreases({shown})의 식을 읽을 수 없습니다"))
                            .hint("매개변수·`.length`·정수 리터럴의 +, -, 정수배만 씁니다.")
                            .fix("decreases(hi - lo)"),
                    ),
                }
            }
        }
    }
    walk_block(&mut cx, &f.body, &[], &mut env);
    for span in cx.written.iter().filter(|s| Some(**s) != first) {
        out.push(
            Diagnostic::new("MARMOT-E405", *span, "decreases(…)는 함수 본문의 첫 문장에만 씁니다")
                .hint("측정식은 함수마다 하나, `{` 바로 다음 문장으로 적습니다.")
                .fix("function f(lo: int, hi: int): int {\n  decreases(hi - lo);\n  …\n}"),
        );
    }
    if cx.calls.is_empty() || !out.is_empty() {
        return out;
    }
    if let Some((m, shown)) = written {
        for c in &cx.calls {
            if let Err(why) = linear_ok(&cx, &m, c) {
                out.push(
                    Diagnostic::new(
                        "MARMOT-E405",
                        c.span,
                        format!(
                            "재귀 호출 `{}`에서 decreases({shown})가 줄어든다고 보이지 못했습니다: {why}",
                            call_text(f, c)
                        ),
                    )
                    .hint("측정식은 호출마다 1 이상 줄고, 호출하는 자리에서 0 이상이어야 합니다(앞의 조건으로 보임).")
                    .fix("if (hi <= lo) { return …; }"),
                );
            }
        }
        return out;
    }
    // one measure for every self-call
    for i in 0..f.params.len() {
        if cx.calls.iter().all(|c| structural(&cx, i, c)) {
            return out;
        }
    }
    let cands = candidates(&cx);
    if cands.iter().any(|m| cx.calls.iter().all(|c| linear_ok(&cx, m, c).is_ok())) {
        return out;
    }
    // the first call no measure fits, else: calls disagree
    let fits = |c: &Call| {
        (0..f.params.len()).any(|i| structural(&cx, i, c)) || cands.iter().any(|m| linear_ok(&cx, m, c).is_ok())
    };
    match cx.calls.iter().find(|c| !fits(c)) {
        Some(c) => {
            let reasons: Vec<String> =
                f.params.iter().enumerate().map(|(i, p)| format!("`{}`: {}", p.name, why_not(&cx, i, c))).collect();
            out.push(
                Diagnostic::new(
                    "MARMOT-E405",
                    c.span,
                    format!("재귀 호출 `{}`에서 줄어드는 인자를 보이지 못했습니다 — {}", call_text(f, c), reasons.join("; ")),
                )
                .ts("TS는 끝나지 않는 재귀도 받습니다(스택 넘침).")
                .hint("인자 하나가 매번 줄어야 합니다: 매개변수의 필드·자식, 조건으로 지킨 `n - 1`(`if (n <= 0) return …;` 뒤), 길이를 확인한 `xs.slice(1)`. 스스로 못 찾으면 본문 첫 문장에 `decreases(식);`을 적습니다.")
                .fix("if (n <= 0) { return 0; }  또는  decreases(hi - lo);"),
            );
        }
        None => {
            let c = &cx.calls[0];
            out.push(
                Diagnostic::new(
                    "MARMOT-E405",
                    c.span,
                    format!(
                        "`{}`의 재귀 호출들이 서로 다른 인자로 줄어듭니다 — 모든 호출에 같은 측정식이 필요합니다",
                        f.name
                    ),
                )
                .hint("모든 자기 호출에서 함께 줄어드는 식을 본문 첫 문장에 `decreases(식);`으로 적습니다.")
                .fix("decreases(a + b);"),
            );
        }
    }
    out
}

// ---------- walking the body ----------

fn walk_block(cx: &mut Ctx, b: &Block, facts: &[Lin], env: &mut HashMap<String, Local>) {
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
            StmtKind::Return(e) | StmtKind::Expr(e) => walk_expr(cx, e, &facts, env),
            StmtKind::Break | StmtKind::Continue => {}
        }
    }
    *env = mark;
}

/// The block always leaves the function (ends in `return`, or an `if` whose two sides do).
fn exits(b: &Block) -> bool {
    match b.last().map(|s| &s.kind) {
        Some(StmtKind::Return(_)) => true,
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
            if *name == cx.me {
                cx.calls.push(Call { span: e.span, args: args.clone(), facts: facts.to_vec(), env: env.clone() });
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

/// `l >= 0` follows from the facts: `l` minus nothing, one fact or the sum of two facts is a
/// constant ≥ 0 plus lengths with positive coefficients (lengths are never negative).
fn provable(l: &Lin, facts: &[Lin]) -> bool {
    let nonneg = |d: &Lin| d.c >= 0 && d.terms.iter().all(|(a, k)| matches!(a, Atom::Len(_)) && *k > 0);
    let minus = |d: &Lin, f: &Lin| d.add(f, -1);
    nonneg(l)
        || facts.iter().enumerate().any(|(i, f)| {
            minus(l, f)
                .is_some_and(|d| nonneg(&d) || facts[i..].iter().any(|g| minus(&d, g).is_some_and(|e| nonneg(&e))))
        })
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
            Atom::Div(..) => return Err("측정식에 intDiv를 쓸 수 없습니다".into()),
        };
        let (i, _) = cx.params[name];
        let arg = &c.args[i];
        let v = if is_len { len_arg(cx, c, arg, &mut needs) } else { lin_def(cx, &c.env, arg, &c.facts, &mut more) };
        let v = v.ok_or_else(|| {
            format!("인자 `{}`의 {}을 읽을 수 없습니다", show(arg), if is_len { "길이" } else { "값" })
        })?;
        out = out.add(&v.scale(*k).ok_or("너무 큰 수")?, 1).ok_or("너무 큰 수")?;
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
                    let e = lin_param(cx, &c.env, b)?.as_const().filter(|e| *e < 0)?;
                    -e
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
            return Err(format!("`{}`인 조건이 없습니다", show_fact(need)));
        }
    }
    // smaller by at least 1: `m - after - 1 >= 0`
    let drop = m.add(&after, -1).and_then(|d| d.add(&Lin::konst(1), -1)).ok_or("너무 큰 수")?;
    if !provable(&drop, &facts) {
        return Err(match after.add(m, -1).and_then(|d| d.as_const()) {
            Some(_) => format!("`{}`의 값이 줄지 않습니다", show_lin(m)),
            None => format!("`{}`의 값이 줄어든다고 보이지 못했습니다(호출 뒤: `{}`)", show_lin(m), show_lin(&after)),
        });
    }
    if !provable(m, &facts) {
        return Err(format!("`{}`인 조건이 없습니다", show_fact(m)));
    }
    Ok(())
}

/// Why parameter `i` does not decrease at call `c` (for the message).
fn why_not(cx: &Ctx, i: usize, c: &Call) -> String {
    let p = &cx.f.params[i];
    let Some(arg) = c.args.get(i) else { return "인자 없음".into() };
    let a = show(arg);
    if matches!(&arg.kind, ExprKind::Var(x) if *x == p.name) {
        return "같은 값을 그대로 넘깁니다".into();
    }
    match p.ty {
        Ty::Int => {
            let m = Lin::atom(Atom::Param(p.name.clone()));
            match linear_ok(cx, &m, c) {
                Ok(()) => "줄어듦".into(),
                Err(e) => format!("`{a}`: {e}"),
            }
        }
        Ty::Str | Ty::Array(_) => {
            let m = Lin::atom(Atom::Len(p.name.clone()));
            match linear_ok(cx, &m, c) {
                Ok(()) => "줄어듦".into(),
                Err(e) => format!("`{a}`의 길이: {e}"),
            }
        }
        _ => match part_of(&c.env, arg) {
            Some((q, true)) if q != p.name => format!("`{a}`: `{q}`의 일부이지 `{}`의 일부가 아닙니다", p.name),
            _ => format!("`{a}`: `{}`의 필드·원소(일부)라고 보이지 못했습니다", p.name),
        },
    }
}

// ---------- text for messages ----------

fn show_lin(l: &Lin) -> String {
    let mut s = String::new();
    for (a, k) in &l.terms {
        let name = match a {
            Atom::Param(n) => n.clone(),
            Atom::Len(n) => format!("{n}.length"),
            Atom::Div(_, t) => t.clone(),
        };
        let (sign, k) = if *k < 0 { ("-", -k) } else { ("+", *k) };
        if s.is_empty() {
            s = if sign == "-" { format!("-{}", term(k, &name)) } else { term(k, &name) };
        } else {
            s = format!("{s} {sign} {}", term(k, &name));
        }
    }
    match (s.is_empty(), l.c) {
        (true, c) => c.to_string(),
        (false, 0) => s,
        (false, c) if c < 0 => format!("{s} - {}", -c),
        (false, c) => format!("{s} + {c}"),
    }
}

fn term(k: i64, name: &str) -> String {
    if k == 1 {
        name.to_string()
    } else {
        format!("{k} * {name}")
    }
}

/// `l >= 0` as the reader would write it (`n >= 1`).
fn show_fact(l: &Lin) -> String {
    let rest = Lin { c: 0, terms: l.terms.clone() };
    format!("{} >= {}", show_lin(&rest), -l.c)
}

fn call_text(f: &FnDef, c: &Call) -> String {
    format!("{}({})", f.name, c.args.iter().map(show).collect::<Vec<_>>().join(", "))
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
