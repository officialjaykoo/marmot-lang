//! Reading `xs[i]`. TS gives the element, or `undefined` when `i` is not a position of `xs`.
//!
//! - **Provably inside** (`for (let i = a; i < xs.length; i++)` with `a >= 0`, `xs[i - 1]` when
//!   `a >= 1`, `xs[i + 1]` when the bound is `xs.length - 1` …): the read is the element itself
//!   (`#arr.get`). The proof is the small linear one `linear::provable` makes from the facts of
//!   the enclosing counted loops (`range_facts`).
//! - **Otherwise** the read is an `Option<T>` (`undefined` is `none`). An `Option<number>` used
//!   in arithmetic or a comparison gives what TS gives for `undefined`: `NaN`, and false for
//!   `<`, `<=`, `>`, `>=`; `===` is false against a value; as a condition it is false.
//! - **Row of a row** (`grid[r][c]`, `grid[r].length`, `grid[r].map(…)`): TS throws a
//!   `TypeError` when `grid[r]` is `undefined`; the program stops there (`#arr.row`).
//!
//! All the rewrites read the expression more than once, so they apply only to expressions
//! without calls (`pure`); anything else asks for a `const` first.

use super::*;
use crate::linear::{provable, Lin};

pub(crate) type L = Lin<String>;

fn is_len(a: &str) -> bool {
    a.ends_with(".length")
}

/// The names an atom (`i`, `xs.length`, `grid[r].length`) mentions.
fn mentions(atom: &str, name: &str) -> bool {
    atom.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$')).any(|t| t == name)
}

impl Checker {
    /// Forgets the facts about a name that is declared again (a shadowing variable).
    pub(crate) fn forget_facts(&mut self, name: &str) {
        self.range_facts.retain(|f| !f.terms.keys().any(|a| mentions(a, name)));
    }

    /// `e` as `c + Σ k·atom`: integer variables, `xs.length` and `grid[r].length` are atoms.
    /// `loop_var` is a variable of a loop about to be checked (not declared yet).
    pub(crate) fn lin_of(&self, e: &Expr, loop_var: Option<&str>) -> Option<L> {
        match &e.kind {
            ExprKind::Int(k) => Some(L::konst(*k)),
            ExprKind::Var(v) => {
                let int =
                    loop_var == Some(v.as_str()) || self.lookup(v).is_some_and(|i| self.resolve(&i.ty) == Ty::Int);
                int.then(|| L::atom(v.clone()))
            }
            ExprKind::Field(r, f) if f == "length" => {
                let path = self.path_text(r, loop_var)?;
                Some(L::atom(format!("{path}.length")))
            }
            ExprKind::Binary(BinOp::Add, a, b) => self.lin_of(a, loop_var)?.add(&self.lin_of(b, loop_var)?, 1),
            ExprKind::Binary(BinOp::Sub, a, b) => self.lin_of(a, loop_var)?.add(&self.lin_of(b, loop_var)?, -1),
            ExprKind::Binary(BinOp::Mul, a, b) => {
                let (a, b) = (self.lin_of(a, loop_var)?, self.lin_of(b, loop_var)?);
                match (a.as_const(), b.as_const()) {
                    (Some(k), _) => b.scale(k),
                    (_, Some(k)) => a.scale(k),
                    _ => None,
                }
            }
            ExprKind::Unary(UnOp::Neg, a) => self.lin_of(a, loop_var)?.scale(-1),
            _ => None,
        }
    }

    /// `xs`, `grid[r]`, `grid[r + 1]`: an array named by a path of variables and integer
    /// positions (the text is what facts about its length are filed under).
    pub(crate) fn path_text(&self, e: &Expr, loop_var: Option<&str>) -> Option<String> {
        match &e.kind {
            ExprKind::Var(v) => Some(v.clone()),
            ExprKind::Index(a, i) => {
                let at = self.lin_of(i, loop_var)?;
                Some(format!("{}[{}]", self.path_text(a, loop_var)?, at.show(&|x: &String| x.clone())))
            }
            ExprKind::StdCall { name, args, .. }
                if matches!(name.as_str(), "#arr.get" | "#arr.row") && args.len() == 2 =>
            {
                let at = self.lin_of(&args[1], loop_var)?;
                Some(format!("{}[{}]", self.path_text(&args[0], loop_var)?, at.show(&|x: &String| x.clone())))
            }
            _ => None,
        }
    }

    /// Facts from `for (let var = start; var < end; var++)` inside its body: `var >= start`
    /// and `var < end` (`end - var - 1 >= 0`).
    pub(crate) fn range_facts_for(&self, var: &str, start: &Expr, end: &Expr) -> Vec<L> {
        let mut out = Vec::new();
        let v = L::atom(var.to_string());
        if let Some(f) = self.lin_of(start, Some(var)).and_then(|s| v.add(&s, -1)) {
            out.push(f);
        }
        if let Some(f) = self.lin_of(end, Some(var)).and_then(|e| e.add(&v, -1)).and_then(|f| f.add(&L::konst(1), -1)) {
            out.push(f);
        }
        out
    }

