//! Value semantics that agree with TS (MARMOT-E217, E403). A local array, record or Map may be
//! changed in place (`xs.push(x)`, `p.f = v`, `m.set(k, v)` …; the checker turns each into a
//! rebinding marked as a mutation). In marmot only that variable sees the change; in TS every
//! holder of the same object does. So a change is accepted only where no other holder can
//! exist, and then both give the same results:
//!
//! - the variable's value is new where it is made (`[…]`, `{…}`, `new Map()`, `xs.map(…)`,
//!   `xs.slice()` … — not another variable, a field, an element or a user function's result,
//!   which TS would share): otherwise E217 with the copy to write;
//! - the variable itself is not stored elsewhere (another variable, a record or array, an
//!   argument of a call whose result can hold it) before a change that can still follow:
//!   otherwise E217. Reading `.length`, elements and fields, spreading (`[...xs]`, `{ ...p }`:
//!   changes are one level deep, so the copied parts are never changed), templates, `return`,
//!   and calls with a plain result (`int`, `string` …) are fine;
//! - `for (const x of xs)` does not change `xs` inside (TS would also visit added elements),
//!   and `for (let i = 0; i < xs.length; i++)` does not change `xs` inside (TS reads the bound
//!   again each time): E403.
//!
//! Order is by statement: a change anywhere after the store counts, and inside a loop (or an
//! arrow function, which runs once per element) any change counts, before or after. That is
//! the safe side; the message names the variable and where it was stored.

use std::collections::{BTreeMap, BTreeSet};

use crate::diag::{Diagnostic, Edit, Span};
use crate::ir::{ArrElem, Block, Expr, ExprKind, FnDef, LambdaBody, RecField, StmtKind, Ty, QUAL};

/// Array methods whose result is a new array (TS too).
const FRESH_METHODS: &[&str] = &[
    "map",
    "filter",
    "slice",
    "concat",
    "toSorted",
    "toReversed",
    "toSpliced",
    "with",
    "flatMap",
    "flat",
    "split",
    "clone",
    "union",
    "intersection",
    "difference",
    "symmetricDifference",
    "toVec",
    "range",
];

#[derive(Clone, Copy, PartialEq)]
enum ReadKind {
    /// Stored somewhere that may outlive the statement.
    Hold,
    /// Iterated by `for…of` (body statements `from..=to`).
    Iter(u32, u32),
}

struct Read {
    seq: u32,
    loops: Vec<u32>,
    span: Span,
    kind: ReadKind,
}

struct Change {
    seq: u32,
    loops: Vec<u32>,
}

struct Walk<'a> {
    resolve: &'a dyn Fn(&Ty) -> Ty,
    fresh_fns: &'a BTreeSet<String>,
    /// Worker events whose `data` is read once in their scope (see `check`) → the loops around
    /// where they are made.
    events: BTreeMap<String, Vec<u32>>,
    changed: BTreeSet<String>,
    seq: u32,
    loops: Vec<u32>,
    next_loop: u32,
    /// Whether a `return` inside the current arrow function's block stores its value.
    ret_holds: bool,
    reads: BTreeMap<String, Vec<Read>>,
    changes: BTreeMap<String, Vec<Change>>,
    out: Vec<Diagnostic>,
}

/// The functions (qualified names) whose result is always a new value: every `return` gives a
/// fresh expression, or a local whose every value is one. Such a result is held by nobody else,
/// in TS too (marmot has no shared state besides parameters and module values). Least fixed
/// point, so a function that returns its own call is not counted.
pub fn fresh_functions<'a>(fns: impl Iterator<Item = (&'a str, &'a FnDef)> + Clone) -> BTreeSet<String> {
    let mut fresh_fns = BTreeSet::new();
    loop {
        let mut grew = false;
        for (name, f) in fns.clone() {
            if !fresh_fns.contains(name) && returns_fresh(f, &fresh_fns) {
                fresh_fns.insert(name.to_string());
                grew = true;
            }
        }
        if !grew {
            return fresh_fns;
        }
    }
}

