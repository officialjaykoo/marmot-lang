//! Bounds-check elimination by loop versioning (LLVM's loop versioning and IRCE, the
//! induction-variable facts of Go's prove pass and of V8 TurboFan; Static Hermes removes checks
//! the same way where types are known).
//!
//! A loop whose counter `c` is at least 0 when the loop starts, only grows, and is tested against
//! a bound that the body does not change (`while (c < e)`, `c <= e`, the counted `for`) is
//! compiled twice. One test before the loop picks the copy that runs:
//! - for every array, typed array or `BitSet` local `xs` that the body reads or writes at `c`:
//!   `e <= xs.length` (`e < xs.length` for `c <= e`), and `c >= 0` at the start;
//! - in the *full* form, where the body mentions `xs` only as `xs[c]`, `xs[c] = v` and
//!   `xs.length`: also `xs` held alone (when the body writes it), a `boolean[]` stored one byte
//!   per element, and reuse counting (`MARMOT_LEAK_CHECK`) off. Its element pointer and length are
//!   then loaded once, before the loop.
//!
//! The fast copy reads and writes `xs[c]` with no bounds check (and, in the full form, with no
//! uniqueness or form check and no reload of the pointer); the other copy is the loop as it was,
//! with the same checks, runtime calls and messages. A program means the same either way.
//!
//! Why the facts hold:
//! - under the uses allowed (`xs[i]`, `xs[i] = v`, `.length`) an array's length never shrinks:
//!   `xs[i] = v` outside stops the program or appends;
//! - `0 <= c < xs.length` is made where the body starts (the loop test has just passed) and is
//!   forgotten at the first statement that assigns `c` (`statements.rs`);
//! - in the full form no runtime function sees `xs` inside the loop (no copy, no growth, no change
//!   of form), and each write takes the variable's only reference and gives it back.

use super::*;

/// The element pointer and length of an array loaded before a full-form loop.
#[derive(Clone, Copy)]
pub(crate) struct Hoist {
    pub(crate) data: Value,
    pub(crate) len: Value,
}

/// How the body uses one array local.
#[derive(Default)]
struct Use {
    at_c: usize,
    at_other: usize,
    writes: usize,
    other: usize,
}

struct Scan<'a> {
    c: &'a str,
    cands: &'a BTreeMap<String, NTy>,
    uses: BTreeMap<String, Use>,
}