    /// `idx` surely is a position of the array `xs` under `facts`: `0 <= idx < xs.length`.
    pub(crate) fn in_range(&self, facts: &[L], xs: &Expr, idx: &Expr, loop_var: Option<&str>) -> bool {
        let (Some(path), Some(i)) = (self.path_text(xs, loop_var), self.lin_of(idx, loop_var)) else { return false };
        let len = L::atom(format!("{path}.length"));
        let Some(hi) = len.add(&i, -1).and_then(|h| h.add(&L::konst(1), -1)) else { return false };
        provable(&i, facts, &|a: &String| is_len(a)) && provable(&hi, facts, &|a: &String| is_len(a))
    }

    /// `e` has no call and no side effect, so reading it twice gives the same value.
    pub(crate) fn pure(&self, e: &Expr) -> bool {
        match &e.kind {
            ExprKind::Var(_) | ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Bool(_) | ExprKind::Str(_) => true,
            ExprKind::Field(a, _) | ExprKind::Unary(_, a) => self.pure(a),
            ExprKind::Index(a, b) | ExprKind::Binary(_, a, b) => self.pure(a) && self.pure(b),
            ExprKind::Cond(a, b, c) => self.pure(a) && self.pure(b) && self.pure(c),
            ExprKind::StdCall { name, args, .. } => {
                (name.starts_with("#num.")
                    || name.starts_with("Math.")
                    || matches!(name.as_str(), "#arr.get" | "#arr.row" | "#nil.value" | "#nil.is" | "str.len"))
                    && args.iter().all(|a| self.pure(a))
            }
            ExprKind::Method { recv, name, args, .. } => {
                matches!(name.as_str(), "at" | "charCodeAt" | "codePointAt" | "indexOf" | "includes" | "charAt")
                    && self.pure(recv)
                    && args.iter().all(|a| self.pure(a))
            }
            _ => false,
        }
    }

    /// `x`, an `Option<int>` or `Option<float>` read by arithmetic or a comparison, as a
    /// `float`: its value, or NaN for `undefined` (what TS computes with).
    pub(crate) fn option_as_float(&mut self, x: &mut Expr, inner: &Ty) {
        let span = x.span;
        let orig = x.clone();
        let is = Expr { kind: std_call("#nil.is", vec![orig.clone()]), span, ty: Ty::Bool };
        let mut val = Expr { kind: std_call("#nil.value", vec![orig]), span, ty: inner.clone() };
        if *inner == Ty::Int {
            self.coerce(&mut val, &Ty::Int, &Ty::Float);
        }
        let nan = Expr { kind: ExprKind::Float(f64::NAN), span, ty: Ty::Float };
        *x = Expr { kind: ExprKind::Cond(Box::new(is), Box::new(val), Box::new(nan)), span, ty: Ty::Float };
    }

    /// The `Option<int | float>` an operand has, when it may be read as a number (`option_as_float`).
    pub(crate) fn numeric_option(&self, x: &Expr, t: &Ty) -> Option<Ty> {
        let Ty::Option(inner) = self.resolve(t) else { return None };
        let inner = self.resolve(&inner);
        (matches!(inner, Ty::Int | Ty::Float) && self.pure(x)).then_some(inner)
    }

    /// `e` is an `xs[i]` read whose position is not proven, used where TS reads into the element.
    pub(crate) fn is_row_read(&self, e: &Expr) -> bool {
        matches!(e.kind, ExprKind::Index(..)) && matches!(self.resolve(&e.ty), Ty::Option(_))
    }

    /// `xs[i]` of an unproven position, read where TS reads a row (`grid[r][c]`, `grid[r].length`):
    /// the element itself, and the program stops when it is `undefined` (TS throws a TypeError).
    pub(crate) fn row_of(&mut self, e: &mut Expr) {
        let Ty::Option(inner) = self.resolve(&e.ty.clone()) else { return };
        if !matches!(e.kind, ExprKind::Index(..)) {
            return;
        }
        let ExprKind::Index(xs, i) = std::mem::replace(&mut e.kind, ExprKind::Bool(false)) else { return };
        e.kind = ExprKind::StdCall { name: "#arr.row".into(), args: vec![*xs, *i], targs: Vec::new() };
        e.ty = *inner;
    }