fn returns_fresh(f: &FnDef, fresh_fns: &BTreeSet<String>) -> bool {
    // locals whose every value is fresh (parameters and module values are not locals)
    let mut values: BTreeMap<String, bool> = BTreeMap::new();
    let mut rets = Vec::new();
    fn walk<'b>(b: &'b Block, values: &mut BTreeMap<String, bool>, rets: &mut Vec<&'b Expr>, ff: &BTreeSet<String>) {
        for s in b {
            match &s.kind {
                StmtKind::Let { name, value, .. } | StmtKind::Assign { name, value, mutation: false } => {
                    let ok = fresh(value, ff);
                    let e = values.entry(name.clone()).or_insert(matches!(s.kind, StmtKind::Let { .. }));
                    *e &= ok;
                }
                StmtKind::Return(e) => rets.push(e),
                _ => {}
            }
            match &s.kind {
                StmtKind::If { then, els, .. } => {
                    walk(then, values, rets, ff);
                    if let Some(e) = els {
                        walk(e, values, rets, ff);
                    }
                }
                StmtKind::Switch { cases, default, .. } => {
                    for c in cases {
                        walk(&c.body, values, rets, ff);
                    }
                    if let Some(d) = default {
                        walk(d, values, rets, ff);
                    }
                }
                StmtKind::ForOf { body, .. } | StmtKind::ForRange { body, .. } | StmtKind::While { body, .. } => {
                    walk(body, values, rets, ff)
                }
                StmtKind::Try { body, catch, finally } => {
                    walk(body, values, rets, ff);
                    if let Some(c) = catch {
                        walk(&c.body, values, rets, ff);
                    }
                    if let Some(f) = finally {
                        walk(f, values, rets, ff);
                    }
                }
                _ => {}
            }
        }
    }
    walk(&f.body, &mut values, &mut rets, fresh_fns);
    let ok = |e: &Expr| fresh(e, fresh_fns) || matches!(&e.kind, ExprKind::Var(x) if values.get(x) == Some(&true));
    !rets.is_empty() && rets.iter().all(|e| ok(e))
}

/// Diagnostics for `f`'s changes in place. `resolve` expands type names (aliases, classes);
/// `fresh_fns` are the functions whose result is always new. `event` is the event parameter of
/// a worker's `onmessage` that only workers run (nothing calls it or holds it as a value).
///
/// Worker events are made for one reader: that parameter, and a `const e = w.receive();`. When
/// the body reads such an event's `data` once and otherwise only tests it (`e === undefined`,
/// `e.type`, the other fields, which are plain), `t = e.data` in the same loop iteration as the
/// event makes `t` the only holder from then on (TS: `e.data` is the same object, but nothing
/// reads it again), so `t` may be changed or transferred without a copy.
pub fn check(
    f: &FnDef,
    resolve: &dyn Fn(&Ty) -> Ty,
    fresh_fns: &BTreeSet<String>,
    event: Option<&str>,
) -> Vec<Diagnostic> {
    let mut changed = BTreeSet::new();
    collect(&f.body, &mut changed);
    if changed.is_empty() {
        return Vec::new();
    }
    let mut w = Walk {
        resolve,
        fresh_fns,
        events: event
            .filter(|e| data_reads(&f.body, e) == 1)
            .map(|e| (e.to_string(), Vec::new()))
            .into_iter()
            .collect(),
        changed,
        seq: 0,
        loops: Vec::new(),
        next_loop: 0,
        ret_holds: false,
        reads: BTreeMap::new(),
        changes: BTreeMap::new(),
        out: Vec::new(),
    };
    w.block(&f.body);
    let Walk { reads, changes, mut out, .. } = w;
    for (name, rs) in &reads {
        let Some(cs) = changes.get(name) else { continue };
        for r in rs {
            let hit = cs.iter().any(|c| match r.kind {
                ReadKind::Hold => c.seq >= r.seq || c.loops.iter().any(|l| r.loops.contains(l)),
                ReadKind::Iter(a, b) => (a..=b).contains(&c.seq),
            });
            if !hit {
                continue;
            }
            out.push(match r.kind {
                ReadKind::Hold => Diagnostic::new(
                    "MARMOT-E217",
                    r.span,
                    format!(
                        "`{name}` is changed after it was stored elsewhere here; in TS the stored value would change too"
                    ),
                )
                .ts("Arrays and objects are shared, so changing one name changes the other.")
                .hint("Store a copy here (the values separate), or store it after all changes.")
                .fix(format!(
                    "[...{name}]  or  {{ ...{name} }}  or  new Map({name})  or  {name}.slice()  (a typed array)  or  {name}.clone()  (a BitSet, VecDeque, BinaryHeap or BTreeMap)"
                )),
                ReadKind::Iter(..) => Diagnostic::new(
                    "MARMOT-E403",
                    r.span,
                    format!("`{name}` is changed inside `for (… of {name})`; TS keeps iterating over the changed array"),
                )
                .ts("Elements added during the loop are visited too (it may never end) and removed ones are skipped.")
                .hint("Iterate over a copy, or collect the changes and apply them after the loop.")
                .fix(format!("for (const x of [...{name}]) {{ … }}")),
            });
        }
    }
    out.sort_by_key(|d| (d.span.start, d.span.end));
    out
}

