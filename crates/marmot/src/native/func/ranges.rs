//! Overflow-check elimination: what an `int` local can hold, as an interval, so that `+`, `-`
//! and `*` whose result provably stays within ±2^53 compile to the plain machine instruction
//! (no overflow test, no exactness test): inside ±2^53 every integer is exact. An `int` can
//! also be an exact double beyond that (2^53 + 2), so an unknown value is the whole `i64` range.
//!
//! The facts, in program order through one function (local names are unique, see
//! `live::Renamer`):
//! - a `let` or an assignment gives the value's interval (`const n = 5000000` is `[n, n]`,
//!   `xs.length` is `[0, 2^53 - 1]`, `x % 10` is `(-10, 10)`);
//! - a loop forgets what its body assigns, except a counter only ever increased by a
//!   non-negative amount (`i++`, `j += i` with `i >= 0`), which keeps its value at the loop's
//!   start as the lower bound (decreased counters keep the upper bound);
//! - the test of a `while` (`i <= n`, `j < xs.length`, joined by `&&`) bounds the counter until
//!   the body assigns it; a counted `for` bounds its variable by its start and end;
//! - after an `if` an assigned variable has the hull of both branches; `switch` and `try`
//!   forget what they assign.
//!
//! This is the standard interval domain (V8's and Go's bounds-check elimination use the same
//! loop-guard facts); nothing here changes what a program means, only which checks run.

use super::*;

pub(crate) type Rg = (i64, i64);
/// Beyond ±2^53 not every integer is a double: results there are checked.
pub(crate) const MAX: i64 = 1 << 53;
const FULL: Rg = (i64::MIN, i64::MAX);

/// The names a block assigns, nested blocks included.
pub(crate) fn assigned(b: &[Stmt], out: &mut BTreeSet<String>) {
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
            _ => {}
        }
    }
}

/// Every assignment to `name` in `b` (its value), nested blocks included.
fn assignments<'a>(b: &'a [Stmt], name: &str, out: &mut Vec<&'a Expr>) {
    for s in b {
        match &s.kind {
            StmtKind::Assign { name: n, value, .. } if n == name => out.push(value),
            StmtKind::If { then, els, .. } => {
                assignments(then, name, out);
                if let Some(e) = els {
                    assignments(e, name, out);
                }
            }
            StmtKind::Switch { cases, default, .. } => {
                for c in cases {
                    assignments(&c.body, name, out);
                }
                if let Some(d) = default {
                    assignments(d, name, out);
                }
            }
            StmtKind::ForOf { body, .. } | StmtKind::ForRange { body, .. } | StmtKind::While { body, .. } => {
                assignments(body, name, out)
            }
            StmtKind::Try { body, catch, finally } => {
                assignments(body, name, out);
                if let Some(c) = catch {
                    assignments(&c.body, name, out);
                }
                if let Some(f) = finally {
                    assignments(f, name, out);
                }
            }
            _ => {}
        }
    }
}

/// The interval of a checked result: inside ±2^53 as computed; else anything (the check lets
/// through any exact double).
fn clamp(lo: i128, hi: i128) -> Rg {
    if lo >= -(MAX as i128) && hi <= MAX as i128 && lo <= hi {
        (lo as i64, hi as i64)
    } else {
        FULL
    }
}

/// The exact interval of `a op b` (wider than ±2^53 when the operation could leave it).
fn arith(op: BinOp, a: Rg, b: Rg) -> Option<(i128, i128)> {
    let (a0, a1, b0, b1) = (a.0 as i128, a.1 as i128, b.0 as i128, b.1 as i128);
    Some(match op {
        BinOp::Add => (a0 + b0, a1 + b1),
        BinOp::Sub => (a0 - b1, a1 - b0),
        BinOp::Mul => {
            let ps = [a0 * b0, a0 * b1, a1 * b0, a1 * b1];
            (*ps.iter().min()?, *ps.iter().max()?)
        }
        _ => return None,
    })
}

