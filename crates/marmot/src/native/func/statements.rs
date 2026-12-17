use super::*;

impl FnGen<'_, '_, '_> {
    // ---------- statements ----------

    pub(crate) fn jumps(&self) -> Jumps {
        let mut j = Jumps::default();
        for x in self.jumps.iter().rev() {
            match x {
                Jump::Loop { head, after, .. } => {
                    if j.brk.is_none() {
                        j.brk = Some(after.clone());
                    }
                    if j.cont.is_none() {
                        j.cont = Some(head.clone());
                    }
                }
                Jump::Switch { after, .. } => {
                    if j.brk.is_none() {
                        j.brk = Some(after.clone());
                    }
                }
                Jump::Try { live } => {
                    if j.exc.is_none() {
                        j.exc = Some(live.clone());
                    }
                }
            }
        }
        j
    }

    // ---------- exceptions ----------

    /// An exception is pending: free what this function owns and go to the innermost `catch`,
    /// or return (a value nobody reads) to the caller, which checks again.
    pub(crate) fn unwind(&mut self) {
        let held = self.held.clone();
        match self.handlers.last() {
            Some(h) => {
                let (blk, live, pinned) = (h.block, h.live.clone(), h.pinned);
                self.drop_dead(&live);
                self.drop_pinned_from(pinned);
                self.b.ins().jump(blk, &[]);
            }
            None => {
                self.drop_dead(&Set::new());
                self.drop_pinned_from(0);
                let zero = self.b.ins().iconst(I64, 0);
                self.b.ins().return_(&[zero]);
            }
        }
        self.held = held;
    }

    /// After a call that can throw: unwind when it did.
    pub(crate) fn check_exc(&mut self) {
        let pending = self.rt("marmot_exc_pending", &[]);
        let (unw, cont) = (self.b.create_block(), self.b.create_block());
        self.b.ins().brif(pending, unw, &[], cont, &[]);
        self.b.switch_to_block(unw);
        self.b.seal_block(unw);
        self.unwind();
        self.b.switch_to_block(cont);
        self.b.seal_block(cont);
    }

    /// `try { body } catch (e) { … }` (`finally` was made a `catch` that throws again).
    pub(crate) fn try_stmt(&mut self, body: &Block, c: &crate::ir::CatchClause, after: &Set) -> R<bool> {
        let j = self.jumps();
        let live = super::super::live::catch_live(c, after, &j);
        let cb = self.b.create_block();
        let mb = self.b.create_block();
        let held0 = self.held.clone();
        self.handlers.push(Handler { block: cb, live: live.clone(), pinned: self.pinned.len() });
        self.jumps.push(Jump::Try { live: live.clone() });
        let body_done = self.block(body, after);
        self.jumps.pop();
        self.handlers.pop();
        let body_done = body_done?;
        if !body_done {
            self.b.ins().jump(mb, &[]);
        }
        // the exception: every throw in the body dropped what is not live here
        self.b.switch_to_block(cb);
        self.b.seal_block(cb);
        self.held = held0.intersection(&live).cloned().collect();
        let v = self.rt("marmot_exc_take", &[]);
        let et = self.ty(&crate::errors::error_ty()).ok_or_else(|| self.err(c.span, "the type Error"))?;
        self.bind(&c.name, v, et, true);
        let lc = live_block(&c.body, after, &self.jumps());
        self.drop_dead(&lc);
        let catch_done = self.block(&c.body, after)?;
        if !catch_done {
            self.b.ins().jump(mb, &[]);
        }
        self.held = held0.intersection(after).cloned().collect();
        self.b.switch_to_block(mb);
        self.b.seal_block(mb);
        let done = body_done && catch_done;
        if done {
            self.b.ins().trap(TrapCode::unwrap_user(1));
        }
        Ok(done)
    }

    /// Compiles a block; `true` when it always ends in `return`/`break`/`continue`.
    pub(crate) fn block(&mut self, stmts: &[Stmt], after: &Set) -> R<bool> {
        let j = self.jumps();
        for (k, s) in stmts.iter().enumerate() {
            let live_after = live_block(&stmts[k + 1..], after, &j);
            if self.stmt(s, &live_after)? {
                return Ok(true);
            }
            self.drop_dead(&live_after);
        }
        Ok(false)
    }

    pub(crate) fn bind(&mut self, name: &str, v: Value, t: NTy, held: bool) {
        let var = self.b.declare_var(I64);
        self.b.def_var(var, v);
        if held && t.heap() {
            self.held.insert(name.to_string());
        }
        self.vars.insert(name.to_string(), (var, t));
    }

    pub(crate) fn stmt(&mut self, s: &Stmt, after: &Set) -> R<bool> {
        self.set_loc(s.span);
        // positions proven for a counter hold until a statement assigns it (`versions.rs`)
        self.forget_known(s);
        // `for...of`, `switch` and `try` forget the range facts of what they assign (`ranges.rs`)
        if !matches!(s.kind, StmtKind::ForOf { .. } | StmtKind::Switch { .. } | StmtKind::Try { .. }) {
            return self.stmt_inner(s, after);
        }
        let mut names = BTreeSet::new();
        super::ranges::assigned(std::slice::from_ref(s), &mut names);
        self.ranges.retain(|k, _| !names.contains(k));
        let r = self.stmt_inner(s, after);
        self.ranges.retain(|k, _| !names.contains(k));
        r
    }

    /// For `name = name + rest` on an owned string variable (`name` not read in `rest`): `rest`.
    fn append_rest<'e>(&self, name: &str, value: &'e Expr) -> Option<&'e Expr> {
        let ExprKind::Binary(BinOp::Add, l, rest) = &value.kind else { return None };
        if !matches!(&l.kind, ExprKind::Var(n) if n == name) || !self.held.contains(name) {
            return None;
        }
        if self.res(&self.ty_of(l).ok()?) != NTy::Str {
            return None;
        }
        let mut seen = BTreeMap::new();
        crate::native::live::count_vars(rest, &mut seen);
        (!seen.contains_key(name)).then_some(&**rest)
    }

    fn stmt_inner(&mut self, s: &Stmt, after: &Set) -> R<bool> {
        let j = self.jumps();
        match &s.kind {
            StmtKind::Let { name, value, .. } => {
                let mut a = after.clone();
                a.remove(name);
                self.set_ctx(&[value], &a);
                let (v, t) = self.expr(value)?;
                self.bind(name, v, t, true);
                self.set_range(name, value);
                Ok(false)
            }
            StmtKind::Assign { name, value, .. } => {
                let mut a = after.clone();
                a.remove(name);
                self.set_ctx(&[value], &a);
                if let Some(rest) = self.append_rest(name, value) {
                    // `s += x` on a string this function owns: the runtime appends in place
                    // when no one else holds it, else makes a new string
                    let (var, _) = self.vars.get(name).cloned().ok_or_else(|| self.err(s.span, "this assignment"))?;
                    let (x, _, owned) = self.borrow(rest)?;
                    let old = self.b.use_var(var);
                    let v = self.rt("marmot_str_append", &[old, x]);
                    self.release(x, owned);
                    self.b.def_var(var, v);
                    self.set_range(name, value);
                    return Ok(false);
                }
                let (v, _) = self.expr(value)?;
                let (var, t) = self.vars.get(name).cloned().ok_or_else(|| self.err(s.span, "this assignment"))?;
                if t.heap() {
                    if self.held.remove(name) {
                        let old = self.b.use_var(var);
                        self.drop_val(old);
                    }
                    self.held.insert(name.clone());
                }
                self.b.def_var(var, v);
                self.set_range(name, value);
                Ok(false)
            }
            StmtKind::If { cond, then, els } => {
                let empty: Block = Vec::new();
                let els = els.as_ref().unwrap_or(&empty);
                let lt = live_block(then, after, &j);
                let le = live_block(els, after, &j);
                let both: Set = lt.union(&le).cloned().collect();
                self.set_ctx(&[cond], &both);
                let (c, _) = self.expr(cond)?;
                let (tb, eb, mb) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
                self.b.ins().brif(c, tb, &[], eb, &[]);
                let held0 = self.held.clone();
                let mut done = true;
                // what the branches that go on own at their end (a variable both set, as
                // `errors::normalize` makes, is owned after the `if`)
                let mut ends: Option<Set> = None;
                let ranges0 = self.ranges.clone();
                let mut range_ends: Option<BTreeMap<String, super::ranges::Rg>> = None;
                for (blk, body, live) in [(tb, then, &lt), (eb, els, &le)] {
                    self.held = held0.clone();
                    self.ranges = ranges0.clone();
                    self.b.switch_to_block(blk);
                    self.b.seal_block(blk);
                    self.drop_dead(live);
                    if !self.block(body, after)? {
                        self.b.ins().jump(mb, &[]);
                        done = false;
                        range_ends = Some(match range_ends {
                            None => self.ranges.clone(),
                            Some(r) => Self::join_ranges(&r, &self.ranges),
                        });
                        ends = Some(match ends {
                            None => self.held.clone(),
                            Some(h) => h.intersection(&self.held).cloned().collect(),
                        });
                    }
                }
                let mut held: Set = held0.intersection(after).cloned().collect();
                held.extend(ends.unwrap_or_default().into_iter().filter(|x| after.contains(x)));
                self.held = held;
                self.ranges = range_ends.unwrap_or(ranges0);
                self.b.switch_to_block(mb);
                self.b.seal_block(mb);
                if done {
                    self.b.ins().trap(TrapCode::unwrap_user(1));
                }
                Ok(done)
            }
            StmtKind::ForRange { var, start, end, body } => {
                let head = loop_head(&[var.as_str()], Some(end), body, after, &j);
                self.set_ctx(&[start], &head);
                let (sv, _) = self.expr(start)?;
                let iv = self.b.declare_var(I64);
                self.b.def_var(iv, sv);
                self.vars.insert(var.clone(), (iv, NTy::Int));
                self.drop_dead(&head);
                let lb = live_block(body, &head, &super::super::live::loop_jumps(after, &head, &j));
                let end_after: Set = lb.union(after).cloned().collect();
                // inside the body: start <= var < end
                let start_r = self.range_of(start);
                self.loop_entry(body);
                let entry = self.ranges.clone();
                let end_hi = self.range_of(end).1;
                let var_r = (start_r.0, end_hi.saturating_sub(1));
                let plan = self.plan_range(var, start, end, body);
                let mut go = |f: &mut Self| {
                    f.run_loop(
                        body,
                        after,
                        &head,
                        &lb,
                        None,
                        &mut |f: &mut Self| {
                            f.set_ctx(&[end], &end_after);
                            let (ev, _) = f.expr(end)?;
                            let i = f.b.use_var(iv);
                            Ok(f.b.ins().icmp(IntCC::SignedLessThan, i, ev))
                        },
                        &mut |f: &mut Self| {
                            let i = f.b.use_var(iv);
                            let next = f.b.ins().iadd_imm_s(i, 1);
                            // past 2^53 TS's `i++` stays put (the loop never ends): stop instead;
                            // no check when `i < end <= 2^53` (`ranges.rs`)
                            if end_hi > super::ranges::MAX {
                                f.exact(next);
                            }
                            f.b.def_var(iv, next);
                            Ok(())
                        },
                        &mut |f: &mut Self| {
                            if var_r.0 <= var_r.1 {
                                f.ranges.insert(var.clone(), var_r);
                            }
                            Ok(())
                        },
                    )
                };
                match plan {
                    Some(p) => self.versioned(p, sv, &mut go)?,
                    None => go(self)?,
                }
                self.ranges = entry;
                Ok(false)
            }
            StmtKind::ForOf { pat, iter, body } => {
                let names = pat_names(pat);
                let head = loop_head(&names, None, body, after, &j);
                self.set_ctx(&[iter], &head);
                let (it, t) = self.expr(iter)?;
                self.drop_dead(&head);
                let t = self.res(&t);
                let (n, map) = match &t {
                    NTy::Arr(_) | NTy::Typed(_) => (self.arr_len(it), false),
                    NTy::Map(..) => (self.rt("marmot_map_len", &[it]), true),
                    _ => return Err(self.err(iter.span, "this for...of")),
                };
                self.pinned.push(it);
                let iv = self.b.declare_var(I64);
                let zero = self.b.ins().iconst(I64, 0);
                self.b.def_var(iv, zero);
                let lb = live_block(body, &head, &super::super::live::loop_jumps(after, &head, &j));
                let pat = pat.clone();
                // an element that is only read field by field (`p.x`) of an array of records of
                // numbers is not made a record: `p` stands for where its fields lie (`arrays.rs`)
                let fused = match (&pat, &t) {
                    (ForPat::One(x), NTy::Arr(e)) if !map => {
                        self.inline_layout(e).filter(|_| super::super::borrow::only_field_reads(body, x))
                    }
                    _ => None,
                };
                self.run_loop(
                    body,
                    after,
                    &head,
                    &lb,
                    Some(it),
                    &mut |f: &mut Self| {
                        let i = f.b.use_var(iv);
                        Ok(f.b.ins().icmp(IntCC::SignedLessThan, i, n))
                    },
                    &mut |f: &mut Self| {
                        let i = f.b.use_var(iv);
                        let next = f.b.ins().iadd_imm_s(i, 1);
                        f.b.def_var(iv, next);
                        Ok(())
                    },
                    &mut |f: &mut Self| {
                        let i = f.b.use_var(iv);
                        match (&pat, &t) {
                            (ForPat::One(x), NTy::Arr(e)) if !map => {
                                let v = match &fused {
                                    Some(layout) => f.arr_fieldbase(it, i, layout.len()),
                                    None => f.arr_load(it, i, e),
                                };
                                f.bind(x, v, (**e).clone(), false);
                            }
                            (ForPat::One(x), NTy::Typed(k)) => {
                                let v = f.ta_load(it, i, *k);
                                let et = if k.is_float() { NTy::Float } else { NTy::Int };
                                f.bind(x, v, et, false);
                            }
                            (ForPat::Pair(k, v), NTy::Map(kt, vt)) => {
                                let kv = f.rt("marmot_map_key", &[it, i]);
                                let vv = f.rt("marmot_map_val", &[it, i]);
                                f.bind(k, kv, (**kt).clone(), false);
                                f.bind(v, vv, (**vt).clone(), false);
                            }
                            _ => return Err(f.err(s.span, "this for...of shape")),
                        }
                        Ok(())
                    },
                )?;
                self.pinned.pop();
                Ok(false)
            }
            StmtKind::While { cond, body, do_while } => {
                // `head`: live at the test; `lb`: live where the body starts
                let head = loop_head(&[], Some(cond), body, after, &j);
                let lb = live_block(body, &head, &super::super::live::loop_jumps(after, &head, &j));
                let cond_after: Set = lb.union(after).cloned().collect();
                let mut test = |f: &mut Self| -> R<Value> {
                    f.set_ctx(&[cond], &cond_after);
                    Ok(f.expr(cond)?.0)
                };
                self.loop_entry(body);
                let entry = self.ranges.clone();
                if *do_while {
                    self.drop_dead(&lb);
                    self.run_do(body, after, &head, &lb, &mut test)?;
                } else {
                    self.drop_dead(&head);
                    let mut guard = |f: &mut Self| {
                        f.guard(cond);
                        Ok(())
                    };
                    let plan = self.plan_while(cond, body);
                    let mut go = |f: &mut Self| {
                        f.run_loop(body, after, &head, &lb, None, &mut test, &mut |_| Ok(()), &mut guard)
                    };
                    match plan {
                        Some(p) => {
                            let (c, _) = self.vars.get(p.counter()).cloned().ok_or("loop counter (compiler bug)")?;
                            let start = self.b.use_var(c);
                            self.versioned(p, start, &mut go)?;
                        }
                        None => go(self)?,
                    }
                }
                self.ranges = entry;
                Ok(false)
            }
            StmtKind::Switch { on, cases, default } => self.switch(s, on, cases, default.as_ref(), after),
            StmtKind::Return(e) => {
                self.set_ctx(&[e], &Set::new());
                let (v, _) = self.expr(e)?;
                if self.exit_fn {
                    self.drop_dead_at_exit();
                } else {
                    self.drop_dead(&Set::new());
                }
                self.drop_pinned_from(0);
                match self.ret_target {
                    Some(t) => {
                        self.b.ins().jump(t, &[v.into()]);
                    }
                    None => {
                        self.b.ins().return_(&[v]);
                    }
                }
                Ok(true)
            }
            StmtKind::Break | StmtKind::Continue => {
                let brk = matches!(s.kind, StmtKind::Break);
                let target = self.jumps.iter().rev().find_map(|x| match x {
                    Jump::Loop { latch, exit, head, after, pinned } => {
                        Some(if brk { (*exit, after.clone(), Some(*pinned)) } else { (*latch, head.clone(), None) })
                    }
                    Jump::Switch { end, after } if brk => Some((*end, after.clone(), None)),
                    Jump::Switch { .. } | Jump::Try { .. } => None,
                });
                let Some((blk, live, pinned)) = target else {
                    return Err(self.err(s.span, "break or continue outside a loop"));
                };
                self.drop_dead(&live);
                if let Some(p) = pinned {
                    self.drop_pinned_from(p);
                }
                self.b.ins().jump(blk, &[]);
                Ok(true)
            }
            StmtKind::Throw(e) => {
                self.set_ctx(&[e], &Set::new());
                let (v, t) = self.expr(e)?;
                let name = self.read_field(v, &t, "name", e.span)?;
                let message = self.read_field(v, &t, "message", e.span)?;
                self.rt("marmot_throw", &[v, name, message]);
                self.unwind();
                Ok(true)
            }
            StmtKind::Try { body, catch: Some(c), finally: None } => self.try_stmt(body, c, after),
            StmtKind::Try { .. } => Err(self.err(s.span, "a try statement with finally (compiler bug)")),
            StmtKind::Expr(e) => {
                self.set_ctx(&[e], after);
                let (v, t) = self.expr(e)?;
                if t.heap() {
                    self.drop_val(v);
                }
                Ok(false)
            }
        }
    }

    /// A loop: `test` at the head, `elem` at the start of each iteration, `step` at the latch.
    /// `pinned` is the collection a `for...of` owns, dropped when the loop ends.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn run_loop(
        &mut self,
        body: &[Stmt],
        after: &Set,
        head: &Set,
        lb: &Set,
        pinned: Option<Value>,
        test: &mut dyn FnMut(&mut Self) -> R<Value>,
        step: &mut dyn FnMut(&mut Self) -> R<()>,
        elem: &mut dyn FnMut(&mut Self) -> R<()>,
    ) -> R<()> {
        // the facts of a versioned copy hold where the body starts, after the test (`versions.rs`)
        let facts = std::mem::take(&mut self.next_known);
        let (header, body_b, latch, exit_hdr, exit) = (
            self.b.create_block(),
            self.b.create_block(),
            self.b.create_block(),
            self.b.create_block(),
            self.b.create_block(),
        );
        self.b.ins().jump(header, &[]);
        self.b.switch_to_block(header);
        let c = test(self)?;
        self.b.ins().brif(c, body_b, &[], exit_hdr, &[]);
        let held_hdr = self.held.clone();

        self.b.switch_to_block(body_b);
        self.b.seal_block(body_b);
        elem(self)?;
        let known_outer = self.known.clone();
        self.known.extend(facts);
        self.drop_dead(lb);
        let pinned_base = self.pinned.len() - usize::from(pinned.is_some());
        self.jumps.push(Jump::Loop { latch, exit, head: head.clone(), after: after.clone(), pinned: pinned_base });
        let done = self.block(body, head)?;
        self.jumps.pop();
        self.known = known_outer;
        if !done {
            self.b.ins().jump(latch, &[]);
        }
        self.b.switch_to_block(latch);
        self.b.seal_block(latch);
        step(self)?;
        self.b.ins().jump(header, &[]);
        self.b.seal_block(header);

        self.held = held_hdr.clone();
        self.b.switch_to_block(exit_hdr);
        self.b.seal_block(exit_hdr);
        self.drop_dead(after);
        if let Some(p) = pinned {
            self.drop_val(p);
        }
        self.b.ins().jump(exit, &[]);
        self.b.switch_to_block(exit);
        self.b.seal_block(exit);
        self.held = held_hdr.intersection(after).cloned().collect();
        Ok(())
    }

    /// `do body while (test)`: the body first, the test at the latch (where `continue` goes).
    /// The body is entered from before the loop and from a passed test, both owning exactly
    /// what is live in `lb`.
    pub(crate) fn run_do(
        &mut self,
        body: &[Stmt],
        after: &Set,
        head: &Set,
        lb: &Set,
        test: &mut dyn FnMut(&mut Self) -> R<Value>,
    ) -> R<()> {
        let (body_b, latch, again, exit_hdr, exit) = (
            self.b.create_block(),
            self.b.create_block(),
            self.b.create_block(),
            self.b.create_block(),
            self.b.create_block(),
        );
        self.b.ins().jump(body_b, &[]);
        let held_body = self.held.clone();
        self.b.switch_to_block(body_b);
        self.jumps.push(Jump::Loop {
            latch,
            exit,
            head: head.clone(),
            after: after.clone(),
            pinned: self.pinned.len(),
        });
        let done = self.block(body, head)?;
        self.jumps.pop();
        if !done {
            self.b.ins().jump(latch, &[]);
        }
        self.b.switch_to_block(latch);
        self.b.seal_block(latch);
        let c = test(self)?;
        self.b.ins().brif(c, again, &[], exit_hdr, &[]);
        let held_hdr = self.held.clone();

        self.b.switch_to_block(again);
        self.b.seal_block(again);
        self.drop_dead(lb);
        if self.held != held_body {
            return Err("do…while: owned values differ on the way back (compiler bug)".into());
        }
        self.b.ins().jump(body_b, &[]);
        self.b.seal_block(body_b);

        self.held = held_hdr;
        self.b.switch_to_block(exit_hdr);
        self.b.seal_block(exit_hdr);
        self.drop_dead(after);
        self.b.ins().jump(exit, &[]);
        self.b.switch_to_block(exit);
        self.b.seal_block(exit);
        self.held = self.held.intersection(after).cloned().collect();
        Ok(())
    }

    pub(crate) fn switch(
        &mut self,
        s: &Stmt,
        on: &Expr,
        cases: &[crate::ir::Case],
        default: Option<&Block>,
        after: &Set,
    ) -> R<bool> {
        let j = self.jumps();
        let inner = Jumps { brk: Some(after.clone()), cont: j.cont.clone(), exc: j.exc.clone() };
        let lives: Vec<Set> = cases.iter().map(|c| live_block(&c.body, after, &inner)).collect();
        let ldef = default.map(|d| live_block(d, after, &inner));
        let mut all: Set = lives.iter().flatten().cloned().collect();
        if let Some(l) = &ldef {
            all.extend(l.iter().cloned());
        }
        self.set_ctx(&[on], &all);
        let (v, _, owned) = self.borrow(on)?;
        // Pick the case index, then release the tested value.
        let chosen = self.b.create_block();
        self.b.append_block_param(chosen, I64);
        for (k, c) in cases.iter().enumerate() {
            for (label, _) in &c.labels {
                let l = self.str_lit(label);
                let hit = self.rt("marmot_str_eq", &[v, l]);
                let next = self.b.create_block();
                let kv = self.b.ins().iconst(I64, k as i64);
                self.b.ins().brif(hit, chosen, &[kv.into()], next, &[]);
                self.b.switch_to_block(next);
                self.b.seal_block(next);
            }
        }
        let none = self.b.ins().iconst(I64, -1);
        self.b.ins().jump(chosen, &[none.into()]);
        self.b.switch_to_block(chosen);
        self.b.seal_block(chosen);
        let idx = self.b.block_params(chosen)[0];
        self.release(v, owned);

        let end = self.b.create_block();
        let held0 = self.held.clone();
        let mut done = true;
        let mut bodies: Vec<(Option<i64>, &Block, &Set)> =
            cases.iter().enumerate().map(|(k, c)| (Some(k as i64), &c.body, &lives[k])).collect();
        let empty = Set::new();
        if let Some(d) = default {
            bodies.push((None, d, ldef.as_ref().unwrap_or(&empty)));
        }
        let has_default = default.is_some();
        for (k, body, live) in bodies {
            let blk = self.b.create_block();
            match k {
                Some(k) => {
                    let next = self.b.create_block();
                    let hit = self.b.ins().icmp_imm_s(IntCC::Equal, idx, k);
                    self.b.ins().brif(hit, blk, &[], next, &[]);
                    self.b.switch_to_block(blk);
                    self.b.seal_block(blk);
                    self.case_body(body, live, after, end, &held0, &mut done)?;
                    self.b.switch_to_block(next);
                    self.b.seal_block(next);
                }
                None => {
                    self.b.ins().jump(blk, &[]);
                    self.b.switch_to_block(blk);
                    self.b.seal_block(blk);
                    self.case_body(body, live, after, end, &held0, &mut done)?;
                }
            }
        }
        if !has_default {
            self.panic_now(P_SWITCH);
        }
        let _ = s;
        self.held = held0.intersection(after).cloned().collect();
        self.b.switch_to_block(end);
        self.b.seal_block(end);
        if done {
            self.b.ins().trap(TrapCode::unwrap_user(1));
        }
        Ok(done)
    }

    pub(crate) fn case_body(
        &mut self,
        body: &Block,
        live: &Set,
        after: &Set,
        end: CBlock,
        held0: &Set,
        done: &mut bool,
    ) -> R<()> {
        self.held = held0.clone();
        self.drop_dead(live);
        self.jumps.push(Jump::Switch { end, after: after.clone() });
        let d = self.block(body, after)?;
        self.jumps.pop();
        if !d {
            self.b.ins().jump(end, &[]);
            *done = false;
        }
        Ok(())
    }
}
