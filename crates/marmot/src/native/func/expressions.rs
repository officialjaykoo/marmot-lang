use super::*;

impl FnGen<'_, '_, '_> {
    // ---------- expressions ----------

    /// Compiles `e`; the instructions it makes (calls the stack trace names) carry its position.
    pub(crate) fn expr(&mut self, e: &Expr) -> R<(Value, NTy)> {
        let outer = self.loc;
        self.set_loc(e.span);
        let r = self.expr_inner(e);
        self.set_loc(Span::new(outer, outer));
        r
    }

    fn expr_inner(&mut self, e: &Expr) -> R<(Value, NTy)> {
        match &e.kind {
            ExprKind::Int(n) => {
                if self.ty_of(e)? == NTy::Float {
                    return Ok((self.b.ins().iconst(I64, (*n as f64).to_bits() as i64), NTy::Float));
                }
                Ok((self.b.ins().iconst(I64, *n), NTy::Int))
            }
            ExprKind::Float(x) => Ok((self.b.ins().iconst(I64, x.to_bits() as i64), NTy::Float)),
            ExprKind::Bool(x) => Ok((self.b.ins().iconst(I64, i64::from(*x)), NTy::Bool)),
            ExprKind::Str(s) => Ok((self.str_lit(s), NTy::Str)),
            ExprKind::Template { quasis, exprs } => self.template(quasis, exprs),
            ExprKind::Var(x) => {
                if let Some((var, t)) = self.vars.get(x).cloned() {
                    let take = self.visit(x);
                    let v = self.b.use_var(var);
                    if t.heap() {
                        if take {
                            self.held.remove(x);
                        } else {
                            self.dup(v);
                        }
                    }
                    return Ok((v, t));
                }
                let q = self.const_name(x).ok_or_else(|| self.err(e.span, &format!("the name `{x}`")))?;
                let t = self.ty_of(e)?;
                let id = self.g.instance(&q, &[], self.m, e.span)?;
                let r = self.fref(id);
                let call = self.b.ins().call(r, &[]);
                Ok((self.b.inst_results(call)[0], t))
            }
            ExprKind::Field(base, f) => {
                if self.g.nullable && (f == "kind" || f == "value") && self.g.ty_option_view(&base.ty) {
                    self.g.fallback.set(true);
                }
                let t = self.ty_of(e)?;
                // `xs[i].f` of an array of records of numbers: read where it lies
                if let ExprKind::Call { name, args, .. } | ExprKind::StdCall { name, args, .. } = &base.kind {
                    if matches!(name.as_str(), "#arr.get" | "#arr.row") && args.len() == 2 {
                        if let Some(v) = self.elem_field(&args[0], &args[1], name == "#arr.row", f, e.span)? {
                            return Ok((v, t));
                        }
                    }
                    // `xs[i].f` where the checker made `xs[i]` a value (`#nil.value`): a read stopping outside
                    if name == "#nil.value" && args.len() == 1 {
                        if let Some((xs, i)) = self.index_parts(&args[0]) {
                            if let Some(v) = self.elem_field(xs, i, true, f, e.span)? {
                                return Ok((v, t));
                            }
                        }
                    }
                }
                // the length of an array a versioned loop loaded before it (`versions.rs`)
                if let ExprKind::Var(a) = &base.kind {
                    if let Some(h) = self.hoists.get(a).copied().filter(|_| f == "length") {
                        self.visit(a);
                        return Ok((h.len, t));
                    }
                }
                let (p, bt, owned) = self.borrow(base)?;
                let v = match self.res(&bt) {
                    NTy::Arr(_) | NTy::Typed(_) | NTy::BitSet if f == "length" => self.arr_len(p),
                    NTy::Str if f == "length" => self.str_length(p),
                    NTy::Map(..) if f == "size" => self.rt("marmot_map_len", &[p]),
                    NTy::Coll(..) if f == "length" => self.rt("marmot_coll_len", &[p]),
                    _ => self.read_field(p, &bt, f, e.span)?,
                };
                if t.heap() {
                    self.dup(v);
                }
                self.release(p, owned);
                Ok((v, t))
            }
            ExprKind::Index(a, i) => {
                let t = self.ty_of(e)?;
                let at =
                    if matches!(self.res(&self.ty_of(a)?), NTy::Typed(_)) { "marmot_ta_at" } else { "marmot_arr_at" };
                Ok((self.rt_borrowed(at, &[a, i])?, t))
            }
            ExprKind::Call { name, args, targs } => self.call(e, name, args, targs),
            ExprKind::Method { recv, name, args, .. } => self.method(e, recv, name, args),
            ExprKind::StdCall { name, args, .. } => self.std_call(e, name, args),
            ExprKind::Record(fields) => self.record(e, fields),
            ExprKind::Array(items) => self.array(e, items),
            ExprKind::Binary(op, l, r) => self.binary(e, *op, l, r),
            ExprKind::Unary(op, x) => {
                let (v, t) = self.expr(x)?;
                Ok(match (op, &t) {
                    (UnOp::Neg, NTy::Float) => {
                        let f = self.as_float(v);
                        let n = self.b.ins().fneg(f);
                        (self.float_bits(n), NTy::Float)
                    }
                    (UnOp::Neg, _) => {
                        let min = self.b.ins().icmp_imm_s(IntCC::Equal, v, i64::MIN);
                        self.panic_if2(min, P_NEG, v, v);
                        (self.b.ins().ineg(v), NTy::Int)
                    }
                    (UnOp::Not, _) => (self.b.ins().bxor_imm_s(v, 1), NTy::Bool),
                })
            }
            ExprKind::Cond(c, a, b) => {
                let t = self.ty_of(e)?;
                let (cv, _) = self.expr(c)?;
                let (ab, bb, mb) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
                self.b.append_block_param(mb, I64);
                self.b.ins().brif(cv, ab, &[], bb, &[]);
                self.cond_depth += 1;
                for (blk, arm) in [(ab, a), (bb, b)] {
                    self.b.switch_to_block(blk);
                    self.b.seal_block(blk);
                    let (v, _) = self.expr(arm)?;
                    self.b.ins().jump(mb, &[v.into()]);
                }
                self.cond_depth -= 1;
                self.b.switch_to_block(mb);
                self.b.seal_block(mb);
                Ok((self.b.block_params(mb)[0], t))
            }
            ExprKind::Regex { .. } => Err(self.err(e.span, "a regular expression")),
            ExprKind::Lambda { .. } | ExprKind::FnValue { .. } => {
                Err(self.err(e.span, "an arrow function used as a value"))
            }
            ExprKind::Closure { func, captures, targs } => self.closure(e, func, captures, targs),
            ExprKind::Apply { callee, args } => self.apply(e, callee, args),
        }
    }

    /// A closure: a block `[#code, captured…]` whose code is the trampoline of `func` (its first
    /// parameters are the captured values).
    pub(crate) fn closure(&mut self, e: &Expr, func: &str, captures: &[Expr], targs: &[Ty]) -> R<(Value, NTy)> {
        let t = self.ty_of(e)?;
        let targs: Vec<Ty> = targs.iter().map(|x| subst_ty(x, &self.subst)).collect();
        let id = self.g.instance(func, &targs, self.m, e.span)?;
        let nparams = self.g.fns.get(func).map(|(_, f)| f.params.len()).unwrap_or(0) - captures.len();
        let mut layout = vec![("#code".to_string(), NTy::Int)];
        for (i, c) in captures.iter().enumerate() {
            layout.push((format!("#c{i:04}"), self.ty_of(c)?));
        }
        let heap: Vec<bool> = layout[1..].iter().map(|(_, t)| t.heap()).collect();
        let tramp = self.g.trampoline(id, &heap, nparams)?;
        let refs: Vec<&Expr> = captures.iter().collect();
        let mut vals = self.owned_args(&refs)?;
        let fr = self.fref(tramp);
        let code = self.b.ins().func_addr(I64, fr);
        vals.insert(0, code);
        Ok((self.alloc_rec(&layout, &vals), t))
    }

    /// `f(args)` on a function value: its code with the closure and the arguments.
    pub(crate) fn apply(&mut self, e: &Expr, callee: &Expr, args: &[Expr]) -> R<(Value, NTy)> {
        let t = self.ty_of(e)?;
        let (f, _, owned) = self.borrow(callee)?;
        let refs: Vec<&Expr> = args.iter().collect();
        let mut vals = self.owned_args(&refs)?;
        let code = self.load(f, HEADER);
        vals.insert(0, f);
        let sig = self.g.signature(vals.len());
        let sigref = self.b.import_signature(sig);
        let call = self.b.ins().call_indirect(sigref, code, &vals);
        let r = self.b.inst_results(call)[0];
        self.release(f, owned);
        if self.g.throws.closures {
            self.check_exc();
        }
        Ok((r, t))
    }

    pub(crate) fn const_name(&self, x: &str) -> Option<String> {
        let own = self.g.prog.qualify(self.m, x);
        if self.g.consts.contains_key(&own) {
            return Some(own);
        }
        match self.g.prog.imports[self.m].get(x) {
            Some((m, NameKind::Const)) => Some(self.g.prog.qualify(*m, x)),
            _ => None,
        }
    }

    pub(crate) fn template(&mut self, quasis: &[String], exprs: &[Expr]) -> R<(Value, NTy)> {
        let sb = self.rt("marmot_sb_new", &[]);
        for (i, q) in quasis.iter().enumerate() {
            if !q.is_empty() {
                let (addr, len) = self.blob(q);
                self.rt("marmot_sb_lit", &[sb, addr, len]);
            }
            if let Some(x) = exprs.get(i) {
                let (v, t, owned) = self.borrow(x)?;
                let f = match self.res(&t) {
                    NTy::Int => "marmot_sb_int",
                    NTy::Float => "marmot_sb_float",
                    NTy::Bool => "marmot_sb_bool",
                    NTy::Str => "marmot_sb_str",
                    NTy::Dec => "marmot_sb_dec",
                    _ => return Err(self.err(x.span, "this template value")),
                };
                self.rt(f, &[sb, v]);
                self.release(v, owned);
            }
        }
        Ok((sb, NTy::Str))
    }

    pub(crate) fn record(&mut self, e: &Expr, fields: &[RecField]) -> R<(Value, NTy)> {
        let t = self.res(&self.ty_of(e)?);
        let mut names: BTreeSet<String> = BTreeSet::new();
        for f in fields {
            match f {
                RecField::Field(n, _) => {
                    names.insert(n.clone());
                }
                RecField::Spread(x) => {
                    if let NTy::Rec(fs) = self.res(&self.ty_of(x)?) {
                        names.extend(fs.iter().map(|(n, _)| n.clone()));
                    }
                }
            }
        }
        let layout: Rc<Vec<(String, NTy)>> = match &t {
            NTy::Rec(fs) => fs.clone(),
            NTy::Union(vs) => vs
                .iter()
                .find_map(|v| match self.res(v) {
                    NTy::Rec(fs) if fs.iter().map(|(n, _)| n).eq(names.iter()) => Some(fs),
                    _ => None,
                })
                .ok_or_else(|| self.err(e.span, "this record"))?,
            _ => return Err(self.err(e.span, "this record")),
        };
        let pos = |n: &str| layout.iter().position(|(f, _)| f == n);
        // (value, source position) per field; a later source position wins.
        let mut slots: Vec<Option<(Value, usize)>> = vec![None; layout.len()];
        let mut deferred: Option<(usize, &Expr)> = None;
        for (k, f) in fields.iter().enumerate() {
            match f {
                RecField::Field(n, x) => {
                    let (v, _) = self.expr(x)?;
                    let i = pos(n).ok_or_else(|| self.err(x.span, "this field"))?;
                    if let Some((old, _)) = slots[i].replace((v, k)) {
                        if layout[i].1.heap() {
                            self.drop_val(old);
                        }
                    }
                }
                RecField::Spread(x) if self.is_local(x) && deferred.is_none() => deferred = Some((k, x)),
                RecField::Spread(x) => {
                    let (p, st, owned) = self.borrow(x)?;
                    let st = self.narrowed(x, st)?;
                    self.spread_into(p, &st, k, &layout, &mut slots, x.span)?;
                    self.release(p, owned);
                }
            }
        }
        let Some((k, x)) = deferred else {
            let vals = self.filled(&slots, e.span)?;
            return Ok((self.alloc_or_reuse(&layout, &vals), t));
        };
        // `{ ...local, f: x }`: when this is the local's last use and no one else holds the
        // record, update it in place.
        let ExprKind::Var(name) = &x.kind else { unreachable!() };
        let (var, st) = self.vars[name].clone();
        let st = self.narrowed(x, st)?;
        let take = self.visit(name);
        let p = self.b.use_var(var);
        let same = matches!(self.res(&st), NTy::Rec(fs) if *fs == *layout);
        if !(take && same) {
            self.spread_into(p, &st, k, &layout, &mut slots, x.span)?;
            if take {
                self.held.remove(name);
                self.drop_val(p);
            }
            let vals = self.filled(&slots, e.span)?;
            return Ok((self.alloc_rec(&layout, &vals), t));
        }
        self.held.remove(name);
        let unique = self.unique_inline(p);
        let (reuse, copy, done) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
        self.b.append_block_param(done, I64);
        self.b.ins().brif(unique, reuse, &[], copy, &[]);
        self.b.switch_to_block(reuse);
        self.b.seal_block(reuse);
        self.rt("marmot_note_reuse", &[]);
        for (i, slot) in slots.iter().enumerate() {
            if let Some((v, pos)) = slot {
                if *pos > k {
                    if layout[i].1.heap() {
                        let old = self.load(p, HEADER + i as i32);
                        self.drop_val(old);
                    }
                    self.b.ins().store(MemFlagsData::trusted(), *v, p, (HEADER + i as i32) * 8);
                }
            }
        }
        self.b.ins().jump(done, &[p.into()]);
        self.b.switch_to_block(copy);
        self.b.seal_block(copy);
        let mut copy_slots = slots.clone();
        self.spread_into(p, &st, k, &layout, &mut copy_slots, x.span)?;
        self.drop_val(p);
        let vals = self.filled(&copy_slots, e.span)?;
        let fresh = self.alloc_rec(&layout, &vals);
        self.b.ins().jump(done, &[fresh.into()]);
        self.b.switch_to_block(done);
        self.b.seal_block(done);
        Ok((self.b.block_params(done)[0], t))
    }

    /// The record type of spread source `x`: a union variable narrowed (`if (s.kind === …)`,
    /// `switch`) is the variant the checker narrowed it to, laid out as that record.
    pub(crate) fn narrowed(&self, x: &Expr, declared: NTy) -> R<NTy> {
        if matches!(self.res(&declared), NTy::Rec(_)) {
            return Ok(declared);
        }
        let t = self.ty_of(x)?;
        Ok(if matches!(self.res(&t), NTy::Rec(_)) { t } else { declared })
    }

    /// Copies (dup) the fields of record `p` into slots not set by a later source position.
    pub(crate) fn spread_into(
        &mut self,
        p: Value,
        st: &NTy,
        k: usize,
        layout: &[(String, NTy)],
        slots: &mut [Option<(Value, usize)>],
        span: Span,
    ) -> R<()> {
        let NTy::Rec(sf) = self.res(st) else {
            return Err(self.err(span, "this spread"));
        };
        for (j, (n, ft)) in sf.iter().enumerate() {
            let Some(i) = layout.iter().position(|(f, _)| f == n) else { continue };
            if matches!(slots[i], Some((_, pos)) if pos > k) {
                continue;
            }
            let v = self.load(p, HEADER + j as i32);
            if ft.heap() {
                self.dup(v);
            }
            if let Some((old, _)) = slots[i].replace((v, k)) {
                if layout[i].1.heap() {
                    self.drop_val(old);
                }
            }
        }
        Ok(())
    }

    /// The values of a record literal that names every field of `layout` once and has no spread,
    /// in layout order (the fields are evaluated in source order); `None` for any other literal.
    pub(crate) fn literal_fields(&mut self, fs: &[RecField], layout: &[(String, NTy)]) -> R<Option<Vec<Value>>> {
        let mut at: Vec<Option<&Expr>> = vec![None; layout.len()];
        for f in fs {
            let RecField::Field(n, x) = f else { return Ok(None) };
            match layout.iter().position(|(l, _)| l == n) {
                Some(i) if at[i].is_none() => at[i] = Some(x),
                _ => return Ok(None),
            }
        }
        if at.iter().any(Option::is_none) {
            return Ok(None);
        }
        let mut vals: Vec<Option<Value>> = vec![None; layout.len()];
        for f in fs {
            let RecField::Field(n, x) = f else { unreachable!() };
            let i = layout.iter().position(|(l, _)| l == n).expect("field");
            vals[i] = Some(self.expr(x)?.0);
        }
        Ok(Some(vals.into_iter().flatten().collect()))
    }

    pub(crate) fn filled(&self, slots: &[Option<(Value, usize)>], span: Span) -> R<Vec<Value>> {
        slots.iter().map(|s| s.map(|x| x.0).ok_or_else(|| self.err(span, "a missing field"))).collect()
    }

    pub(crate) fn array(&mut self, e: &Expr, items: &[ArrElem]) -> R<(Value, NTy)> {
        let t = self.res(&self.ty_of(e)?);
        let NTy::Arr(et) = &t else {
            return Err(self.err(e.span, "this array"));
        };
        // booleans are stored one byte each (the runtime's `PACKED` form), the rest as words
        let form = if self.res(et) == NTy::Bool { 2 } else { i64::from(et.heap()) };
        let heap = self.b.ins().iconst(I64, form);
        let new_array = |f: &mut Self| match f.inline_layout(et) {
            // records of numbers are stored inline (`INLINE`)
            Some(layout) => f.new_inline_array(&layout),
            None => f.rt("marmot_arr_new", &[heap]),
        };
        let (mut base, rest) = match items.first() {
            Some(ArrElem::Spread(x)) => (self.expr(x)?.0, &items[1..]),
            _ => (new_array(self), items),
        };
        for it in rest {
            match it {
                ArrElem::Item(x) => {
                    // `xs.push({ a: 1, b: 2 })` on an array of records of numbers: the fields are
                    // written into the array, no record is made (when the array is stored inline)
                    if let (ExprKind::Record(fs), Some(layout)) = (&x.kind, self.inline_layout(et)) {
                        if let Some(vals) = self.literal_fields(fs, &layout)? {
                            base = self.arr_push_fields(base, &layout, &vals);
                            continue;
                        }
                    }
                    let (v, _) = self.expr(x)?;
                    base = self.arr_push(base, v, et);
                }
                ArrElem::Spread(x) => {
                    let (p, _, owned) = self.borrow(x)?;
                    base = self.rt("marmot_arr_extend", &[base, p]);
                    self.release(p, owned);
                }
            }
        }
        Ok((base, t))
    }

    pub(crate) fn binary(&mut self, e: &Expr, op: BinOp, l: &Expr, r: &Expr) -> R<(Value, NTy)> {
        if matches!(op, BinOp::And | BinOp::Or) {
            let (a, _) = self.expr(l)?;
            let (rb, mb) = (self.b.create_block(), self.b.create_block());
            self.b.append_block_param(mb, I64);
            if op == BinOp::And {
                self.b.ins().brif(a, rb, &[], mb, &[a.into()]);
            } else {
                self.b.ins().brif(a, mb, &[a.into()], rb, &[]);
            }
            self.b.switch_to_block(rb);
            self.b.seal_block(rb);
            self.cond_depth += 1;
            let (b, _) = self.expr(r)?;
            self.cond_depth -= 1;
            self.b.ins().jump(mb, &[b.into()]);
            self.b.switch_to_block(mb);
            self.b.seal_block(mb);
            return Ok((self.b.block_params(mb)[0], NTy::Bool));
        }
        let lt = self.res(&self.ty_of(l)?);
        if lt == NTy::Str {
            let v = match op {
                BinOp::Eq | BinOp::Ne => {
                    let eq = self.rt_borrowed("marmot_str_eq", &[l, r])?;
                    if op == BinOp::Ne {
                        self.b.ins().bxor_imm_s(eq, 1)
                    } else {
                        eq
                    }
                }
                BinOp::Add => return Ok((self.rt_borrowed("marmot_str_concat", &[l, r])?, NTy::Str)),
                _ => return Err(self.err(e.span, "this string operation")),
            };
            return Ok((v, NTy::Bool));
        }
        let (a, _) = self.expr(l)?;
        let (b, _) = self.expr(r)?;
        if lt == NTy::Float {
            let (x, y) = (self.as_float(a), self.as_float(b));
            let cc = match op {
                BinOp::Lt => Some(FloatCC::LessThan),
                BinOp::Le => Some(FloatCC::LessThanOrEqual),
                BinOp::Gt => Some(FloatCC::GreaterThan),
                BinOp::Ge => Some(FloatCC::GreaterThanOrEqual),
                BinOp::Eq => Some(FloatCC::Equal),
                BinOp::Ne => Some(FloatCC::NotEqual),
                _ => None,
            };
            if let Some(cc) = cc {
                let c = self.b.ins().fcmp(cc, x, y);
                return Ok((self.bool_of(c), NTy::Bool));
            }
            let v = match op {
                BinOp::Add => self.b.ins().fadd(x, y),
                BinOp::Sub => self.b.ins().fsub(x, y),
                BinOp::Mul => self.b.ins().fmul(x, y),
                BinOp::Div => self.b.ins().fdiv(x, y),
                BinOp::Rem => return Ok((self.rt("marmot_fmod", &[a, b]), NTy::Float)),
                _ => return Err(self.err(e.span, "this float operation")),
            };
            return Ok((self.float_bits(v), NTy::Float));
        }
        if !matches!(lt, NTy::Int | NTy::Bool) {
            return Err(self.err(e.span, "this operation"));
        }
        let cc = match op {
            BinOp::Lt => Some(IntCC::SignedLessThan),
            BinOp::Le => Some(IntCC::SignedLessThanOrEqual),
            BinOp::Gt => Some(IntCC::SignedGreaterThan),
            BinOp::Ge => Some(IntCC::SignedGreaterThanOrEqual),
            BinOp::Eq => Some(IntCC::Equal),
            BinOp::Ne => Some(IntCC::NotEqual),
            _ => None,
        };
        if let Some(cc) = cc {
            let c = self.b.ins().icmp(cc, a, b);
            return Ok((self.bool_of(c), NTy::Bool));
        }
        // proven to stay within ±2^53 (`ranges.rs`): no overflow or exactness check
        if matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul) && lt == NTy::Int && self.arith_safe(op, l, r) {
            let v = match op {
                BinOp::Add => self.b.ins().iadd(a, b),
                BinOp::Sub => self.b.ins().isub(a, b),
                _ => self.b.ins().imul(a, b),
            };
            return Ok((v, NTy::Int));
        }
        let v = match op {
            BinOp::Add => {
                let (v, of) = self.b.ins().sadd_overflow(a, b);
                self.panic_if2(of, P_OVERFLOW, a, b);
                self.exact(v);
                v
            }
            BinOp::Sub => {
                let (v, of) = self.b.ins().ssub_overflow(a, b);
                self.panic_if2(of, P_SUB, a, b);
                self.exact(v);
                v
            }
            BinOp::Mul => {
                let (v, of) = self.b.ins().smul_overflow(a, b);
                self.panic_if2(of, P_MUL, a, b);
                self.exact(v);
                v
            }
            BinOp::Rem => {
                let zero = self.b.ins().icmp_imm_s(IntCC::Equal, b, 0);
                self.panic_if2(zero, P_REM0, a, b);
                // `x % -1` is 0 (the machine instruction faults on i64::MIN % -1)
                let minus1 = self.b.ins().icmp_imm_s(IntCC::Equal, b, -1);
                let one = self.b.ins().iconst(I64, 1);
                let d = self.b.ins().select(minus1, one, b);
                let r = self.b.ins().srem(a, d);
                let zero = self.b.ins().iconst(I64, 0);
                self.b.ins().select(minus1, zero, r)
            }
            _ => return Err(self.err(e.span, "this operation")),
        };
        Ok((v, NTy::Int))
    }
}