    /// `a === b` where a side is an `Option` of a number, boolean or string (`xs[i] === 3`,
    /// `xs[i] === xs[j]`): `undefined` equals only `undefined`. The sides become
    /// `(is(a) && value(a) === b) === true` (`!==`: the same with `!==`, which flips it).
    /// Done only for sides that may be read twice. Returns whether it did.
    pub(crate) fn option_equality(&mut self, l: &mut Expr, r: &mut Expr, a: &Ty, b: &Ty) -> bool {
        let strish = |t: &Ty| {
            matches!(t, Ty::Str | Ty::StrLit(_))
                || matches!(t, Ty::Union(i) if i.iter().all(|x| matches!(x, Ty::StrLit(_))))
        };
        let class = |t: &Ty| match t {
            Ty::Int | Ty::Float => Some(0),
            Ty::Bool => Some(1),
            t if strish(t) => Some(2),
            _ => None,
        };
        let part = |t: &Ty| -> Option<(bool, Ty)> {
            match t {
                Ty::Option(i) => {
                    let i = self.resolve(i);
                    class(&i).map(|_| (true, i))
                }
                t => class(t).map(|_| (false, t.clone())),
            }
        };
        let (Some((lo, li)), Some((ro, ri))) = (part(a), part(b)) else { return false };
        if !(lo || ro) || class(&li) != class(&ri) || (lo && !self.pure(l)) || (ro && !self.pure(r)) {
            return false;
        }
        let span = l.span;
        let typed = |k: ExprKind, ty: Ty| Expr { kind: k, span, ty };
        let is = |x: &Expr| typed(std_call("#nil.is", vec![x.clone()]), Ty::Bool);
        let mut lv = if lo { typed(std_call("#nil.value", vec![l.clone()]), li.clone()) } else { l.clone() };
        let mut rv = if ro { typed(std_call("#nil.value", vec![r.clone()]), ri.clone()) } else { r.clone() };
        if li == Ty::Int && ri == Ty::Float {
            self.coerce(&mut lv, &Ty::Int, &Ty::Float);
        } else if li == Ty::Float && ri == Ty::Int {
            self.coerce(&mut rv, &Ty::Int, &Ty::Float);
        }
        let bin = |op: BinOp, x: Expr, y: Expr| typed(ExprKind::Binary(op, Box::new(x), Box::new(y)), Ty::Bool);
        let same = bin(BinOp::Eq, lv, rv);
        let all = match (lo, ro) {
            (true, true) => {
                let not_l = typed(ExprKind::Unary(UnOp::Not, Box::new(is(l))), Ty::Bool);
                let both_or_none = bin(BinOp::Eq, is(l), is(r));
                bin(BinOp::And, both_or_none, bin(BinOp::Or, not_l, same))
            }
            (true, false) => bin(BinOp::And, is(l), same),
            _ => bin(BinOp::And, is(r), same),
        };
        *l = all;
        *r = typed(ExprKind::Bool(true), Ty::Bool);
        true
    }

    /// Every change of `name` in `body` is `name[i] = v` with `i` a position of the array under
    /// the facts of the loop `var` (so its length never changes).
    pub(crate) fn stores_in_range(&self, body: &Block, name: &str, facts: &[L], var: &str) -> bool {
        fn walk<'a>(b: &'a Block, out: &mut Vec<&'a Stmt>) {
            for s in b {
                match &s.kind {
                    StmtKind::Assign { .. } => out.push(s),
                    StmtKind::If { then, els, .. } => {
                        walk(then, out);
                        if let Some(e) = els {
                            walk(e, out);
                        }
                    }
                    StmtKind::Switch { cases, default, .. } => {
                        cases.iter().for_each(|c| walk(&c.body, out));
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
        let mut all = Vec::new();
        walk(body, &mut all);
        all.into_iter().all(|s| {
            let StmtKind::Assign { name: n, value, .. } = &s.kind else { return true };
            if n != name {
                return true;
            }
            match &value.kind {
                ExprKind::StdCall { name: f, args, .. } if f == "#arr.assign" && args.len() == 3 => {
                    matches!(&args[0].kind, ExprKind::Var(v) if v == name)
                        && self.in_range(facts, &args[0], &args[1], Some(var))
                }
                _ => false,
            }
        })
    }
}

/// Names whose value is replaced or has elements changed in `b`, other than by
/// `p.f = v` / `p.f += v` with a plain number, string or boolean `v` (the keys of `p` stay in
/// their place). `JSON.stringify` trusts the literal a `const` started as only for the others.
pub(crate) fn order_changed(b: &Block) -> BTreeSet<String> {
    fn plain(e: &Expr) -> bool {
        matches!(
            e.kind,
            ExprKind::Int(_)
                | ExprKind::Float(_)
                | ExprKind::Str(_)
                | ExprKind::Bool(_)
                | ExprKind::Binary(..)
                | ExprKind::Template { .. }
        )
    }
    fn field_update(name: &str, value: &Expr) -> bool {
        let ExprKind::Record(fs) = &value.kind else { return false };
        matches!(fs.first(), Some(RecField::Spread(Expr { kind: ExprKind::Var(n), .. })) if n == name)
            && fs.len() == 2
            && matches!(&fs[1], RecField::Field(_, v) if plain(v))
    }
    fn walk(b: &Block, out: &mut BTreeSet<String>) {
        for s in b {
            match &s.kind {
                StmtKind::Assign { name, value, mutation } => {
                    if !(*mutation && field_update(name, value)) {
                        out.insert(name.clone());
                    }
                }
                StmtKind::If { then, els, .. } => {
                    walk(then, out);
                    if let Some(e) = els {
                        walk(e, out);
                    }
                }
                StmtKind::Switch { cases, default, .. } => {
                    cases.iter().for_each(|c| walk(&c.body, out));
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
    let mut out = BTreeSet::new();
    walk(b, &mut out);
    out
}