impl Scan<'_> {
    fn cand<'e>(&self, e: &'e Expr) -> Option<&'e str> {
        match &e.kind {
            ExprKind::Var(v) if self.cands.contains_key(v) => Some(v),
            _ => None,
        }
    }

    fn at(&mut self, a: &str, i: &Expr, write: bool) {
        let at_c = matches!(&i.kind, ExprKind::Var(v) if v == self.c);
        let u = self.uses.entry(a.to_string()).or_default();
        if at_c {
            u.at_c += 1;
        } else {
            u.at_other += 1;
        }
        if write {
            u.writes += 1;
        }
        self.expr(i);
    }

    fn other(&mut self, a: &str) {
        self.uses.entry(a.to_string()).or_default().other += 1;
    }

    fn expr(&mut self, e: &Expr) {
        match &e.kind {
            ExprKind::Index(a, i) if self.cand(a).is_some() => {
                let a = self.cand(a).expect("candidate").to_string();
                self.at(&a, i, false);
            }
            ExprKind::StdCall { name, args, .. }
                if matches!(name.as_str(), "#arr.get" | "#arr.row")
                    && args.len() == 2
                    && self.cand(&args[0]).is_some() =>
            {
                let a = self.cand(&args[0]).expect("candidate").to_string();
                self.at(&a, &args[1], false);
            }
            ExprKind::Method { recv, name, args, .. }
                if name == "get"
                    && args.len() == 1
                    && self.cand(recv).is_some_and(|a| matches!(self.cands[a], NTy::BitSet)) =>
            {
                let a = self.cand(recv).expect("candidate").to_string();
                self.at(&a, &args[0], false);
            }
            ExprKind::Field(b, f) if f == "length" && self.cand(b).is_some() => {}
            ExprKind::Var(v) if self.cands.contains_key(v) => self.other(v),
            ExprKind::Lambda { .. } => {
                // an arrow function that mentions the array: not followed
                let mut m = BTreeMap::new();
                count_vars(e, &mut m);
                for k in m.keys().filter(|k| self.cands.contains_key(*k)).cloned().collect::<Vec<_>>() {
                    self.other(&k);
                }
            }
            _ => {
                let mut kids = Vec::new();
                super::super::live::children(e, &mut kids);
                for k in kids {
                    self.expr(k);
                }
            }
        }
    }

    fn block(&mut self, b: &[Stmt]) {
        for s in b {
            match &s.kind {
                StmtKind::Let { value, .. }
                | StmtKind::Expr(value)
                | StmtKind::Return(value)
                | StmtKind::Throw(value) => self.expr(value),
                StmtKind::Assign { name, value, .. } => {
                    if self.cands.contains_key(name) {
                        if let ExprKind::StdCall { name: f, args, .. } = &value.kind {
                            if matches!(f.as_str(), "#arr.assign" | "#ta.assign" | "#bits.set")
                                && args.len() == 3
                                && matches!(&args[0].kind, ExprKind::Var(v) if v == name)
                            {
                                self.at(name, &args[1], true);
                                self.expr(&args[2]);
                                continue;
                            }
                        }
                        self.other(name);
                    }
                    self.expr(value);
                }
                StmtKind::If { cond, then, els } => {
                    self.expr(cond);
                    self.block(then);
                    if let Some(e) = els {
                        self.block(e);
                    }
                }
                StmtKind::While { cond, body, .. } => {
                    self.expr(cond);
                    self.block(body);
                }
                StmtKind::ForRange { start, end, body, .. } => {
                    self.expr(start);
                    self.expr(end);
                    self.block(body);
                }
                StmtKind::ForOf { iter, body, .. } => {
                    self.expr(iter);
                    self.block(body);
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
}

/// A loop to compile twice: the counter, its bound, and the arrays it proves positions of.
pub(crate) struct Plan {
    counter: String,
    /// `c < bound` (else `c <= bound`).
    lt: bool,
    bound: Expr,
    /// The bound is `xs.length` of the one array in `arrays` (the test needs nothing).
    self_bound: bool,
    /// `c >= 0` at the start is not known: tested.
    test_start: bool,
    /// Array, full form, written.
    arrays: Vec<(String, bool, bool)>,
}

impl Plan {
    pub(crate) fn counter(&self) -> &str {
        &self.counter
    }
}

impl FnGen<'_, '_, '_> {
    /// `Some(hoist)` when `xs[i]` is known to be inside here (`hoist`: loaded before the loop).
    pub(crate) fn known_at(&self, xs: &Expr, i: &Expr) -> Option<Option<Hoist>> {
        let (ExprKind::Var(a), ExprKind::Var(c)) = (&xs.kind, &i.kind) else { return None };
        self.known.iter().any(|(x, y)| x == a && y == c).then(|| self.hoists.get(a).copied())
    }

    /// Forgets the facts about counters that statement `s` assigns.
    pub(crate) fn forget_known(&mut self, s: &Stmt) {
        if self.known.is_empty() {
            return;
        }
        let mut names = BTreeSet::new();
        super::ranges::assigned(std::slice::from_ref(s), &mut names);
        self.known.retain(|(_, c)| !names.contains(c));
    }

    /// Whether `e` has the same value everywhere in a loop whose body assigns `assigned`.
    fn invariant(&self, e: &Expr, assigned: &BTreeSet<String>) -> bool {
        match &e.kind {
            ExprKind::Int(_) => true,
            ExprKind::Var(v) => !assigned.contains(v) && matches!(self.vars.get(v), Some((_, NTy::Int))),
            ExprKind::Field(x, f) if f == "length" => match &x.kind {
                ExprKind::Var(v) => {
                    !assigned.contains(v)
                        && matches!(
                            self.vars.get(v).map(|(_, t)| self.res(t)),
                            Some(NTy::Arr(_) | NTy::Typed(_) | NTy::BitSet)
                        )
                }
                _ => false,
            },
            ExprKind::Binary(BinOp::Add | BinOp::Sub, a, b) => {
                self.invariant(a, assigned) && self.invariant(b, assigned)
            }
            _ => false,
        }
    }

    /// The value of an invariant bound (`invariant`), with no reference counting.
    fn invariant_value(&mut self, e: &Expr) -> R<Value> {
        Ok(match &e.kind {
            ExprKind::Int(k) => self.b.ins().iconst(I64, *k),
            ExprKind::Var(v) => {
                let (var, _) = self.vars.get(v).cloned().ok_or_else(|| self.err(e.span, "this loop bound"))?;
                self.b.use_var(var)
            }
            ExprKind::Field(x, _) => {
                let ExprKind::Var(v) = &x.kind else { return Err(self.err(e.span, "this loop bound")) };
                let (var, _) = self.vars.get(v).cloned().ok_or_else(|| self.err(e.span, "this loop bound"))?;
                let p = self.b.use_var(var);
                self.arr_len(p)
            }
            ExprKind::Binary(op, a, b) => {
                let (a, b) = (self.invariant_value(a)?, self.invariant_value(b)?);
                if *op == BinOp::Add {
                    self.b.ins().iadd(a, b)
                } else {
                    self.b.ins().isub(a, b)
                }
            }
            _ => return Err(self.err(e.span, "this loop bound")),
        })
    }

    /// The plan for a loop with counter `c` tested `c < bound` (`lt`) or `c <= bound`, whose
    /// body (with the test and bound) is `scan`; `start_known`: `c >= 0` holds at the start.
    fn plan_for(
        &self,
        c: &str,
        lt: bool,
        bound: &Expr,
        body: &[Stmt],
        extra: &[&Expr],
        start_known: bool,
    ) -> Option<Plan> {
        let mut assigned = BTreeSet::new();
        super::ranges::assigned(body, &mut assigned);
        let cands: BTreeMap<String, NTy> = self
            .vars
            .iter()
            .filter_map(|(n, (_, t))| match self.res(t) {
                t @ (NTy::Arr(_) | NTy::Typed(_) | NTy::BitSet) => Some((n.clone(), t)),
                _ => None,
            })
            .collect();
        let mut scan = Scan { c, cands: &cands, uses: BTreeMap::new() };
        scan.block(body);
        for e in extra {
            scan.expr(e);
        }
        // the bound: invariant, or the length of the one array it proves positions of
        let self_arr = match &bound.kind {
            ExprKind::Field(x, f) if f == "length" && lt && !self.invariant(bound, &assigned) => match &x.kind {
                ExprKind::Var(v) if cands.contains_key(v) => Some(v.clone()),
                _ => return None,
            },
            _ if self.invariant(bound, &assigned) => None,
            _ => return None,
        };
        let mut arrays = Vec::new();
        for (a, u) in &scan.uses {
            if u.other > 0 || u.at_c == 0 || self_arr.as_ref().is_some_and(|s| s != a) {
                continue;
            }
            let t = &cands[a];
            let (heap_elem, record) = match t {
                NTy::Arr(et) => (et.heap(), self.inline_layout(et).is_some()),
                _ => (false, false),
            };
            let held = self.held.contains(a);
            let full = u.at_other == 0 && !record && (u.writes == 0 || (held && !heap_elem));
            arrays.push((a.clone(), full, u.writes > 0));
        }
        if arrays.is_empty() {
            return None;
        }
        Some(Plan {
            counter: c.to_string(),
            lt,
            bound: bound.clone(),
            self_bound: self_arr.is_some(),
            test_start: !start_known,
            arrays,
        })
    }

    /// The plan for a counted `for` (`var` from `start` while `var < end`).
    pub(crate) fn plan_range(&self, var: &str, start: &Expr, end: &Expr, body: &[Stmt]) -> Option<Plan> {
        let mut assigned = BTreeSet::new();
        super::ranges::assigned(body, &mut assigned);
        if assigned.contains(var) {
            return None;
        }
        self.plan_for(var, true, end, body, &[end], self.range_of(start).0 >= 0)
    }

    /// The plan for `while (cond)`: a conjunct `c < e` / `c <= e` (or `e > c`, `e >= c`) of the
    /// test with an `int` counter the body only increases. Called after `loop_entry`.
    pub(crate) fn plan_while(&self, cond: &Expr, body: &[Stmt]) -> Option<Plan> {
        let mut parts = Vec::new();
        fn conj<'e>(e: &'e Expr, out: &mut Vec<&'e Expr>) {
            match &e.kind {
                ExprKind::Binary(BinOp::And, a, b) => {
                    conj(a, out);
                    conj(b, out);
                }
                _ => out.push(e),
            }
        }
        conj(cond, &mut parts);
        for p in parts {
            let ExprKind::Binary(op, a, b) = &p.kind else { continue };
            let (c, lt, bound) = match (op, &a.kind, &b.kind) {
                (BinOp::Lt, ExprKind::Var(c), _) => (c, true, &**b),
                (BinOp::Le, ExprKind::Var(c), _) => (c, false, &**b),
                (BinOp::Gt, _, ExprKind::Var(c)) => (c, true, &**a),
                (BinOp::Ge, _, ExprKind::Var(c)) => (c, false, &**a),
                _ => continue,
            };
            if !matches!(self.vars.get(c), Some((_, NTy::Int))) || !self.only_grows(c, body) {
                continue;
            }
            let start_known = self.ranges.get(c).is_some_and(|r| r.0 >= 0);
            if let Some(plan) = self.plan_for(c, lt, bound, body, &[cond], start_known) {
                return Some(plan);
            }
        }
        None
    }

    /// Compiles a loop (`go` compiles it once) as two copies chosen by one test before it.
    /// `start`: the counter's value where the loop starts.
    pub(crate) fn versioned(&mut self, plan: Plan, start: Value, go: &mut dyn FnMut(&mut Self) -> R<()>) -> R<()> {
        let mut ok = self.b.ins().iconst(I8, 1);
        if plan.test_start {
            let nonneg = self.b.ins().icmp_imm_s(IntCC::SignedGreaterThanOrEqual, start, 0);
            ok = self.b.ins().band(ok, nonneg);
        }
        let bound = if plan.self_bound { None } else { Some(self.invariant_value(&plan.bound)?) };
        let mut hoists = Vec::new();
        let mut counted = false;
        for (a, full, writes) in &plan.arrays {
            let (var, t) = self.vars.get(a).cloned().ok_or_else(|| format!("loop versioning: `{a}` (compiler bug)"))?;
            let p = self.b.use_var(var);
            let len = self.arr_len(p);
            if let Some(e) = bound {
                let cc = if plan.lt { IntCC::SignedLessThanOrEqual } else { IntCC::SignedLessThan };
                let inside = self.b.ins().icmp(cc, e, len);
                ok = self.b.ins().band(ok, inside);
            }
            if !*full {
                continue;
            }
            if *writes {
                let unique = self.unique_inline(p);
                ok = self.b.ins().band(ok, unique);
                counted = true;
            }
            if matches!(self.res(&t), NTy::Arr(ref et) if self.res(et) == NTy::Bool) {
                let heap = self.load(p, 1);
                let packed = self.b.ins().icmp_imm_s(IntCC::Equal, heap, 2);
                ok = self.b.ins().band(ok, packed);
            }
            let data = self.load(p, 2);
            hoists.push((a.clone(), Hoist { data, len }));
        }
        if counted {
            let flag = self.reuse_flag();
            let off = self.b.ins().icmp_imm_s(IntCC::Equal, flag, 0);
            ok = self.b.ins().band(ok, off);
        }
        let (fast, slow, join) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
        self.b.ins().brif(ok, fast, &[], slow, &[]);
        let (held0, ranges0, known0, hoists0) =
            (self.held.clone(), self.ranges.clone(), self.known.clone(), self.hoists.clone());

        self.b.switch_to_block(fast);
        self.b.seal_block(fast);
        self.hoists.extend(hoists);
        self.next_known = plan.arrays.iter().map(|(a, ..)| (a.clone(), plan.counter.clone())).collect();
        go(self)?;
        self.b.ins().jump(join, &[]);
        let held_fast = std::mem::replace(&mut self.held, held0);
        self.ranges = ranges0;
        self.known = known0;
        self.hoists = hoists0;
        self.next_known.clear();

        self.b.switch_to_block(slow);
        self.b.seal_block(slow);
        go(self)?;
        self.b.ins().jump(join, &[]);
        if self.held != held_fast {
            return Err("loop versioning: owned values differ after the two copies (compiler bug)".into());
        }
        self.b.switch_to_block(join);
        self.b.seal_block(join);
        Ok(())
    }

    /// `xs[ie]` (`p`, `iv`: their values): with no check where the position is known (`elem_load`).
    pub(crate) fn elem_read(&mut self, xs: &Expr, ie: &Expr, p: Value, iv: Value, checked: bool) -> R<Value> {
        match self.known_at(xs, ie) {
            Some(Some(h)) => {
                let t = self.ty_of(xs)?;
                Ok(self.hoisted_load(h, iv, &t))
            }
            Some(None) => self.elem_load(xs, p, iv, false),
            None => self.elem_load(xs, p, iv, checked),
        }
    }

    /// Element `i` of the array (`at`: its type) whose pointer was loaded before the loop.
    pub(crate) fn hoisted_load(&mut self, h: Hoist, i: Value, at: &NTy) -> Value {
        let fl = MemFlagsData::trusted();
        match self.res(at) {
            NTy::Typed(k) => self.ta_load_in(h.data, i, k),
            NTy::BitSet => self.bit_read_in(h.data, i),
            NTy::Arr(et) if self.res(&et) == NTy::Bool => {
                let addr = self.b.ins().iadd(h.data, i);
                self.b.ins().uload8(I64, fl, addr, 0)
            }
            NTy::Arr(et) => {
                let off = self.b.ins().ishl_imm_u(i, 3);
                let addr = self.b.ins().iadd(h.data, off);
                self.word_load(addr, &et)
            }
            _ => {
                let off = self.b.ins().ishl_imm_u(i, 3);
                let addr = self.b.ins().iadd(h.data, off);
                self.b.ins().load(I64, fl, addr, 0)
            }
        }
    }

    /// Stores `x` (a scalar) at element `i` of an array whose pointer was loaded before the loop.
    pub(crate) fn hoisted_store(&mut self, h: Hoist, i: Value, x: Value, at: &NTy) {
        let fl = MemFlagsData::trusted();
        match self.res(at) {
            NTy::Arr(et) if self.res(&et) == NTy::Bool => {
                let addr = self.b.ins().iadd(h.data, i);
                self.b.ins().istore8(fl, x, addr, 0);
            }
            _ => {
                let off = self.b.ins().ishl_imm_u(i, 3);
                let addr = self.b.ins().iadd(h.data, off);
                self.word_store(addr, x);
            }
        }
    }

    /// The array a write in a full-form loop gave its reference to must be the variable's: a
    /// write that copied it instead would leave the pointer loaded before the loop stale.
    pub(crate) fn took_array(&self, xs: &Expr) -> R<()> {
        match &xs.kind {
            ExprKind::Var(a) if !self.held.contains(a) => Ok(()),
            _ => Err(self.err(xs.span, "a write in a versioned loop that does not take the array (compiler bug)")),
        }
    }
}