impl FnGen<'_, '_, '_> {
    fn is_int_var(&self, v: &str) -> bool {
        matches!(self.vars.get(v), Some((_, NTy::Int)))
    }

    /// The interval of an `int` expression (`FULL` when nothing is known).
    pub(crate) fn range_of(&self, e: &Expr) -> Rg {
        match &e.kind {
            ExprKind::Int(k) => (*k, *k),
            ExprKind::Var(v) => self.ranges.get(v).copied().unwrap_or(FULL),
            ExprKind::Field(x, f) if f == "length" => match self.ty_of(x).map(|t| self.res(&t)) {
                Ok(NTy::Arr(_) | NTy::Str | NTy::Typed(_) | NTy::BitSet) => (0, MAX - 1),
                _ => FULL,
            },
            ExprKind::Binary(op @ (BinOp::Add | BinOp::Sub | BinOp::Mul), a, b) => {
                match arith(*op, self.range_of(a), self.range_of(b)) {
                    Some((lo, hi)) => clamp(lo, hi),
                    None => FULL,
                }
            }
            ExprKind::Binary(BinOp::Rem, a, b) => match &b.kind {
                ExprKind::Int(k) if *k > 0 && *k <= MAX => {
                    if self.range_of(a).0 >= 0 {
                        (0, k - 1)
                    } else {
                        (1 - k, k - 1)
                    }
                }
                _ => FULL,
            },
            ExprKind::Unary(UnOp::Neg, a) => match self.range_of(a) {
                (i64::MIN, _) => FULL,
                (lo, hi) => (-hi, -lo),
            },
            _ => FULL,
        }
    }

    /// Whether `l op r` (`int` `+`, `-`, `*`) provably stays within ±2^53.
    pub(crate) fn arith_safe(&self, op: BinOp, l: &Expr, r: &Expr) -> bool {
        arith(op, self.range_of(l), self.range_of(r)).is_some_and(|(lo, hi)| lo >= -(MAX as i128) && hi <= MAX as i128)
    }

    /// Records the value of `int` local `name` (a `let` or an assignment).
    pub(crate) fn set_range(&mut self, name: &str, value: &Expr) {
        if !self.is_int_var(name) {
            return;
        }
        let r = self.range_of(value);
        if r == FULL {
            self.ranges.remove(name);
        } else {
            self.ranges.insert(name.to_string(), r);
        }
    }

    /// The facts that hold at the head of a loop whose body (and test) is `body`: what the body
    /// assigns is forgotten, except counters that only grow (or only shrink).
    pub(crate) fn loop_entry(&mut self, body: &[Stmt]) {
        let mut names = BTreeSet::new();
        assigned(body, &mut names);
        let before = self.ranges.clone();
        for n in &names {
            self.ranges.remove(n);
        }
        let mut keep = Vec::new();
        for n in names.iter().filter(|n| self.is_int_var(n)) {
            let mut vals = Vec::new();
            assignments(body, n, &mut vals);
            let dirs: Vec<Option<i64>> = vals.iter().map(|e| self.step_dir(n, e)).collect();
            let start = before.get(n).copied().unwrap_or(FULL);
            if dirs.iter().all(|d| *d == Some(1)) && start.0 != FULL.0 {
                keep.push((n.clone(), (start.0, FULL.1)));
            } else if dirs.iter().all(|d| *d == Some(-1)) && start.1 != FULL.1 {
                keep.push((n.clone(), (FULL.0, start.1)));
            }
        }
        for (n, r) in keep {
            self.ranges.insert(n, r);
        }
    }

    /// `n + d` / `d + n` → +1 when d >= 0; `n - d` → -1 when d >= 0 (as known here).
    fn step_dir(&self, n: &str, e: &Expr) -> Option<i64> {
        let ExprKind::Binary(op, a, b) = &e.kind else { return None };
        let is_n = |x: &Expr| matches!(&x.kind, ExprKind::Var(v) if v == n);
        let d = match op {
            BinOp::Add if is_n(a) => b,
            BinOp::Add if is_n(b) => a,
            BinOp::Sub if is_n(a) => b,
            _ => return None,
        };
        (self.range_of(d).0 >= 0).then_some(if *op == BinOp::Sub { -1 } else { 1 })
    }

    /// Whether every assignment to `int` local `n` in `body` increases it (after `loop_entry`:
    /// what the body assigns is not known).
    pub(crate) fn only_grows(&self, n: &str, body: &[Stmt]) -> bool {
        let mut vals = Vec::new();
        assignments(body, n, &mut vals);
        vals.iter().all(|e| self.step_dir(n, e) == Some(1))
    }

    /// Narrows counters by a loop test that holds where the body starts (`i < n && …`).
    pub(crate) fn guard(&mut self, cond: &Expr) {
        let ExprKind::Binary(op, a, b) = &cond.kind else { return };
        if *op == BinOp::And {
            self.guard(a);
            self.guard(b);
            return;
        }
        let mut bound = |v: &Expr, op: BinOp, e: &Expr| {
            let ExprKind::Var(name) = &v.kind else { return };
            if !self.is_int_var(name) || !matches!(self.ty_of(e).map(|t| self.res(&t)), Ok(NTy::Int)) {
                return;
            }
            let (lo, hi) = self.ranges.get(name).copied().unwrap_or(FULL);
            let (elo, ehi) = self.range_of(e);
            let r = match op {
                BinOp::Lt => (lo, hi.min(ehi.saturating_sub(1))),
                BinOp::Le => (lo, hi.min(ehi)),
                BinOp::Gt => (lo.max(elo.saturating_add(1)), hi),
                BinOp::Ge => (lo.max(elo), hi),
                _ => return,
            };
            if r.0 <= r.1 {
                self.ranges.insert(name.clone(), r);
            }
        };
        let flip = |op: BinOp| match op {
            BinOp::Lt => BinOp::Gt,
            BinOp::Le => BinOp::Ge,
            BinOp::Gt => BinOp::Lt,
            BinOp::Ge => BinOp::Le,
            o => o,
        };
        bound(a, *op, b);
        bound(b, flip(*op), a);
    }

    /// The hull of two states (after the two branches of an `if`).
    pub(crate) fn join_ranges(a: &BTreeMap<String, Rg>, b: &BTreeMap<String, Rg>) -> BTreeMap<String, Rg> {
        a.iter().filter_map(|(k, x)| b.get(k).map(|y| (k.clone(), (x.0.min(y.0), x.1.max(y.1))))).collect()
    }
}
