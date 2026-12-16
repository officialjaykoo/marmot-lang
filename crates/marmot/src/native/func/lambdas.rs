use super::*;

impl FnGen<'_, '_, '_> {
    // ---------- arrow functions, inlined at their only call site ----------

    /// Evaluates arrow function `lam` with borrowed arguments; the result is owned.
    pub(crate) fn lambda(&mut self, lam: &Expr, args: &[(Value, NTy)]) -> R<Value> {
        let ExprKind::Lambda { params, body, .. } = &lam.kind else {
            return Err(self.err(lam.span, "a function value"));
        };
        let saved_held = std::mem::take(&mut self.held);
        let saved_occ = std::mem::take(&mut self.occ);
        let saved_after = std::mem::take(&mut self.after);
        let saved_jumps = std::mem::take(&mut self.jumps);
        let saved_pinned = std::mem::take(&mut self.pinned);
        let saved_ret = self.ret_target.take();
        let saved_depth = std::mem::replace(&mut self.cond_depth, 0);
        self.lambda_depth += 1;
        for (p, (v, t)) in params.iter().zip(args.iter()) {
            self.bind(&p.name, *v, t.clone(), false);
        }
        let r = match body {
            LambdaBody::Expr(x) => {
                self.set_ctx(&[x], &Set::new());
                self.expr(x).map(|(v, _)| v)
            }
            LambdaBody::Block(b) => {
                let target = self.b.create_block();
                self.b.append_block_param(target, I64);
                self.ret_target = Some(target);
                let r = self.block(b, &Set::new());
                match r {
                    Ok(done) => {
                        if !done {
                            self.b.ins().trap(TrapCode::unwrap_user(1));
                        }
                        self.b.switch_to_block(target);
                        self.b.seal_block(target);
                        Ok(self.b.block_params(target)[0])
                    }
                    Err(e) => Err(e),
                }
            }
        };
        self.held = saved_held;
        self.occ = saved_occ;
        self.after = saved_after;
        self.jumps = saved_jumps;
        self.pinned = saved_pinned;
        self.ret_target = saved_ret;
        self.cond_depth = saved_depth;
        self.lambda_depth -= 1;
        r
    }

    /// `for (i = 0; i < n; i++) body(i)` in generated code; `body` returns `true` to stop early.
    pub(crate) fn counted(&mut self, n: Value, body: &mut dyn FnMut(&mut Self, Value) -> R<Option<Value>>) -> R<()> {
        let iv = self.b.declare_var(I64);
        let zero = self.b.ins().iconst(I64, 0);
        self.b.def_var(iv, zero);
        let (header, bb, exit) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
        self.b.ins().jump(header, &[]);
        self.b.switch_to_block(header);
        let i = self.b.use_var(iv);
        let c = self.b.ins().icmp(IntCC::SignedLessThan, i, n);
        self.b.ins().brif(c, bb, &[], exit, &[]);
        self.b.switch_to_block(bb);
        self.b.seal_block(bb);
        let i = self.b.use_var(iv);
        let stop = body(self, i)?;
        let next = self.b.ins().iadd_imm_s(i, 1);
        self.b.def_var(iv, next);
        match stop {
            Some(s) => {
                self.b.ins().brif(s, exit, &[], header, &[]);
            }
            None => {
                self.b.ins().jump(header, &[]);
            }
        }
        self.b.seal_block(header);
        self.b.switch_to_block(exit);
        self.b.seal_block(exit);
        Ok(())
    }

    /// `xs.map/filter((x, i) => ...)`, `list.map/filter(xs, (x) => ...)`.
    pub(crate) fn list_map(
        &mut self,
        e: &Expr,
        is_map: bool,
        xs: &Expr,
        et: &NTy,
        lam: &Expr,
        index: bool,
    ) -> R<(Value, NTy)> {
        let t = self.ty_of(e)?;
        let NTy::Arr(out_t) = self.res(&t) else {
            return Err(self.err(e.span, "this result"));
        };
        let (a, _, owned) = self.borrow(xs)?;
        let n = self.arr_len(a);
        let heap = self.b.ins().iconst(I64, i64::from(out_t.heap()));
        let out = self.b.declare_var(I64);
        // a filter whose test only reads fields of an element of records of numbers keeps the
        // elements it passes as they lie (an inline array in, an inline array out)
        let inline_filter = if is_map || !super::super::borrow::lambda_param_only_field_reads(lam, 0) {
            None
        } else {
            self.inline_layout(et)
        };
        let empty = match &inline_filter {
            Some(layout) => self.new_inline_array(layout),
            None => self.rt("marmot_arr_new", &[heap]),
        };
        self.b.def_var(out, empty);
        let et = et.clone();
        self.counted(n, &mut |f: &mut Self, i| {
            let x =
                if is_map || inline_filter.is_some() { f.elem_for(lam, 0, a, i, &et) } else { f.arr_load(a, i, &et) };
            let mut args = vec![(x, et.clone())];
            if index {
                args.push((i, NTy::Int));
            }
            let v = f.lambda(lam, &args)?;
            if is_map {
                let o = f.b.use_var(out);
                let o = f.arr_push(o, v, &out_t);
                f.b.def_var(out, o);
            } else {
                let (keep, skip, next) = (f.b.create_block(), f.b.create_block(), f.b.create_block());
                f.b.ins().brif(v, keep, &[], skip, &[]);
                f.b.switch_to_block(keep);
                f.b.seal_block(keep);
                if let Some(layout) = &inline_filter {
                    // `x` points at the fields (of a record, or of an inline element): copy them
                    let at = f.b.ins().iadd_imm_s(x, i64::from(HEADER) * 8);
                    let o = f.b.use_var(out);
                    let o = f.rt("marmot_arr_push_fields", &[o, at]);
                    f.b.def_var(out, o);
                    let _ = layout;
                } else {
                    if et.heap() {
                        f.dup(x);
                    }
                    let o = f.b.use_var(out);
                    let o = f.arr_push(o, x, &et);
                    f.b.def_var(out, o);
                }
                f.b.ins().jump(next, &[]);
                f.b.switch_to_block(skip);
                f.b.seal_block(skip);
                f.b.ins().jump(next, &[]);
                f.b.switch_to_block(next);
                f.b.seal_block(next);
            }
            Ok(None)
        })?;
        self.release(a, owned);
        Ok((self.b.use_var(out), t))
    }

    /// `list.sortByKey(xs, (x) => key)`: the keys are computed once, then a stable native sort.
    pub(crate) fn list_sort_by_key(&mut self, xs: &Expr, lam: &Expr, t: NTy) -> R<(Value, NTy)> {
        let NTy::Arr(et) = self.res(&self.ty_of(xs)?) else {
            return Err(self.err(xs.span, "this list"));
        };
        let ExprKind::Lambda { ret: Some(r), .. } = &lam.kind else {
            return Err(self.err(lam.span, "this key function"));
        };
        let key_t = self.ty(r).ok_or_else(|| self.err(lam.span, "this key type"))?;
        let kind = match self.res(&key_t) {
            NTy::Int => 0,
            NTy::Float => 1,
            NTy::Str => 2,
            _ => return Err(self.err(lam.span, "this sort key")),
        };
        let (a, _, owned) = self.borrow(xs)?;
        let n = self.arr_len(a);
        let heap = self.b.ins().iconst(I64, i64::from(key_t.heap()));
        let keys = self.b.declare_var(I64);
        let empty = self.rt("marmot_arr_new", &[heap]);
        self.b.def_var(keys, empty);
        let et = (*et).clone();
        self.counted(n, &mut |f: &mut Self, i| {
            let x = f.elem_for(lam, 0, a, i, &et);
            let k = f.lambda(lam, &[(x, et.clone())])?;
            let o = f.b.use_var(keys);
            let o = f.arr_push(o, k, &key_t);
            f.b.def_var(keys, o);
            Ok(None)
        })?;
        let ks = self.b.use_var(keys);
        let kv = self.b.ins().iconst(I64, kind);
        let out = self.rt("marmot_arr_sort_by_key", &[a, ks, kv]);
        self.drop_val(ks);
        self.release(a, owned);
        Ok((out, t))
    }

    pub(crate) fn some_every(&mut self, xs: &Expr, et: &NTy, lam: &Expr, some: bool) -> R<(Value, NTy)> {
        let (a, _, owned) = self.borrow(xs)?;
        let n = self.arr_len(a);
        let res = self.b.declare_var(I64);
        let init = self.b.ins().iconst(I64, i64::from(!some));
        self.b.def_var(res, init);
        let et = et.clone();
        self.counted(n, &mut |f: &mut Self, i| {
            let x = f.elem_for(lam, 0, a, i, &et);
            let v = f.lambda(lam, &[(x, et.clone()), (i, NTy::Int)])?;
            // some: stop at the first true; every: stop at the first false.
            let stop = if some { v } else { f.b.ins().bxor_imm_s(v, 1) };
            let found = f.b.ins().iconst(I64, i64::from(some));
            let cur = f.b.use_var(res);
            let r = f.b.ins().select(stop, found, cur);
            f.b.def_var(res, r);
            Ok(Some(stop))
        })?;
        self.release(a, owned);
        Ok((self.b.use_var(res), NTy::Bool))
    }

    /// `Math.*` and `Number.*` functions (ECMAScript meaning; see `docs/builtins.md`).
    pub(crate) fn math(&mut self, e: &Expr, f: &str, args: &[Expr], t: NTy) -> R<(Value, NTy)> {
        let mut vals = Vec::new();
        for a in args {
            vals.push(self.expr(a)?.0);
        }
        let int = matches!(self.res(&t), NTy::Int);
        let op = |code: i64, f: &mut Self| f.b.ins().iconst(I64, code);
        let r = match (f, vals.as_slice()) {
            ("abs", [x]) if int => self.rt("marmot_int_abs", &[*x]),
            ("sign", [x]) if int => self.rt("marmot_int_sign", &[*x]),
            ("min" | "max", [first, more @ ..]) if int => {
                let mut acc = *first;
                for x in more {
                    acc = if f == "min" { self.b.ins().smin(acc, *x) } else { self.b.ins().smax(acc, *x) };
                }
                acc
            }
            ("min" | "max", [first, more @ ..]) => {
                let code = if f == "min" { op(F2_MIN, self) } else { op(F2_MAX, self) };
                let mut acc = *first;
                for x in more {
                    acc = self.rt("marmot_math2", &[code, acc, *x]);
                }
                acc
            }
            ("abs", [x]) => {
                let c = op(F1_ABS, self);
                self.rt("marmot_math1", &[c, *x])
            }
            ("sign", [x]) => {
                let c = op(F1_SIGN, self);
                self.rt("marmot_math1", &[c, *x])
            }
            ("pow" | "atan2", [x, y]) => {
                let c = op(if f == "pow" { F2_POW } else { F2_ATAN2 }, self);
                self.rt("marmot_math2", &[c, *x, *y])
            }
            ("hypot", xs) => {
                let h = self.b.ins().iconst(I64, 0);
                let mut arr = self.rt("marmot_arr_new", &[h]);
                for x in xs {
                    arr = self.arr_push(arr, *x, &NTy::Float);
                }
                let r = self.rt("marmot_math_hypot", &[arr]);
                self.drop_val(arr);
                r
            }
            ("isInteger" | "isSafeInteger" | "isFinite" | "isNaN", [x]) => {
                let code =
                    ["isInteger", "isSafeInteger", "isFinite", "isNaN"].iter().position(|n| *n == f).unwrap_or(0);
                let c = op(code as i64, self);
                self.rt("marmot_num_is", &[c, *x])
            }
            (_, [x]) if stdlib::MATH_F1.contains(&f) => {
                let code = stdlib::MATH_F1.iter().position(|n| *n == f).unwrap_or(0);
                let c = op(code as i64, self);
                self.rt("marmot_math1", &[c, *x])
            }
            _ => return Err(self.err(e.span, &format!("the standard function `{f}`"))),
        };
        Ok((r, t))
    }

    /// `find`·`findLast` (`Option<T>`) and `findIndex`·`findLastIndex` (-1 when none).
    pub(crate) fn find(&mut self, e: &Expr, name: &str, xs: &Expr, et: &NTy, lam: &Expr) -> R<(Value, NTy)> {
        let t = self.ty_of(e)?;
        let last = name.starts_with("findLast");
        let (a, _, owned) = self.borrow(xs)?;
        let n = self.arr_len(a);
        let res = self.b.declare_var(I64);
        let none = self.b.ins().iconst(I64, -1);
        self.b.def_var(res, none);
        let et = et.clone();
        self.counted(n, &mut |f: &mut Self, i| {
            let j = if last {
                let k = f.b.ins().isub(n, i);
                f.b.ins().iadd_imm_s(k, -1)
            } else {
                i
            };
            let x = f.elem_for(lam, 0, a, j, &et);
            let v = f.lambda(lam, &[(x, et.clone()), (j, NTy::Int)])?;
            let cur = f.b.use_var(res);
            let r = f.b.ins().select(v, j, cur);
            f.b.def_var(res, r);
            Ok(Some(v))
        })?;
        let idx = self.b.use_var(res);
        let out = if name.ends_with("Index") { idx } else { self.rt("marmot_arr_at", &[a, idx]) };
        self.release(a, owned);
        Ok((out, t))
    }

    /// `reduce((acc, x, i) => …, init)` and `reduceRight` (from the end).
    pub(crate) fn reduce(
        &mut self,
        e: &Expr,
        right: bool,
        xs: &Expr,
        et: &NTy,
        lam: &Expr,
        init: &Expr,
    ) -> R<(Value, NTy)> {
        let t = self.ty_of(e)?;
        let (a, _, owned) = self.borrow(xs)?;
        let (iv, _) = self.expr(init)?;
        let acc = self.b.declare_var(I64);
        self.b.def_var(acc, iv);
        let n = self.arr_len(a);
        let (tt, et) = (t.clone(), et.clone());
        self.counted(n, &mut |f: &mut Self, i| {
            let j = if right {
                let k = f.b.ins().isub(n, i);
                f.b.ins().iadd_imm_s(k, -1)
            } else {
                i
            };
            let x = f.elem_for(lam, 1, a, j, &et);
            let cur = f.b.use_var(acc);
            let v = f.lambda(lam, &[(cur, tt.clone()), (x, et.clone()), (j, NTy::Int)])?;
            if tt.heap() {
                f.drop_val(cur);
            }
            f.b.def_var(acc, v);
            Ok(None)
        })?;
        self.release(a, owned);
        Ok((self.b.use_var(acc), t))
    }

    /// `flatMap((x, i) => U[])`.
    pub(crate) fn flat_map(&mut self, e: &Expr, xs: &Expr, et: &NTy, lam: &Expr) -> R<(Value, NTy)> {
        let t = self.ty_of(e)?;
        let NTy::Arr(ut) = self.res(&t) else {
            return Err(self.err(e.span, "this flatMap"));
        };
        let (a, _, owned) = self.borrow(xs)?;
        let h = self.b.ins().iconst(I64, i64::from(ut.heap()));
        let first = self.rt("marmot_arr_new", &[h]);
        let acc = self.b.declare_var(I64);
        self.b.def_var(acc, first);
        let n = self.arr_len(a);
        let et = et.clone();
        self.counted(n, &mut |f: &mut Self, i| {
            let x = f.elem_for(lam, 0, a, i, &et);
            let v = f.lambda(lam, &[(x, et.clone()), (i, NTy::Int)])?;
            let cur = f.b.use_var(acc);
            let next = f.rt("marmot_arr_extend", &[cur, v]);
            f.drop_val(v);
            f.b.def_var(acc, next);
            Ok(None)
        })?;
        self.release(a, owned);
        Ok((self.b.use_var(acc), t))
    }

    pub(crate) fn list_fold(&mut self, e: &Expr, xs: &Expr, init: &Expr, lam: &Expr) -> R<(Value, NTy)> {
        let t = self.ty_of(e)?;
        let NTy::Arr(et) = self.res(&self.ty_of(xs)?) else {
            return Err(self.err(e.span, "list.fold"));
        };
        let (a, _, owned) = self.borrow(xs)?;
        let (iv, _) = self.expr(init)?;
        let acc = self.b.declare_var(I64);
        self.b.def_var(acc, iv);
        let n = self.arr_len(a);
        let tt = t.clone();
        self.counted(n, &mut |f: &mut Self, i| {
            let x = f.elem_for(lam, 1, a, i, &et);
            let cur = f.b.use_var(acc);
            let v = f.lambda(lam, &[(cur, tt.clone()), (x, (*et).clone())])?;
            if tt.heap() {
                f.drop_val(cur);
            }
            f.b.def_var(acc, v);
            Ok(None)
        })?;
        self.release(a, owned);
        Ok((self.b.use_var(acc), t))
    }

    pub(crate) fn map_hof(&mut self, e: &Expr, name: &str, args: &[Expr]) -> R<(Value, NTy)> {
        let t = self.ty_of(e)?;
        let Some(m) = args.first() else {
            return Err(self.err(e.span, name));
        };
        let NTy::Map(kt, vt) = self.res(&self.ty_of(m)?) else {
            return Err(self.err(e.span, name));
        };
        let (mp, _, owned) = self.borrow(m)?;
        let n = self.rt("marmot_map_len", &[mp]);
        let acc = self.b.declare_var(I64);
        let lam = match (name, args) {
            ("map.fold", [_, init, lam]) => {
                let (v, _) = self.expr(init)?;
                self.b.def_var(acc, v);
                lam
            }
            (_, [_, lam]) => {
                let NTy::Map(_, ot) = self.res(&t) else {
                    return Err(self.err(e.span, name));
                };
                let sk = self.b.ins().iconst(I64, key_kind(&kt));
                let hv = self.b.ins().iconst(I64, i64::from(ot.heap()));
                let empty = self.rt("marmot_map_new", &[sk, hv]);
                self.b.def_var(acc, empty);
                lam
            }
            _ => return Err(self.err(e.span, name)),
        };
        let (kt, vt, tt) = ((*kt).clone(), (*vt).clone(), t.clone());
        let name = name.to_string();
        self.counted(n, &mut |f: &mut Self, i| {
            let k = f.rt("marmot_map_key", &[mp, i]);
            let v = f.rt("marmot_map_val", &[mp, i]);
            let cur = f.b.use_var(acc);
            match name.as_str() {
                "map.fold" => {
                    let r = f.lambda(lam, &[(cur, tt.clone()), (k, kt.clone()), (v, vt.clone())])?;
                    if tt.heap() {
                        f.drop_val(cur);
                    }
                    f.b.def_var(acc, r);
                }
                "map.map" => {
                    let r = f.lambda(lam, &[(k, kt.clone()), (v, vt.clone())])?;
                    if kt.heap() {
                        f.dup(k);
                    }
                    let o = f.rt("marmot_map_set", &[cur, k, r]);
                    f.b.def_var(acc, o);
                }
                _ => {
                    let keep = f.lambda(lam, &[(k, kt.clone()), (v, vt.clone())])?;
                    let (yes, no, next) = (f.b.create_block(), f.b.create_block(), f.b.create_block());
                    f.b.ins().brif(keep, yes, &[], no, &[]);
                    f.b.switch_to_block(yes);
                    f.b.seal_block(yes);
                    if kt.heap() {
                        f.dup(k);
                    }
                    if vt.heap() {
                        f.dup(v);
                    }
                    let o = f.rt("marmot_map_set", &[cur, k, v]);
                    f.b.def_var(acc, o);
                    f.b.ins().jump(next, &[]);
                    f.b.switch_to_block(no);
                    f.b.seal_block(no);
                    f.b.ins().jump(next, &[]);
                    f.b.switch_to_block(next);
                    f.b.seal_block(next);
                }
            }
            Ok(None)
        })?;
        self.release(mp, owned);
        Ok((self.b.use_var(acc), t))
    }
}
