use super::*;

impl FnGen<'_, '_, '_> {
    // ---------- runtime calls ----------

    pub(crate) fn fref(&mut self, id: FuncId) -> FuncRef {
        if let Some(r) = self.frefs.get(&id) {
            return *r;
        }
        let r = self.g.module.declare_func_in_func(id, self.b.func);
        self.frefs.insert(id, r);
        r
    }

    pub(crate) fn rt(&mut self, name: &'static str, args: &[Value]) -> Value {
        let ret = !VOID.contains(&name);
        let id = self.g.rt_fn(name, args.len(), ret);
        let r = self.fref(id);
        let call = self.b.ins().call(r, args);
        match self.b.inst_results(call).first() {
            Some(v) => *v,
            None => self.b.ins().iconst(I64, 0),
        }
    }

    /// One more reference to heap value `v`, inline: the `Rc` strong count (two words before the
    /// value) goes up by one. Immortal values (literals) are left alone; a value freed in check
    /// mode (tag `POISON`) goes to the runtime, which reports it.
    pub(crate) fn dup(&mut self, v: Value) {
        let tag = self.load(v, 0);
        let imm = self.b.ins().band_imm_s(tag, IMMORTAL);
        let (mortal, check, inc, done) =
            (self.b.create_block(), self.b.create_block(), self.b.create_block(), self.b.create_block());
        self.b.ins().brif(imm, done, &[], mortal, &[]);
        self.b.switch_to_block(mortal);
        self.b.seal_block(mortal);
        let low = self.b.ins().band_imm_s(tag, 0xff);
        let poisoned = self.b.ins().icmp_imm_s(IntCC::Equal, low, POISON);
        self.b.ins().brif(poisoned, check, &[], inc, &[]);
        self.b.set_cold_block(check);
        self.b.switch_to_block(check);
        self.b.seal_block(check);
        self.rt("marmot_dup", &[v]);
        self.b.ins().jump(done, &[]);
        self.b.switch_to_block(inc);
        self.b.seal_block(inc);
        let n = self.load(v, RC_STRONG);
        let n = self.b.ins().iadd_imm_s(n, 1);
        self.b.ins().store(MemFlagsData::trusted(), n, v, RC_STRONG * 8);
        self.b.ins().jump(done, &[]);
        self.b.switch_to_block(done);
        self.b.seal_block(done);
    }

    /// One reference to heap value `v` less, inline while others remain; the last one (which
    /// frees it, or poisons it in check mode) goes to the runtime.
    pub(crate) fn drop_val(&mut self, v: Value) {
        let tag = self.load(v, 0);
        let imm = self.b.ins().band_imm_s(tag, IMMORTAL);
        let (mortal, dec, last, done) =
            (self.b.create_block(), self.b.create_block(), self.b.create_block(), self.b.create_block());
        self.b.ins().brif(imm, done, &[], mortal, &[]);
        self.b.switch_to_block(mortal);
        self.b.seal_block(mortal);
        let n = self.load(v, RC_STRONG);
        let shared = self.b.ins().icmp_imm_s(IntCC::SignedGreaterThan, n, 1);
        self.b.ins().brif(shared, dec, &[], last, &[]);
        self.b.switch_to_block(dec);
        self.b.seal_block(dec);
        let n = self.b.ins().iadd_imm_s(n, -1);
        self.b.ins().store(MemFlagsData::trusted(), n, v, RC_STRONG * 8);
        self.b.ins().jump(done, &[]);
        self.b.switch_to_block(last);
        self.b.seal_block(last);
        self.rt("marmot_drop", &[v]);
        self.b.ins().jump(done, &[]);
        self.b.switch_to_block(done);
        self.b.seal_block(done);
    }

    pub(crate) fn data_addr(&mut self, id: DataId) -> Value {
        let gv = self.g.module.declare_data_in_func(id, self.b.func);
        self.b.ins().symbol_value(I64, gv)
    }

    /// An immortal string for a literal, made on first use.
    pub(crate) fn str_lit(&mut self, s: &str) -> Value {
        let (bytes, slot) = self.g.lit(s);
        let slot_addr = self.data_addr(slot);
        let cur = self.b.ins().load(I64, MemFlagsData::trusted(), slot_addr, 0);
        let (make, done) = (self.b.create_block(), self.b.create_block());
        self.b.append_block_param(done, I64);
        let empty = self.b.ins().icmp_imm_s(IntCC::Equal, cur, 0);
        self.b.ins().brif(empty, make, &[], done, &[cur.into()]);
        self.b.switch_to_block(make);
        self.b.seal_block(make);
        let addr = self.data_addr(bytes);
        let len = self.b.ins().iconst(I64, s.len() as i64);
        let v = self.rt("marmot_str_static", &[addr, len]);
        self.b.ins().store(MemFlagsData::trusted(), v, slot_addr, 0);
        self.b.ins().jump(done, &[v.into()]);
        self.b.switch_to_block(done);
        self.b.seal_block(done);
        self.b.block_params(done)[0]
    }

    /// `module:line:col` of a source position, as an immortal string.
    pub(crate) fn at(&mut self, span: Span) -> Value {
        let f = &self.g.prog.files[self.m];
        let (line, col) = crate::diag::LineIndex::new(&f.src).pos(span.start);
        let text = format!("{}:{line}:{col}", f.id);
        self.str_lit(&text)
    }

    /// (address, length) of read-only bytes.
    pub(crate) fn blob(&mut self, s: &str) -> (Value, Value) {
        let id = self.g.blob(s);
        let addr = self.data_addr(id);
        (addr, self.b.ins().iconst(I64, s.len() as i64))
    }

    // ---------- ownership ----------

    /// Drops every owned local not in `live`.
    pub(crate) fn drop_dead(&mut self, live: &Set) {
        let dead: Vec<String> = self.held.iter().filter(|x| !live.contains(*x)).cloned().collect();
        // in `main`, outside every loop and arrow function, a drop runs at most once and the
        // program ends soon: the runtime may leave the value to the operating system
        let once = self.exit_fn && self.lambda_depth == 0 && !self.jumps.iter().any(|j| matches!(j, Jump::Loop { .. }));
        for x in dead {
            let var = self.vars[&x].0;
            let v = self.b.use_var(var);
            if once {
                self.rt("marmot_drop_exit", &[v]);
            } else {
                self.drop_val(v);
            }
            self.held.remove(&x);
        }
    }

    /// `drop_dead` for the locals `main` still holds as it returns: the program ends next, so
    /// the runtime frees them only in check mode (`MARMOT_LEAK_CHECK`, `MARMOT_RC_CHECK`).
    pub(crate) fn drop_dead_at_exit(&mut self) {
        let dead: Vec<String> = self.held.iter().cloned().collect();
        for x in dead {
            let var = self.vars[&x].0;
            let v = self.b.use_var(var);
            self.rt("marmot_drop_exit", &[v]);
            self.held.remove(&x);
        }
    }

    pub(crate) fn drop_pinned_from(&mut self, from: usize) {
        for i in from..self.pinned.len() {
            let v = self.pinned[i];
            self.drop_val(v);
        }
    }

    /// A mention of local `x` is evaluated: `true` when it may take the variable's reference.
    pub(crate) fn visit(&mut self, x: &str) -> bool {
        let n = self.occ.get(x).copied().unwrap_or(0);
        let take = self.cond_depth == 0 && n == 1 && !self.after.contains(x) && self.held.contains(x);
        if n > 0 {
            self.occ.insert(x.to_string(), n - 1);
        }
        take
    }

    pub(crate) fn set_ctx(&mut self, exprs: &[&Expr], after: &Set) {
        self.occ.clear();
        for e in exprs {
            count_vars(e, &mut self.occ);
        }
        self.after = after.clone();
    }

    /// A value to read: a local is borrowed, anything else is an owned temporary (`true`).
    pub(crate) fn borrow(&mut self, e: &Expr) -> R<(Value, NTy, bool)> {
        if let ExprKind::Var(x) = &e.kind {
            if let Some((var, t)) = self.vars.get(x).cloned() {
                self.visit(x);
                let v = self.b.use_var(var);
                return Ok((v, t, false));
            }
        }
        let (v, t) = self.expr(e)?;
        let owned = t.heap();
        Ok((v, t, owned))
    }

    pub(crate) fn release(&mut self, v: Value, owned: bool) {
        if owned {
            self.drop_val(v);
        }
    }

    pub(crate) fn is_local(&self, e: &Expr) -> bool {
        matches!(&e.kind, ExprKind::Var(x) if self.vars.contains_key(x))
    }

    /// Owned values of `args`, locals evaluated last (they cannot fail, and a local's last use
    /// can then take its reference after the other arguments have read from it).
    pub(crate) fn owned_args(&mut self, args: &[&Expr]) -> R<Vec<Value>> {
        let mut out: Vec<Option<Value>> = vec![None; args.len()];
        for pass in [false, true] {
            for (i, a) in args.iter().enumerate() {
                if self.is_local(a) == pass {
                    out[i] = Some(self.expr(a)?.0);
                }
            }
        }
        Ok(out.into_iter().flatten().collect())
    }

    /// Calls a runtime function that borrows every argument.
    pub(crate) fn rt_borrowed(&mut self, name: &'static str, args: &[&Expr]) -> R<Value> {
        self.rt_borrowed_with(name, args, &[])
    }

    /// `rt_borrowed` with `extra` values after the arguments.
    pub(crate) fn rt_borrowed_with(&mut self, name: &'static str, args: &[&Expr], extra: &[Value]) -> R<Value> {
        let mut vals = Vec::new();
        let mut temps = Vec::new();
        for a in args {
            let (v, _, owned) = self.borrow(a)?;
            vals.push(v);
            if owned {
                temps.push(v);
            }
        }
        vals.extend_from_slice(extra);
        let r = self.rt(name, &vals);
        for t in temps {
            self.drop_val(t);
        }
        Ok(r)
    }

    // ---------- panics and numbers ----------

    /// Like `panic_if`; `a` and `b` (the operands) go into the message.
    pub(crate) fn panic_if2(&mut self, cond: Value, code: i64, a: Value, b: Value) {
        let pb = self.b.create_block();
        self.panics.push(Panic { block: pb, code, a, b, loc: self.loc });
        let cont = self.b.create_block();
        self.b.ins().brif(cond, pb, &[], cont, &[]);
        self.b.switch_to_block(cont);
        self.b.seal_block(cont);
    }

    /// An `int` result TS would round (beyond ±2^53 and not a double) stops the program: the
    /// fast check is one add and compare, the runtime decides only beyond 2^53.
    pub(crate) fn exact(&mut self, v: Value) {
        let shifted = self.b.ins().iadd_imm_s(v, 1 << 53);
        let far = self.b.ins().icmp_imm_u(IntCC::UnsignedGreaterThan, shifted, 1 << 54);
        let slow = self.b.create_block();
        let cont = self.b.create_block();
        self.b.ins().brif(far, slow, &[], cont, &[]);
        self.b.switch_to_block(slow);
        self.b.seal_block(slow);
        self.rt("marmot_int_exact", &[v]);
        self.b.ins().jump(cont, &[]);
        self.b.switch_to_block(cont);
        self.b.seal_block(cont);
    }

    pub(crate) fn panic_now(&mut self, code: i64) {
        let zero = self.b.ins().iconst(I64, 0);
        self.panic_now2(code, zero, zero);
    }

    pub(crate) fn panic_now2(&mut self, code: i64, a: Value, b: Value) {
        let c = self.b.ins().iconst(I64, code);
        self.rt("marmot_panic", &[c, a, b]);
        self.b.ins().trap(TrapCode::unwrap_user(1));
    }

    pub(crate) fn panic_blocks(&mut self) {
        for p in std::mem::take(&mut self.panics) {
            self.b.switch_to_block(p.block);
            self.b.seal_block(p.block);
            // the call site the run-time stack trace names is the operation that failed
            self.b.set_srcloc(SourceLoc::new(p.loc));
            self.panic_now2(p.code, p.a, p.b);
        }
    }

    /// Source position (byte offset in this function's file) of the instructions that follow:
    /// the run-time stack trace maps a return address back to it (`frames.rs`).
    pub(crate) fn set_loc(&mut self, span: Span) {
        self.loc = span.start;
        self.b.set_srcloc(SourceLoc::new(span.start));
    }

    /// The `f64` of a `number`'s bits. Bits just made from an `f64` give that `f64` back (no move
    /// from a float register to an integer register and back).
    pub(crate) fn as_float(&mut self, v: Value) -> Value {
        self.unbitcast(v, F64).unwrap_or_else(|| self.b.ins().bitcast(F64, MemFlagsData::new(), v))
    }

    pub(crate) fn float_bits(&mut self, v: Value) -> Value {
        self.unbitcast(v, I64).unwrap_or_else(|| self.b.ins().bitcast(I64, MemFlagsData::new(), v))
    }

    /// `x` when `v` is `bitcast(x)` and `x` has type `want`.
    pub(crate) fn unbitcast(&self, v: Value, want: cranelift_codegen::ir::Type) -> Option<Value> {
        let dfg = &self.b.func.dfg;
        let cranelift_codegen::ir::ValueDef::Result(inst, 0) = dfg.value_def(v) else { return None };
        if dfg.insts[inst].opcode() != cranelift_codegen::ir::Opcode::Bitcast {
            return None;
        }
        let x = dfg.inst_args(inst)[0];
        (dfg.value_type(x) == want).then_some(x)
    }

    pub(crate) fn bool_of(&mut self, c: Value) -> Value {
        self.b.ins().uextend(I64, c)
    }

    // ---------- records ----------

    pub(crate) fn load(&mut self, p: Value, word: i32) -> Value {
        self.b.ins().load(I64, MemFlagsData::trusted(), p, word * 8)
    }

    pub(crate) fn alloc_rec(&mut self, layout: &[(String, NTy)], vals: &[Value]) -> Value {
        let (mask, wide) = rec_masks(layout);
        let names: Vec<&str> = layout.iter().map(|(n, _)| n.as_str()).collect();
        let n = self.b.ins().iconst(I64, layout.len() as i64);
        let mk = self.b.ins().iconst(I64, mask);
        let sh = self.b.ins().iconst(I64, shape(&names));
        let p = self.rt("marmot_alloc", &[n, mk, sh]);
        self.store_wide_mask(p, layout.len(), &wide);
        for (i, v) in vals.iter().enumerate() {
            self.b.ins().store(MemFlagsData::trusted(), *v, p, (HEADER + i as i32) * 8);
        }
        p
    }

    /// The mask words after the fields of a record wider than 64 fields (`rec_masks`).
    pub(crate) fn store_wide_mask(&mut self, p: Value, n: usize, wide: &[i64]) {
        for (k, w) in wide.iter().enumerate() {
            let v = self.b.ins().iconst(I64, *w);
            self.b.ins().store(MemFlagsData::trusted(), v, p, (HEADER + (n + k) as i32) * 8);
        }
    }

    /// A new record whose fields are already evaluated. When an owned local record of the same
    /// size dies here (no mention left in this statement, dead after it) and no one else holds
    /// it, its memory is reused: old heap fields are dropped and the header is rewritten.
    pub(crate) fn alloc_or_reuse(&mut self, layout: &[(String, NTy)], vals: &[Value]) -> Value {
        if self.cond_depth > 0 {
            return self.alloc_rec(layout, vals);
        }
        let dying = |g: &Self, x: &String| {
            g.occ.get(x).copied().unwrap_or(0) == 0
                && !g.after.contains(x)
                && matches!(g.res(&g.vars[x].1), NTy::Rec(fs) if fs.len() == layout.len())
        };
        let same = |g: &Self, x: &String| matches!(g.res(&g.vars[x].1), NTy::Rec(fs) if *fs == layout);
        let cands: Vec<String> = self.held.iter().filter(|x| dying(self, x)).cloned().collect();
        let Some(name) = cands.iter().find(|x| same(self, x)).or(cands.first()).cloned() else {
            return self.alloc_rec(layout, vals);
        };
        let NTy::Rec(old_layout) = self.res(&self.vars[&name].1) else { unreachable!() };
        self.held.remove(&name);
        let p = self.b.use_var(self.vars[&name].0);
        let unique = self.unique_inline(p);
        let (reuse, fresh, done) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
        self.b.append_block_param(done, I64);
        self.b.ins().brif(unique, reuse, &[], fresh, &[]);
        self.b.switch_to_block(reuse);
        self.b.seal_block(reuse);
        self.rt("marmot_note_reuse", &[]);
        for (i, (_, ft)) in old_layout.iter().enumerate() {
            if ft.heap() {
                let old = self.load(p, HEADER + i as i32);
                self.drop_val(old);
            }
        }
        if *old_layout != layout {
            // same field count, so the same words: rewrite mask and shape
            let (mask, wide) = rec_masks(layout);
            let names: Vec<&str> = layout.iter().map(|(n, _)| n.as_str()).collect();
            let mk = self.b.ins().iconst(I64, mask);
            let sh = self.b.ins().iconst(I64, shape(&names));
            self.b.ins().store(MemFlagsData::trusted(), mk, p, 8);
            self.b.ins().store(MemFlagsData::trusted(), sh, p, 2 * 8);
            self.store_wide_mask(p, layout.len(), &wide);
        }
        for (i, v) in vals.iter().enumerate() {
            self.b.ins().store(MemFlagsData::trusted(), *v, p, (HEADER + i as i32) * 8);
        }
        self.b.ins().jump(done, &[p.into()]);
        self.b.switch_to_block(fresh);
        self.b.seal_block(fresh);
        self.drop_val(p);
        let q = self.alloc_rec(layout, vals);
        self.b.ins().jump(done, &[q.into()]);
        self.b.switch_to_block(done);
        self.b.seal_block(done);
        self.b.block_params(done)[0]
    }

    /// The address of the runtime's one missing value of the nullable `Option` layout (the
    /// value of its `marmot_none_rec` symbol is 16 bytes in: after the `Rc` counts).
    pub(crate) fn none_addr(&mut self) -> Value {
        let id = self.g.none_data();
        let gv = self.g.module.declare_data_in_func(id, self.b.func);
        let base = self.b.ins().symbol_value(I64, gv);
        self.b.ins().iadd_imm_s(base, 16)
    }

    /// `undefined` / `null` / `none()` of optional type `t`.
    pub(crate) fn none_val(&mut self, t: &NTy) -> Value {
        if matches!(self.res(t), NTy::Opt(_)) {
            self.none_addr()
        } else {
            self.variant("none", None)
        }
    }

    /// `1` when optional value `p` of type `t` holds a value.
    pub(crate) fn is_some_of(&mut self, p: Value, t: &NTy) -> Value {
        if matches!(self.res(t), NTy::Opt(_)) {
            let none = self.none_addr();
            let c = self.b.ins().icmp(IntCC::NotEqual, p, none);
            self.bool_of(c)
        } else {
            self.is_value_variant(p)
        }
    }

    /// `{ kind: tag, value: v }` / `{ kind: tag }` / `{ error: v, kind: "err" }`.
    pub(crate) fn variant(&mut self, tag: &str, v: Option<(Value, NTy)>) -> Value {
        if v.is_none() && tag == "none" {
            // one shared record per thread (see the runtime's `none`)
            return self.rt("marmot_none", &[]);
        }
        let k = self.str_lit(tag);
        match v {
            None => self.alloc_rec(&[("kind".into(), NTy::Str)], &[k]),
            Some((v, t)) if tag == "err" => self.alloc_rec(&[("error".into(), t), ("kind".into(), NTy::Str)], &[v, k]),
            Some((v, t)) => self.alloc_rec(&[("kind".into(), NTy::Str), ("value".into(), t)], &[k, v]),
        }
    }

    /// Reads field `f` of a record or union value (borrowed result).
    pub(crate) fn read_field(&mut self, p: Value, t: &NTy, f: &str, span: Span) -> R<Value> {
        match self.res(t) {
            NTy::Rec(fs) => {
                let i =
                    fs.iter().position(|(n, _)| n == f).ok_or_else(|| self.err(span, &format!("the field `{f}`")))?;
                Ok(self.load(p, HEADER + i as i32))
            }
            NTy::Union(vs) => {
                let mut cands: Vec<(i64, usize)> = Vec::new();
                for v in vs.iter() {
                    if let NTy::Rec(fs) = self.res(v) {
                        if let Some(i) = fs.iter().position(|(n, _)| n == f) {
                            let names: Vec<&str> = fs.iter().map(|(n, _)| n.as_str()).collect();
                            cands.push((shape(&names), i));
                        }
                    }
                }
                let Some(&(_, first)) = cands.first() else {
                    return Err(self.err(span, &format!("the field `{f}`")));
                };
                if cands.iter().all(|c| c.1 == first) {
                    return Ok(self.load(p, HEADER + first as i32));
                }
                let sh = self.load(p, 2);
                let mut idx = self.b.ins().iconst(I64, first as i64);
                for (s, i) in cands.iter().skip(1) {
                    let hit = self.b.ins().icmp_imm_s(IntCC::Equal, sh, *s);
                    let iv = self.b.ins().iconst(I64, *i as i64);
                    idx = self.b.ins().select(hit, iv, idx);
                }
                let off = self.b.ins().ishl_imm_s(idx, 3);
                let addr = self.b.ins().iadd(p, off);
                Ok(self.b.ins().load(I64, MemFlagsData::trusted(), addr, HEADER * 8))
            }
            _ => Err(self.err(span, &format!("reading `.{f}`"))),
        }
    }

    /// `true` when a value is the `Option` variant `some` / `Result` variant `ok`.
    pub(crate) fn is_value_variant(&mut self, p: Value) -> Value {
        let sh = self.load(p, 2);
        let c = self.b.ins().icmp_imm_s(IntCC::Equal, sh, shape(&["kind", "value"]));
        self.bool_of(c)
    }
}