/// Whether `b` has a `return` anywhere (arrow functions inside included: conservative).
pub fn has_return(b: &Block) -> bool {
    b.iter().any(|s| {
        let mut found = matches!(s.kind, StmtKind::Return(_));
        visit_blocks(&s.kind, &mut |inner| found |= has_return(inner));
        found
    })
}

/// Names changed in place anywhere in `b` (arrow functions included).
fn collect(b: &Block, out: &mut BTreeSet<String>) {
    for s in b {
        if let StmtKind::Assign { name, mutation: true, .. } = &s.kind {
            out.insert(name.clone());
        }
        visit_blocks(&s.kind, &mut |inner| collect(inner, out));
    }
}

/// Calls `f` on each block directly inside a statement, and on arrow functions' blocks.
fn visit_blocks(k: &StmtKind, f: &mut dyn FnMut(&Block)) {
    let lambdas = |e: &Expr, f: &mut dyn FnMut(&Block)| each_lambda(e, f);
    match k {
        StmtKind::If { cond, then, els } => {
            lambdas(cond, f);
            f(then);
            if let Some(e) = els {
                f(e);
            }
        }
        StmtKind::Switch { on, cases, default } => {
            lambdas(on, f);
            for c in cases {
                f(&c.body);
            }
            if let Some(d) = default {
                f(d);
            }
        }
        StmtKind::ForOf { iter, body, .. } => {
            lambdas(iter, f);
            f(body);
        }
        StmtKind::ForRange { start, end, body, .. } => {
            lambdas(start, f);
            lambdas(end, f);
            f(body);
        }
        StmtKind::While { cond, body, .. } => {
            lambdas(cond, f);
            f(body);
        }
        StmtKind::Let { value, .. }
        | StmtKind::Assign { value, .. }
        | StmtKind::Return(value)
        | StmtKind::Throw(value)
        | StmtKind::Expr(value) => lambdas(value, f),
        StmtKind::Try { body, catch, finally } => {
            f(body);
            if let Some(c) = catch {
                f(&c.body);
            }
            if let Some(fin) = finally {
                f(fin);
            }
        }
        StmtKind::Break | StmtKind::Continue => {}
    }
}

/// Block bodies of the arrow functions inside `e`.
fn each_lambda(e: &Expr, f: &mut dyn FnMut(&Block)) {
    match &e.kind {
        ExprKind::Lambda { body: LambdaBody::Block(b), .. } => f(b),
        ExprKind::Lambda { body: LambdaBody::Expr(x), .. } => each_lambda(x, f),
        _ => {}
    }
    children(e, &mut |c| each_lambda(c, f));
}

/// The direct sub-expressions of `e` (arrow functions' expression bodies included).
fn children(e: &Expr, f: &mut dyn FnMut(&Expr)) {
    match &e.kind {
        ExprKind::Call { args, .. } | ExprKind::StdCall { args, .. } => args.iter().for_each(f),
        ExprKind::Method { recv, args, .. } => {
            f(recv);
            args.iter().for_each(f);
        }
        ExprKind::Lambda { .. } => {}
        ExprKind::FnValue { lambda, .. } => f(lambda),
        ExprKind::Apply { callee, args } => {
            f(callee);
            args.iter().for_each(f);
        }
        ExprKind::Closure { captures, .. } => captures.iter().for_each(f),
        ExprKind::Cond(c, a, b) => {
            f(c);
            f(a);
            f(b);
        }
        ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) => {
            f(a);
            f(b);
        }
        ExprKind::Unary(_, x) | ExprKind::Field(x, _) => f(x),
        ExprKind::Template { exprs, .. } => exprs.iter().for_each(f),
        ExprKind::Record(fs) => fs.iter().for_each(|r| match r {
            RecField::Field(_, x) | RecField::Spread(x) => f(x),
        }),
        ExprKind::Array(items) => items.iter().for_each(|i| match i {
            ArrElem::Item(x) | ArrElem::Spread(x) => f(x),
        }),
        ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Str(_) | ExprKind::Bool(_) => {}
        ExprKind::Regex { .. } | ExprKind::Var(_) => {}
    }
}

impl Walk<'_> {
    /// A type whose values TS shares by reference (array, record, Map, class …).
    fn is_ref(&self, t: &Ty) -> bool {
        match (self.resolve)(t) {
            Ty::Int | Ty::Float | Ty::Bool | Ty::Str | Ty::StrLit(_) | Ty::Decimal | Ty::Unknown => false,
            Ty::Union(ts) => ts.iter().any(|t| self.is_ref(t)),
            _ => true,
        }
    }

    /// Whether a value of type `outer` can contain (or be) a value of type `inner`: a std
    /// function's result may keep an argument only then (`some(xs)`, `unwrapOr(o, xs)`).
    fn contains(&self, outer: &Ty, inner: &Ty, depth: u32) -> bool {
        let (o, i) = ((self.resolve)(outer), (self.resolve)(inner));
        if o == i {
            return true;
        }
        if depth > 8 {
            return true;
        }
        let c = |t: &Ty| self.contains(t, &i, depth + 1);
        match &o {
            Ty::Array(t) | Ty::Option(t) | Ty::Null(t) => c(t),
            Ty::Result(a, b) | Ty::Map(a, b) => c(a) || c(b),
            Ty::Record(fs) => fs.iter().any(|(_, t)| c(t)),
            Ty::Union(ts) => ts.iter().any(c),
            Ty::Int | Ty::Float | Ty::Bool | Ty::Str | Ty::StrLit(_) | Ty::Decimal | Ty::Unknown => false,
            _ => true,
        }
    }

    /// `e` whose elements (or fields) are copied into a new value — a spread, or the receiver of
    /// `filter`, `slice` …: the elements of an array or record written here are kept.
    fn elems(&mut self, e: &Expr, holds: bool) {
        match &e.kind {
            ExprKind::Array(_) | ExprKind::Record(_) => self.expr(e, holds),
            _ => self.expr(e, false),
        }
    }

    fn block(&mut self, b: &Block) {
        for (i, s) in b.iter().enumerate() {
            self.seq += 1;
            match &s.kind {
                StmtKind::Let { name, value, rebindable, .. } => {
                    self.expr(value, true);
                    self.fresh_or_report(name, value);
                    if !rebindable && matches!(&value.kind, ExprKind::StdCall { name, .. } if name == "#worker.receive")
                    {
                        if data_reads(&b[i + 1..], name) == 1 {
                            self.events.insert(name.clone(), self.loops.clone());
                        } else {
                            self.events.remove(name);
                        }
                    }
                }
                StmtKind::Assign { name, value, mutation: false } => {
                    self.expr(value, true);
                    self.fresh_or_report(name, value);
                }
                StmtKind::Assign { name, value, mutation: true } => {
                    let c = Change { seq: self.seq, loops: self.loops.clone() };
                    self.changes.entry(name.clone()).or_default().push(c);
                    self.change_value(name, value);
                }
                StmtKind::If { cond, then, els } => {
                    self.expr(cond, false);
                    self.block(then);
                    if let Some(e) = els {
                        self.block(e);
                    }
                }
                StmtKind::Switch { on, cases, default } => {
                    self.expr(on, false);
                    for c in cases {
                        self.block(&c.body);
                    }
                    if let Some(d) = default {
                        self.block(d);
                    }
                }
                StmtKind::ForOf { iter, body, .. } => {
                    self.expr(iter, false);
                    let from = self.seq + 1;
                    self.in_loop(|w| w.block(body));
                    if let ExprKind::Var(x) = &iter.kind {
                        self.read(x, iter.span, ReadKind::Iter(from, self.seq));
                    }
                }
                StmtKind::ForRange { start, end, body, .. } => {
                    self.expr(start, false);
                    self.expr(end, false);
                    // a counted loop whose body changes what its bound reads is run as a general
                    // loop by the checker (`lower_range_loop`), so no change can reach the bound here
                    self.in_loop(|w| w.block(body));
                }
                // the condition runs again every round (in TS too, so a change in the body
                // agrees): it only reads
                StmtKind::While { cond, body, .. } => self.in_loop(|w| {
                    w.expr(cond, false);
                    w.block(body);
                }),
                StmtKind::Return(e) => {
                    let holds = self.ret_holds;
                    self.expr(e, holds);
                }
                StmtKind::Expr(e) => self.expr(e, false),
                // the thrown value reaches a `catch` that may keep it
                StmtKind::Throw(e) => self.expr(e, true),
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
    }

    fn in_loop(&mut self, f: impl FnOnce(&mut Self)) {
        self.next_loop += 1;
        self.loops.push(self.next_loop);
        f(self);
        self.loops.pop();
    }

    fn read(&mut self, name: &str, span: Span, kind: ReadKind) {
        if self.changed.contains(name) {
            let r = Read { seq: self.seq, loops: self.loops.clone(), span, kind };
            self.reads.entry(name.to_string()).or_default().push(r);
        }
    }

    /// The value a changed variable gets from a `const`/`let` or a plain rebinding.
    fn fresh_or_report(&mut self, name: &str, value: &Expr) {
        if !self.changed.contains(name) || fresh(value, self.fresh_fns) {
            return;
        }
        if let ExprKind::Field(b, field) = &value.kind {
            if let Some(e) = event_of(b).filter(|_| field == "data") {
                if self.events.get(e) == Some(&self.loops) {
                    return;
                }
            }
        }
        // a copy, so the change stays in this variable (in TS too)
        let (open, close) = match (self.resolve)(&value.ty) {
            Ty::Map(_, v) if *v == Ty::Never => ("new Set(".to_string(), ")"),
            Ty::Map(..) => ("new Map(".to_string(), ")"),
            Ty::Typed(k) => (format!("new {}(", k.name()), ")"),
            Ty::Array(_) => ("[...".to_string(), "]"),
            _ => ("{ ...".to_string(), " }"),
        };
        let mut d = Diagnostic::new(
                "MARMOT-E217",
                value.span,
                format!("`{name}` is changed, but its value may be shared with other places; in TS they would change too"),
            )
            .ts("Storing a value in a variable still points to the same array or object (parameters, fields, elements, function results).")
            .hint("Start a variable you change with a new value: a literal, a copy (`[...xs]`, `{ ...p }`, `new Map(m)`), or a method that returns a new array (map, filter, slice).")
            .fix(format!("const {name} = {open}…{close};"));
        if value.span.start < value.span.end {
            d = d.edit(Edit::new(value.span).t(&open).s(value.span).t(close).changing_ts(
                "it copies, so other places holding the original value no longer change (as always in marmot)",
            ));
        }
        self.out.push(d);
    }

    /// The new value of a change: the variable itself (its old value) is not stored; what is
    /// put in (`xs.push(v)`, `p.f = v`, `m.set(k, v)`) is.
    fn change_value(&mut self, name: &str, value: &Expr) {
        let own = |e: &Expr| matches!(&e.kind, ExprKind::Var(x) if x == name);
        match &value.kind {
            ExprKind::Array(items) => {
                for i in items {
                    match i {
                        ArrElem::Spread(x) if own(x) => {}
                        ArrElem::Item(x) => self.expr(x, true),
                        ArrElem::Spread(x) => self.expr(x, false),
                    }
                }
            }
            ExprKind::Record(fs) => {
                for f in fs {
                    match f {
                        RecField::Spread(x) if own(x) => {}
                        RecField::Field(_, x) => self.expr(x, true),
                        RecField::Spread(x) => self.expr(x, false),
                    }
                }
            }
            ExprKind::Method { recv, args, .. } if own(recv) => {
                for a in args {
                    self.expr(a, true);
                }
            }
            ExprKind::StdCall { args, .. } if args.first().is_some_and(own) => {
                for a in &args[1..] {
                    self.expr(a, true);
                }
            }
            _ => self.expr(value, true),
        }
    }

    /// `holds`: the value of `e` may be kept beyond the statement.
    fn expr(&mut self, e: &Expr, holds: bool) {
        match &e.kind {
            ExprKind::Var(x) => {
                if holds && self.is_ref(&e.ty) {
                    self.read(x, e.span, ReadKind::Hold);
                }
            }
            ExprKind::Field(r, _) => self.expr(r, false),
            ExprKind::Index(a, i) => {
                self.expr(a, false);
                self.expr(i, false);
            }
            ExprKind::Method { recv, name, args, .. } => {
                let keeps = holds && self.is_ref(&e.ty);
                self.elems(recv, keeps);
                for a in args {
                    // `xs.concat(ys)` copies the elements of an array argument
                    let flat = name == "concat" && a.ty == recv.ty;
                    self.arg(a, keeps && !flat);
                }
            }
            ExprKind::Call { name, args, .. } => {
                // a user function's result may contain any argument; a std function's
                // (`some`, `ok`, `unwrapOr` …) one whose type it can hold
                let keeps = holds && self.is_ref(&e.ty);
                for a in args {
                    let k = keeps && (name.contains(QUAL) || self.contains(&e.ty, &a.ty, 0));
                    self.arg(a, k);
                }
            }
            ExprKind::StdCall { args, .. } => {
                let keeps = holds && self.is_ref(&e.ty);
                for a in args {
                    let k = keeps && self.contains(&e.ty, &a.ty, 0);
                    self.arg(a, k);
                }
            }
            ExprKind::Lambda { .. } => self.arg(e, holds),
            // a closure keeps what it captures; its body runs later, any number of times
            ExprKind::FnValue { lambda, captures, .. } => {
                for (x, t) in captures {
                    if self.is_ref(t) {
                        self.read(x, e.span, ReadKind::Hold);
                    }
                }
                self.arg(lambda, true);
            }
            ExprKind::Closure { captures, .. } => captures.iter().for_each(|x| self.expr(x, true)),
            // like a user function: the result may contain any argument
            ExprKind::Apply { callee, args } => {
                self.expr(callee, false);
                let keeps = holds && self.is_ref(&e.ty);
                for a in args {
                    self.arg(a, keeps);
                }
            }
            ExprKind::Cond(c, a, b) => {
                self.expr(c, false);
                self.expr(a, holds);
                self.expr(b, holds);
            }
            ExprKind::Binary(_, a, b) => {
                self.expr(a, false);
                self.expr(b, false);
            }
            ExprKind::Unary(_, x) => self.expr(x, false),
            ExprKind::Template { exprs, .. } => exprs.iter().for_each(|x| self.expr(x, false)),
            ExprKind::Record(fs) => {
                for f in fs {
                    match f {
                        RecField::Field(_, x) => self.expr(x, holds),
                        RecField::Spread(x) => self.elems(x, holds),
                    }
                }
            }
            ExprKind::Array(items) => {
                for i in items {
                    match i {
                        ArrElem::Item(x) => self.expr(x, holds),
                        ArrElem::Spread(x) => self.elems(x, holds),
                    }
                }
            }
            ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Str(_) | ExprKind::Bool(_) => {}
            ExprKind::Regex { .. } => {}
        }
    }

    /// An argument; an arrow function runs once per element (a loop) and its result is kept
    /// when the call's result is.
    fn arg(&mut self, a: &Expr, keeps: bool) {
        match &a.kind {
            ExprKind::Lambda { body, .. } => self.in_loop(|w| match body {
                LambdaBody::Expr(x) => w.expr(x, keeps),
                LambdaBody::Block(b) => {
                    let saved = std::mem::replace(&mut w.ret_holds, keeps);
                    w.block(b);
                    w.ret_holds = saved;
                }
            }),
            _ => self.expr(a, keeps),
        }
    }
}

/// The variable an event expression names: `e`, or `e` narrowed past `undefined`.
fn event_of(b: &Expr) -> Option<&str> {
    match &b.kind {
        ExprKind::Var(n) => Some(n),
        ExprKind::StdCall { name, args, .. } if name == "#nil.value" => match args.first().map(|a| &a.kind) {
            Some(ExprKind::Var(n)) => Some(n),
            _ => None,
        },
        _ => None,
    }
}

/// The uses of `e` in `stmts` other than tests (`#nil.is…`) and reads of a field other than
/// `data` (a variable of the same name declared inside counts too: the safe side).
fn data_reads(stmts: &[crate::ir::Stmt], e: &str) -> i64 {
    let mut n = 0;
    crate::syntax::walk_exprs(&mut stmts.to_vec(), &mut |x| match &x.kind {
        ExprKind::Var(v) if v == e => n += 1,
        ExprKind::StdCall { name, args, .. } if name.starts_with("#nil.is") => {
            if matches!(args.first().map(|a| &a.kind), Some(ExprKind::Var(v)) if v == e) {
                n -= 1;
            }
        }
        ExprKind::Field(b, f) if f != "data" && event_of(b) == Some(e) => n -= 1,
        _ => {}
    });
    n
}

/// A value made new here, which nothing else holds (TS too).
fn fresh(e: &Expr, fresh_fns: &BTreeSet<String>) -> bool {
    match &e.kind {
        ExprKind::Array(_) | ExprKind::Record(_) => true,
        ExprKind::Method { name, .. } => FRESH_METHODS.contains(&name.as_str()),
        ExprKind::StdCall { name, .. } => {
            ["map.", "list.", "str.", "json.", "#map.", "#set.", "#arr.", "#ta.", "#bits.", "#coll.", "simd."]
                .iter()
                .any(|p| name.starts_with(p))
        }
        ExprKind::Call { name, .. } => name == "range" || fresh_fns.contains(name),
        ExprKind::Cond(_, a, b) => fresh(a, fresh_fns) && fresh(b, fresh_fns),
        _ => false,
    }
}
