use super::*;
use crate::ir::CollKind;

impl FnGen<'_, '_, '_> {
    // ---------- calls ----------

    pub(crate) fn call(&mut self, e: &Expr, name: &str, args: &[Expr], targs: &[Ty]) -> R<(Value, NTy)> {
        let t = self.ty_of(e);
        if self.g.fns.contains_key(name) {
            let targs: Vec<Ty> = targs.iter().map(|x| subst_ty(x, &self.subst)).collect();
            let id = self.g.instance(name, &targs, self.m, e.span)?;
            let flags = self.g.borrowed.get(name).cloned().unwrap_or_default();
            let (vals, cleanup) = if flags.iter().any(|b| *b) {
                self.args_with_views(args, &flags)?
            } else {
                let refs: Vec<&Expr> = args.iter().collect();
                (self.owned_args(&refs)?, Vec::new())
            };
            let r = self.fref(id);
            let call = self.b.ins().call(r, &vals);
            let v = self.b.inst_results(call)[0];
            // what the call only borrowed from temporaries is released now (also if it threw)
            for c in cleanup {
                self.drop_val(c);
            }
            if self.g.throws.fns.contains(name) {
                self.check_exc();
            }
            return Ok((v, t?));
        }
        let int = |f: &mut Self, x: &Expr| -> R<Value> { Ok(f.expr(x)?.0) };
        match (name, args) {
            // wrapping 64-bit arithmetic (Rust `wrapping_add`/`wrapping_mul`)
            ("wrapAdd" | "wrapMul", [a, b]) => {
                let (a, b) = (int(self, a)?, int(self, b)?);
                let r = if name == "wrapAdd" { self.b.ins().iadd(a, b) } else { self.b.ins().imul(a, b) };
                Ok((r, NTy::Int))
            }
            ("intDiv", [a, b]) => {
                let (a, b) = (int(self, a)?, int(self, b)?);
                let zero = self.b.ins().icmp_imm_s(IntCC::Equal, b, 0);
                self.panic_if2(zero, P_DIV0, a, b);
                // i64::MIN / -1 does not fit
                let minus1 = self.b.ins().icmp_imm_s(IntCC::Equal, b, -1);
                let min = self.b.ins().icmp_imm_s(IntCC::Equal, a, i64::MIN);
                let both = self.b.ins().band(minus1, min);
                self.panic_if2(both, P_DIV_OVERFLOW, a, b);
                // TS's `Math.trunc(a / b)` in doubles (every int is an exact double): above 2^53
                // the double quotient can round to the next integer, which the integer one would not
                let (fa, fb) = (self.b.ins().fcvt_from_sint(F64, a), self.b.ins().fcvt_from_sint(F64, b));
                let fq = self.b.ins().fdiv(fa, fb);
                let t = self.b.ins().trunc(fq);
                let q = self.b.ins().fcvt_to_sint_sat(I64, t);
                Ok((q, NTy::Int))
            }
            ("some" | "ok", [x]) | ("err", [x]) => {
                let (v, vt) = self.expr(x)?;
                let t = t?;
                if name == "some" && matches!(self.res(&t), NTy::Opt(_)) {
                    // the nullable layout: a present value is the value itself
                    return Ok((v, t));
                }
                Ok((self.variant(name, Some((v, vt))), t))
            }
            ("none", []) => {
                let t = t?;
                Ok((self.none_val(&t), t))
            }
            ("unwrapOr", [o, d]) => {
                let t = t?;

                let (p, ot, owned) = self.borrow(o)?;
                let (dv, _) = self.expr(d)?;
                let is_some = self.is_some_of(p, &ot);
                let (sb, nb, mb) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
                self.b.append_block_param(mb, I64);
                self.b.ins().brif(is_some, sb, &[], nb, &[]);
                self.b.switch_to_block(sb);
                self.b.seal_block(sb);
                let v = if matches!(self.res(&ot), NTy::Opt(_)) { p } else { self.load(p, HEADER + 1) };
                if t.heap() {
                    self.dup(v);
                    self.drop_val(dv);
                }
                self.b.ins().jump(mb, &[v.into()]);
                self.b.switch_to_block(nb);
                self.b.seal_block(nb);
                self.b.ins().jump(mb, &[dv.into()]);
                self.b.switch_to_block(mb);
                self.b.seal_block(mb);
                let v = self.b.block_params(mb)[0];
                self.release(p, owned);
                Ok((v, t))
            }
            ("equals", [a, b]) => {
                let bt = self.ty_of(b)?;
                let d = self.g.desc(&bt);
                let (x, _, ox) = self.borrow(a)?;
                let (y, _, oy) = self.borrow(b)?;
                let (addr, len) = self.blob(&d);
                let r = self.rt("marmot_equals", &[x, y, addr, len]);
                self.release(x, ox);
                self.release(y, oy);
                Ok((r, NTy::Bool))
            }
            ("assertEqual", [a, b]) => {
                let bt = self.ty_of(b)?;
                let d = self.g.desc(&bt);
                let at = self.at(e.span);
                let (x, _, ox) = self.borrow(a)?;
                let (y, _, oy) = self.borrow(b)?;
                let (addr, len) = self.blob(&d);
                let r = self.rt("marmot_assert_equal", &[x, y, addr, len, at]);
                self.release(x, ox);
                self.release(y, oy);
                Ok((r, t?))
            }
            ("assertTrue", [c]) => {
                let at = self.at(e.span);
                let v = int(self, c)?;
                Ok((self.rt("marmot_assert_true", &[v, at]), t?))
            }
            // a termination measure for the checker: nothing at run time (its argument is pure)
            ("decreases", [_]) => Ok((self.b.ins().iconst(I64, 0), t?)),
            ("range", [a, b]) => {
                let (a, b) = (int(self, a)?, int(self, b)?);
                Ok((self.rt("marmot_range", &[a, b]), t?))
            }
            ("toInt", [s]) => Ok((self.rt_borrowed("marmot_to_int", &[s])?, t?)),
            ("table", [n]) => Ok((self.rt_borrowed("marmot_table", &[n])?, NTy::Str)),
            ("toFloat", [x]) => {
                let v = int(self, x)?;
                let f = self.b.ins().fcvt_from_sint(F64, v);
                Ok((self.float_bits(f), NTy::Float))
            }
            ("floatToInt", [x]) => {
                let v = int(self, x)?;
                Ok((self.rt("marmot_float_to_int", &[v]), t?))
            }
            _ => Err(self.err(e.span, &format!("the standard function `{name}`"))),
        }
    }

    /// `workers.start(handler, …)` → the worker's number; `postMessage(w, msg)` copies `msg`
    /// to the worker; `receive(w)` waits for the next answer (`Result<Out, string>`).
    pub(crate) fn workers(&mut self, e: &Expr, name: &str, args: &[Expr]) -> R<(Value, NTy)> {
        let heap_of = |f: &Self, t: &Ty| -> R<bool> {
            Ok(f.ty(&subst_ty(t, &f.subst)).ok_or_else(|| f.err(e.span, "this worker message type"))?.heap())
        };
        match (name, args) {
            ("start", [Expr { kind: ExprKind::Var(q), .. }, ..]) => {
                let Some(&(_, f)) = self.g.fns.get(q.as_str()) else {
                    return Err(self.err(e.span, "this worker function"));
                };
                let (nparams, ret) = (f.params.len(), f.ret.clone());
                let handler = self.g.instance(q, &[], self.m, e.span)?;
                let wrapper = self.g.worker_wrapper(handler, nparams)?;
                let r = self.fref(wrapper);
                let addr = self.b.ins().func_addr(I64, r);
                let h = i64::from(heap_of(self, &ret)?);
                let out_heap = self.b.ins().iconst(I64, h);
                Ok((self.rt("marmot_worker_start", &[addr, out_heap]), NTy::Int))
            }
            ("postMessage", [w, msg]) => {
                let h = i64::from(heap_of(self, &msg.ty)?);
                let heap = self.b.ins().iconst(I64, h);
                let (wv, _, _) = self.borrow(w)?;
                let (mv, _, owned) = self.borrow(msg)?;
                let r = self.rt("marmot_worker_post", &[wv, mv, heap]);
                self.release(mv, owned);
                Ok((r, NTy::Int))
            }
            ("receive", [w]) => {
                let Ty::Worker(_, out) = subst_ty(&w.ty, &self.subst) else {
                    return Err(self.err(e.span, "this worker type"));
                };
                let h = i64::from(heap_of(self, &out)?);
                let heap = self.b.ins().iconst(I64, h);
                let (wv, _, _) = self.borrow(w)?;
                Ok((self.rt("marmot_worker_receive", &[wv, heap]), self.ty_of(e)?))
            }
            _ => Err(self.err(e.span, &format!("the method `workers.{name}`"))),
        }
    }

    pub(crate) fn method(&mut self, e: &Expr, recv: &Expr, name: &str, args: &[Expr]) -> R<(Value, NTy)> {
        // Regular expressions are literals where they are used: the pattern travels as bytes.
        if let (ExprKind::Regex { pattern, .. }, "test", [x]) = (&recv.kind, name, args) {
            let (addr, len) = self.blob(pattern);
            let mut vals = vec![addr, len];
            let (v, _, owned) = self.borrow(x)?;
            vals.push(v);
            let r = self.rt("marmot_re_test", &vals);
            self.release(v, owned);
            return Ok((r, NTy::Bool));
        }
        if let ("replace" | "replaceAll", [Expr { kind: ExprKind::Regex { pattern, flags }, .. }, to]) = (name, args) {
            let (addr, len) = self.blob(pattern);
            let global = self.b.ins().iconst(I64, i64::from(flags.contains('g')));
            let r = self.rt_borrowed_with("marmot_re_replace", &[recv, to], &[addr, len, global])?;
            return Ok((r, self.ty_of(e)?));
        }
        if let ("split", [Expr { kind: ExprKind::Regex { pattern, .. }, .. }]) = (name, args) {
            let (addr, len) = self.blob(pattern);
            let r = self.rt_borrowed_with("marmot_re_split", &[recv], &[addr, len])?;
            return Ok((r, self.ty_of(e)?));
        }
        let t = self.ty_of(e);
        let rt = self.res(&self.ty_of(recv)?);
        if let NTy::Typed(_) = rt {
            return self.typed_method(e, recv, name, args);
        }
        if rt == NTy::BitSet {
            return self.bit_method(e, recv, name, args);
        }
        if matches!(rt, NTy::Coll(..)) {
            return self.coll_method(e, recv, name, args);
        }
        if rt == NTy::Cap(Cap::Workers) {
            return self.workers(e, name, args);
        }
        let all: Vec<&Expr> = std::iter::once(recv).chain(args.iter()).collect();
        if let (NTy::Arr(_), "slice", []) = (&rt, name, args) {
            // `xs.slice()`: a copy
            let (start, end) = (self.b.ins().iconst(I64, 0), self.b.ins().iconst(I64, i64::MAX));
            return Ok((self.rt_borrowed_with("marmot_arr_slice", &all, &[start, end])?, t?));
        }
        if let (NTy::Arr(_), "slice", [_]) = (&rt, name, args) {
            // `xs.slice(start)`: to the end
            let end = self.b.ins().iconst(I64, i64::MAX);
            return Ok((self.rt_borrowed_with("marmot_arr_slice", &all, &[end])?, t?));
        }
        // TS methods with optional arguments: the runtime function takes them all
        let fill: Option<(&'static str, Vec<Value>)> = match (&rt, name, args.len()) {
            (NTy::Str, "slice", n) | (NTy::Str, "substring", n) => {
                let f = if name == "slice" { "marmot_str_slice16" } else { "marmot_str_substring" };
                Some((f, if n == 1 { vec![self.b.ins().iconst(I64, i64::MAX)] } else { Vec::new() }))
            }
            (NTy::Str, "padStart" | "padEnd", n) => {
                let mut extra = if n == 1 { vec![self.str_lit(" ")] } else { Vec::new() };
                extra.push(self.b.ins().iconst(I64, i64::from(name == "padStart")));
                Some(("marmot_str_pad", extra))
            }
            (NTy::Int, "encode", 0) => Some(("marmot_text_encode", vec![self.str_lit("")])),
            (NTy::Int, "decode", 0) => Some(("marmot_text_decode", vec![self.b.ins().iconst(I64, 0)])),
            (NTy::Cap(Cap::Proc), "run", 2) => Some(("marmot_proc_run", vec![self.b.ins().iconst(I64, 0)])),
            (NTy::Arr(_), "join", 0) => Some(("marmot_arr_join", vec![self.str_lit(",")])),
            (NTy::Int, "toString", 1) => Some(("marmot_int_to_radix", Vec::new())),
            (NTy::Float, "toString", 1) => Some(("marmot_float_to_radix", Vec::new())),
            (NTy::Float, "toPrecision" | "toExponential", n) => {
                let f = if name == "toPrecision" { "marmot_float_to_precision" } else { "marmot_float_to_exponential" };
                Some((f, if n == 0 { vec![self.b.ins().iconst(I64, -1)] } else { Vec::new() }))
            }
            // the position arguments (`s.indexOf(t, from)`): 0 left out, the end for `endsWith`/`lastIndexOf`
            (NTy::Str, "startsWith" | "includes" | "indexOf", 1) => {
                let f = match name {
                    "startsWith" => "marmot_str_starts",
                    "includes" => "marmot_str_includes",
                    _ => "marmot_str_index_of",
                };
                Some((f, vec![self.b.ins().iconst(I64, 0)]))
            }
            (NTy::Str, "endsWith" | "lastIndexOf", 1) => {
                let f = if name == "endsWith" { "marmot_str_ends" } else { "marmot_str_last_index_of" };
                Some((f, vec![self.b.ins().iconst(I64, i64::MAX)]))
            }
            _ => None,
        };
        if let Some((f, extra)) = fill {
            return Ok((self.rt_borrowed_with(f, &all, &extra)?, t?));
        }
        if let (NTy::Str, "concat") = (&rt, name) {
            let mut acc = self.rt_borrowed("marmot_str_same", &[recv])?;
            for a in args {
                let (v, _, o) = self.borrow(a)?;
                let next = self.rt("marmot_str_concat", &[acc, v]);
                self.drop_val(acc);
                self.release(v, o);
                acc = next;
            }
            return Ok((acc, NTy::Str));
        }
        let simple = |n: &'static str| Some(n);
        let f = match (&rt, name) {
            (NTy::Str, "trim") => simple("marmot_str_trim"),
            (NTy::Str, "toLowerCase") => simple("marmot_str_lower"),
            (NTy::Str, "toUpperCase") => simple("marmot_str_upper"),
            (NTy::Str, "startsWith") => simple("marmot_str_starts"),
            (NTy::Str, "endsWith") => simple("marmot_str_ends"),
            (NTy::Str, "includes") => simple("marmot_str_includes"),
            (NTy::Str, "replaceAll") => simple("marmot_str_replace_all"),
            (NTy::Str, "replace") => simple("marmot_str_replace"),
            (NTy::Str, "at") => simple("marmot_str_at"),
            (NTy::Str, "charAt") => simple("marmot_str_char_at"),
            (NTy::Str, "codePointAt") => simple("marmot_str_code_point_at"),
            (NTy::Str, "indexOf") => simple("marmot_str_index_of"),
            (NTy::Str, "lastIndexOf") => simple("marmot_str_last_index_of"),
            (NTy::Str, "repeat") => simple("marmot_str_repeat"),
            (NTy::Str, "trimStart") => simple("marmot_str_trim_start"),
            (NTy::Str, "trimEnd") => simple("marmot_str_trim_end"),
            (NTy::Str, "toString") => simple("marmot_str_same"),
            (NTy::Int, "toString") => simple("marmot_str_from_int"),
            (NTy::Float, "toString") => simple("marmot_str_from_float"),
            (NTy::Float, "toFixed") => simple("marmot_float_to_fixed"),
            (NTy::Str, "split") if args.first().is_some_and(|a| !matches!(a.ty, Ty::Regex)) => {
                simple("marmot_str_split")
            }
            (NTy::Arr(_), "join") => simple("marmot_arr_join"),
            (NTy::Arr(_), "slice") => simple("marmot_arr_slice"),
            (NTy::Map(..), "get") => simple("marmot_map_get"),
            (NTy::Map(..), "has") => simple("marmot_map_has"),
            (NTy::Map(..), "union" | "intersection" | "difference" | "symmetricDifference") => {
                let op = ["union", "intersection", "difference", "symmetricDifference"].iter().position(|o| *o == name);
                let f = ("marmot_set_op", vec![self.b.ins().iconst(I64, op.unwrap_or(0) as i64)]);
                return Ok((self.rt_borrowed_with(f.0, &all, &f.1)?, t?));
            }
            (NTy::Map(..), "isSubsetOf" | "isSupersetOf" | "isDisjointFrom") => {
                let op = ["isSubsetOf", "isSupersetOf", "isDisjointFrom"].iter().position(|o| *o == name);
                let f = ("marmot_set_rel", vec![self.b.ins().iconst(I64, op.unwrap_or(0) as i64)]);
                return Ok((self.rt_borrowed_with(f.0, &all, &f.1)?, t?));
            }
            (NTy::Cap(Cap::Fs), "readToString") => simple("marmot_fs_read"),
            (NTy::Cap(Cap::Fs), "writeString") => simple("marmot_fs_write"),
            (NTy::Cap(Cap::Fs), "listFiles") => simple("marmot_fs_list"),
            (NTy::Cap(Cap::Fs), "lines") => simple("marmot_fs_read_lines"),
            (NTy::Cap(Cap::Fs), "jsonLines") => {
                let Ty::Result(lines, _) = subst_ty(&e.ty, &self.subst) else {
                    return Err(self.err(e.span, "this jsonLines"));
                };
                let Ty::Coll(_, want, _) = *lines else {
                    return Err(self.err(e.span, "this jsonLines"));
                };
                let Some(d) = self.g.check_desc(&want) else {
                    return Err(self.err(e.span, &format!("the jsonLines type `{}`", want.show())));
                };
                let (addr, len) = self.blob(&d);
                return Ok((self.rt_borrowed_with("marmot_fs_json_lines", &all, &[addr, len])?, t?));
            }
            (NTy::Int, "next") => simple("marmot_lines_next"),
            (NTy::Cap(Cap::Fs), "tryExists") => simple("marmot_fs_try_exists"),
            (NTy::Cap(Cap::Fs), "createDirAll") => simple("marmot_fs_create_dir_all"),
            (NTy::Cap(Cap::Fs), "removeFile") => simple("marmot_fs_remove_file"),
            (NTy::Cap(Cap::Fs), "removeDirAll") => simple("marmot_fs_remove_dir_all"),
            (NTy::Cap(Cap::Fs), "renameTo") => simple("marmot_fs_rename_to"),
            (NTy::Cap(Cap::Fs), "metadata") => simple("marmot_fs_metadata"),
            (NTy::Cap(Cap::Fs), "readDir") => simple("marmot_fs_read_dir"),
            (NTy::Cap(Cap::Fs), "readBytes") => simple("marmot_fs_read_bytes"),
            (NTy::Cap(Cap::Fs), "writeBytes") => simple("marmot_fs_write_bytes"),
            (NTy::Cap(Cap::Io), "readStdin") => simple("marmot_io_read_stdin"),
            (NTy::Cap(Cap::Io), "readLine") => simple("marmot_io_read_line"),
            (NTy::Cap(Cap::Io), "writeStr") => simple("marmot_io_write_str"),
            (NTy::Cap(Cap::Io), "writeLine") => simple("marmot_io_write_line"),
            (NTy::Cap(Cap::Io), "flush") => simple("marmot_io_flush"),
            (NTy::Cap(Cap::Clock), "sleepMs") => simple("marmot_clock_sleep"),
            (NTy::Cap(Cap::Clock), "monotonicNs") => simple("marmot_clock_monotonic"),
            (NTy::Cap(Cap::Fs), "createWriter") => simple("marmot_fs_create_write"),
            (NTy::Cap(Cap::Fs), "appendWriter") => simple("marmot_fs_create_append"),
            // a write stream is a number; `writeStr`, `writeLine` and `finish` are its methods
            (NTy::Int, "encode") => simple("marmot_text_encode"),
            (NTy::Int, "decode") => simple("marmot_text_decode"),
            (NTy::Int, "writeStr") => simple("marmot_ws_write"),
            (NTy::Int, "writeLine") => simple("marmot_ws_write_line"),
            (NTy::Int, "finish") => simple("marmot_ws_end"),
            (NTy::Cap(Cap::Clock), "nowMs") => simple("marmot_clock_now"),
            (NTy::Cap(Cap::Log), "info") => simple("marmot_log_info"),
            (NTy::Cap(Cap::Log), "warn") => simple("marmot_log_warn"),
            (NTy::Cap(Cap::Log), "error") => simple("marmot_log_error"),
            (NTy::Cap(Cap::Rand), "uuidV7") => simple("marmot_rand_uuid_v7"),
            (NTy::Cap(Cap::Net), "get") => simple("marmot_net_get"),
            (NTy::Cap(Cap::Env), "get") => simple("marmot_env_get"),
            (NTy::Cap(Cap::Proc), "run") => simple("marmot_proc_run"),
            (NTy::Cap(Cap::Db), "get" | "all" | "insert" | "update" | "delete" | "findBy") => {
                // The row type's description goes along, to write and read rows as JSON.
                let Some(Ty::Table(row)) = args.first().map(|a| subst_ty(&a.ty, &self.subst)) else {
                    return Err(self.err(e.span, &format!("the method `.{name}`")));
                };
                let rt_row = self.ty(&row).ok_or_else(|| self.err(e.span, "this table's row type"))?;
                let d = self.g.desc(&rt_row);
                let (addr, len) = self.blob(&d);
                let f = match name {
                    "get" => "marmot_db_get",
                    "all" => "marmot_db_all",
                    "insert" => "marmot_db_insert",
                    "delete" => "marmot_db_delete",
                    "findBy" => "marmot_db_find_by",
                    _ => "marmot_db_update",
                };
                let mut extra = vec![addr, len];
                if name == "findBy" {
                    // how to bind the value: 0 int, 1 float, 2 boolean, 3 string
                    let vt = args.get(2).map(|a| self.ty_of(a)).transpose()?;
                    let kind = match vt.map(|t| self.res(&t)) {
                        Some(NTy::Int) => 0,
                        Some(NTy::Float) => 1,
                        Some(NTy::Bool) => 2,
                        _ => 3,
                    };
                    extra.insert(0, self.b.ins().iconst(I64, kind));
                }
                let r = self.rt_borrowed_with(f, &all, &extra)?;
                return Ok((r, t?));
            }
            _ => None,
        };
        if let Some(f) = f {
            let t = t?;
            return Ok((self.rt_borrowed(f, &all)?, t));
        }
        let NTy::Arr(et) = &rt else {
            return Err(self.err(e.span, &format!("the method `.{name}`")));
        };
        let et = (**et).clone();
        match (name, args) {
            ("includes", [x, ..]) => {
                let kind = match self.res(&et) {
                    NTy::Float => 1,
                    NTy::Str => 2,
                    NTy::Int | NTy::Bool => 0,
                    _ => return Err(self.err(e.span, "this includes")),
                };
                let (a, _, oa) = self.borrow(recv)?;
                let (v, _, ov) = self.borrow(x)?;
                let k = self.b.ins().iconst(I64, kind);
                let from = match args.get(1) {
                    Some(f) => self.expr(f)?.0,
                    None => self.b.ins().iconst(I64, 0),
                };
                let r = self.rt("marmot_arr_includes", &[a, v, k, from]);
                self.release(a, oa);
                self.release(v, ov);
                Ok((r, NTy::Bool))
            }
            ("indexOf" | "lastIndexOf", [x, ..]) => {
                let kind = match self.res(&et) {
                    NTy::Float => 1,
                    NTy::Str => 2,
                    NTy::Int | NTy::Bool => 0,
                    _ => return Err(self.err(e.span, "this indexOf")),
                };
                let (a, _, oa) = self.borrow(recv)?;
                let (v, _, ov) = self.borrow(x)?;
                let k = self.b.ins().iconst(I64, kind);
                let last = self.b.ins().iconst(I64, i64::from(name == "lastIndexOf"));
                let from = match args.get(1) {
                    Some(f) => self.expr(f)?.0,
                    None => self.b.ins().iconst(I64, if name == "lastIndexOf" { i64::MAX } else { 0 }),
                };
                let r = self.rt("marmot_arr_index_of", &[a, v, k, last, from]);
                self.release(a, oa);
                self.release(v, ov);
                Ok((r, NTy::Int))
            }
            ("at", [_]) => Ok((self.rt_borrowed("marmot_arr_at_js", &all)?, self.ty_of(e)?)),
            ("toReversed", []) => Ok((self.rt_borrowed("marmot_arr_reversed", &all)?, self.ty_of(e)?)),
            ("with", [_, _]) => Ok((self.rt_borrowed("marmot_arr_with", &all)?, self.ty_of(e)?)),
            ("toSorted", []) => Ok((self.rt_borrowed("marmot_arr_sorted_str", &all)?, self.ty_of(e)?)),
            ("flat", []) => {
                let NTy::Arr(inner) = self.res(&et) else {
                    return Err(self.err(e.span, "this flat"));
                };
                let h = self.b.ins().iconst(I64, i64::from(inner.heap()));
                Ok((self.rt_borrowed_with("marmot_arr_flat", &all, &[h])?, self.ty_of(e)?))
            }
            ("concat", _) => {
                let mut acc = self.rt_borrowed("marmot_arr_copy", &[recv])?;
                for a in args {
                    let (v, _, o) = self.borrow(a)?;
                    acc = self.rt("marmot_arr_extend", &[acc, v]);
                    self.release(v, o);
                }
                Ok((acc, self.ty_of(e)?))
            }
            ("toSpliced", [start, rest @ ..]) => {
                let t = self.ty_of(e)?;
                let del = match rest.first() {
                    Some(d) => self.expr(d)?.0,
                    None => self.b.ins().iconst(I64, i64::MAX),
                };
                let h = self.b.ins().iconst(I64, i64::from(et.heap()));
                let mut items = self.rt("marmot_arr_new", &[h]);
                for x in rest.iter().skip(1) {
                    let (v, _) = self.expr(x)?;
                    items = self.arr_push(items, v, &et);
                }
                let st = self.expr(start)?.0;
                let (a, _, oa) = self.borrow(recv)?;
                let r = self.rt("marmot_arr_spliced", &[a, st, del, items]);
                self.release(a, oa);
                self.drop_val(items);
                Ok((r, t))
            }
            ("find" | "findLast" | "findIndex" | "findLastIndex", [lam]) => self.find(e, name, recv, &et, lam),
            ("reduce" | "reduceRight", [lam, init]) => self.reduce(e, name == "reduceRight", recv, &et, lam, init),
            ("flatMap", [lam]) => self.flat_map(e, recv, &et, lam),
            ("map" | "filter", [lam]) => self.list_map(e, name == "map", recv, &et, lam, true),
            ("some" | "every", [lam]) => self.some_every(recv, &et, lam, name == "some"),
            ("toSorted", [cmp]) if self.diff_order(cmp).is_some() && et == NTy::Float => {
                // `(a, b) => a - b` on numbers: sorted natively (the TimSort path runs on NaN)
                let desc = self.diff_order(cmp).expect("order");
                let desc = self.b.ins().iconst(I64, i64::from(desc));
                Ok((self.rt_borrowed_with("marmot_arr_sort_num", &all, &[desc])?, self.ty_of(e)?))
            }
            ("toSorted", [_]) => {
                // V8's TimSort in the runtime, calling the compare function value
                let r = self.rt_borrowed("marmot_arr_sort_fn", &all)?;
                if self.g.throws.closures {
                    self.check_exc();
                }
                Ok((r, self.ty_of(e)?))
            }
            _ => Err(self.err(e.span, &format!("the method `.{name}`"))),
        }
    }

    pub(crate) fn std_call(&mut self, e: &Expr, name: &str, args: &[Expr]) -> R<(Value, NTy)> {
        let t = self.ty_of(e)?;
        // a variable every branch of the next `if` sets (errors::normalize): an immortal
        // placeholder, so dropping it is nothing
        if name == crate::errors::UNINIT {
            return Ok((self.str_lit(""), t));
        }
        // `json.toString(json.encode(v))` writes the text straight from `v`, with no `Json` tree
        if let ("json.toString", [inner]) = (name, args) {
            if let ExprKind::StdCall { name: n2, args: a2, .. } = &inner.kind {
                if n2 == "json.encode" && a2.len() == 1 {
                    let v = &a2[0];
                    let vt = self.ty_of(v)?;
                    let d = self.g.desc(&vt);
                    let (x, _, owned) = self.borrow(v)?;
                    let (addr, len) = self.blob(&d);
                    let r = self.rt("marmot_json_encode_text", &[x, addr, len]);
                    self.release(x, owned);
                    return Ok((r, t));
                }
            }
        }
        if let Some(r) = self.bit_std_call(e, name, args) {
            return r;
        }
        if let Some(r) = self.coll_std_call(e, name, args) {
            return r;
        }
        if let Some(r) = self.typed_std_call(e, name, args) {
            return r;
        }
        if let (crate::syntax::INSTANCEOF, [x], ExprKind::StdCall { targs, .. }) = (name, args, &e.kind) {
            let ids = crate::errors::class_ids(&targs[0], &|n| self.g.aliases.get(n).map(|a| a.1.clone()));
            let (p, xt, owned) = self.borrow(x)?;
            let cls = self.read_field(p, &xt, crate::errors::CLASS_FIELD, x.span)?;
            let mut hit = self.b.ins().iconst(I64, 0);
            for id in ids {
                let lit = self.str_lit(&id);
                let eq = self.rt("marmot_str_eq", &[cls, lit]);
                hit = self.b.ins().bor(hit, eq);
            }
            self.release(p, owned);
            return Ok((hit, t));
        }
        if let ("#nil.text", [x, flag]) = (name, args) {
            // `${x}` of a value that may be missing: the value, or `undefined` / `null`
            let missing = if matches!(flag.kind, ExprKind::Bool(true)) { "null" } else { "undefined" };
            let (p, xt, owned) = self.borrow(x)?;
            let inner = match self.res(&xt) {
                NTy::Opt(x) => Some((*x).clone()),
                NTy::Union(vs) => vs.iter().find_map(|v| match self.res(v) {
                    NTy::Rec(fs) => fs.iter().find(|(n, _)| n == "value").map(|(_, t)| t.clone()),
                    _ => None,
                }),
                _ => None,
            };
            let f = match inner.map(|i| self.res(&i)) {
                Some(NTy::Int) => "marmot_sb_int",
                Some(NTy::Float) => "marmot_sb_float",
                Some(NTy::Bool) => "marmot_sb_bool",
                Some(NTy::Str) => "marmot_sb_str",
                Some(NTy::Dec) => "marmot_sb_dec",
                _ => return Err(self.err(x.span, "this template value")),
            };
            let sb = self.rt("marmot_sb_new", &[]);
            let is_some = self.is_some_of(p, &xt);
            let (some_b, none_b, join) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
            self.b.ins().brif(is_some, some_b, &[], none_b, &[]);
            self.b.switch_to_block(some_b);
            self.b.seal_block(some_b);
            let v = if matches!(self.res(&xt), NTy::Opt(_)) { p } else { self.load(p, HEADER + 1) };
            self.rt(f, &[sb, v]);
            self.b.ins().jump(join, &[]);
            self.b.switch_to_block(none_b);
            self.b.seal_block(none_b);
            let (addr, len) = self.blob(missing);
            self.rt("marmot_sb_lit", &[sb, addr, len]);
            self.b.ins().jump(join, &[]);
            self.b.switch_to_block(join);
            self.b.seal_block(join);
            self.release(p, owned);
            return Ok((sb, t));
        }
        if let (crate::cells::CELL_SET, [cell, v]) = (name, args) {
            // a captured variable's cell (`cells`): written in place, shared by its holders
            let (nv, vt) = self.expr(v)?;
            let (p, _, owned) = self.borrow(cell)?;
            let old = self.load(p, HEADER);
            self.b.ins().store(MemFlagsData::trusted(), nv, p, HEADER * 8);
            if vt.heap() {
                self.drop_val(old);
            }
            self.release(p, owned);
            return Ok((self.none_val(&t), t));
        }
        if let ("str.parseInt", [text, rest @ ..]) = (name, args) {
            // the radix is a double; NaN (as `undefined` converts) when the program gave none
            let radix = match rest {
                [r] => self.expr(r)?.0,
                _ => self.b.ins().iconst(I64, f64::NAN.to_bits() as i64),
            };
            return Ok((self.rt_borrowed_with("marmot_parse_int", &[text], &[radix])?, t));
        }
        let refs: Vec<&Expr> = args.iter().collect();
        let f = match name {
            "str.charCount" => Some("marmot_str_len"),
            "str.chars" => Some("marmot_str_chars"),
            "str.cmp" => Some("marmot_str_compare"),
            "str.stripPrefix" => Some("marmot_str_strip_prefix"),
            "str.stripSuffix" => Some("marmot_str_strip_suffix"),
            "str.sliceChars" => Some("marmot_str_slice"),
            "str.toFloat" => Some("marmot_str_to_float"),
            "str.parseNumber" => Some("marmot_str_to_number"),
            "str.parseFloat" => Some("marmot_parse_float"),
            "str.fromInt" => Some("marmot_str_from_int"),
            "str.fromFloat" => Some("marmot_str_from_float"),
            "#text.encoder" | "#text.decoder" => {
                // numbers with no state: the encoder is 0, the decoder is its flags
                let flags = match args.first().map(|a| &a.kind) {
                    Some(ExprKind::Int(n)) => *n,
                    _ => 0,
                };
                return Ok((self.b.ins().iconst(I64, flags), t));
            }
            "paths.joinPath" => Some("marmot_paths_join_path"),
            "paths.fileName" => Some("marmot_paths_file_name"),
            "paths.extension" => Some("marmot_paths_extension"),
            "paths.parent" => Some("marmot_paths_parent"),
            "crypto.randomUUID" => Some("marmot_crypto_random_uuid"),
            "dec.parse" => Some("marmot_dec_parse"),
            "dec.lit" => Some("marmot_dec_lit"),
            "dec.fromInt" => Some("marmot_dec_from_int"),
            "dec.add" => Some("marmot_dec_add"),
            "dec.sub" => Some("marmot_dec_sub"),
            "dec.mul" => Some("marmot_dec_mul"),
            "dec.cmp" => Some("marmot_dec_cmp"),
            "dec.round" => Some("marmot_dec_round"),
            "dec.toString" => Some("marmot_dec_to_string"),
            "json.fromStr" => Some("marmot_json_parse"),
            "json.toString" => Some("marmot_json_stringify"),
            "json.toStringPretty" => Some("marmot_json_stringify_pretty"),
            "json.asStr" => Some("marmot_json_as_str"),
            "json.asF64" => Some("marmot_json_as_f64"),
            "json.asBool" => Some("marmot_json_as_bool"),
            "json.asArray" => Some("marmot_json_as_array"),
            "json.asObject" => Some("marmot_json_as_object"),
            "json.isNull" => Some("marmot_json_is_null"),
            "json.get" => Some("marmot_json_get"),
            "map.keys" => Some("marmot_map_keys"),
            "map.values" => Some("marmot_map_values"),
            "map.get" => Some("marmot_map_get"),
            "list.get" => Some("marmot_arr_at"),
            "list.chunks" => Some("marmot_arr_chunks"),
            "list.windows" => Some("marmot_arr_windows"),
            "http.match" => Some("marmot_http_match"),
            "http.json" => Some("marmot_http_json"),
            "http.text" => Some("marmot_http_text"),
            "http.empty" => Some("marmot_http_empty"),
            "#num.toInteger" => Some("marmot_num_to_integer"),
            "#num.index" => Some("marmot_num_index"),
            "#num.ceil" => Some("marmot_num_ceil"),
            "#num.toFloats" => Some("marmot_arr_to_floats"),
            "#num.truthy" => Some("marmot_num_truthy"),
            "#arr.toStrings" => Some("marmot_arr_to_strings"),
            _ => None,
        };
        if let Some(f) = f {
            return Ok((self.rt_borrowed(f, &refs)?, t));
        }
        if let Some((ns, f)) = name.split_once('.') {
            if let Some(v) = stdlib::ns_const_value(ns, f) {
                return Ok((self.b.ins().iconst(I64, v), t));
            }
            if ns == "Math" || ns == "Number" {
                return self.math(e, f, args, t);
            }
        }
        match (name, args) {
            ("json.encode", [v]) => {
                let vt = self.ty_of(v)?;
                let d = self.g.desc(&vt);
                let (x, _, owned) = self.borrow(v)?;
                let (addr, len) = self.blob(&d);
                let r = self.rt("marmot_json_encode", &[x, addr, len]);
                self.release(x, owned);
                Ok((r, t))
            }
            ("json.toWriter", [w, v]) => {
                let vt = self.ty_of(v)?;
                let d = self.g.desc(&vt);
                let (wv, _, wowned) = self.borrow(w)?;
                let (x, _, owned) = self.borrow(v)?;
                let (addr, len) = self.blob(&d);
                let r = self.rt("marmot_json_to_writer", &[wv, x, addr, len]);
                self.release(x, owned);
                self.release(wv, wowned);
                Ok((r, t))
            }
            ("#js.stringify", [v, d, gap]) => {
                let ExprKind::Str(d) = &d.kind else { return Err(self.err(e.span, "this JSON.stringify")) };
                let (x, _, owned) = self.borrow(v)?;
                let (addr, len) = self.blob(d);
                let (g, _, gowned) = self.borrow(gap)?;
                let r = self.rt("marmot_js_stringify", &[x, addr, len, g]);
                self.release(g, gowned);
                self.release(x, owned);
                Ok((r, t))
            }
            ("json.decode", [text]) => {
                let Ty::Result(want, _) = subst_ty(&e.ty, &self.subst) else {
                    return Err(self.err(e.span, "this json.decode"));
                };
                let Some(d) = self.g.check_desc(&want) else {
                    return Err(self.err(e.span, &format!("the json.decode type `{}`", want.show())));
                };
                let (x, _, owned) = self.borrow(text)?;
                let (addr, len) = self.blob(&d);
                let r = self.rt("marmot_json_decode", &[x, addr, len]);
                self.release(x, owned);
                Ok((r, t))
            }
            ("map.empty" | "#set.new", []) => {
                let NTy::Map(k, v) = self.res(&t) else {
                    return Err(self.err(e.span, "this Map"));
                };
                let sk = self.b.ins().iconst(I64, key_kind(&k));
                let hv = self.b.ins().iconst(I64, i64::from(v.heap()));
                Ok((self.rt("marmot_map_new", &[sk, hv]), t))
            }
            ("map.set", [m, k, v]) => {
                let vals = self.owned_args(&[m, k, v])?;
                Ok((self.rt("marmot_map_set", &vals), t))
            }
            ("#set.add", [m, k]) => {
                let mut vals = self.owned_args(&[m, k])?;
                vals.push(self.b.ins().iconst(I64, 0));
                Ok((self.rt("marmot_map_set", &vals), t))
            }
            ("#set.from", [xs]) => {
                let NTy::Map(k, _) = self.res(&t) else {
                    return Err(self.err(e.span, "this Set"));
                };
                let kind = self.b.ins().iconst(I64, key_kind(&k));
                let (a, _, owned) = self.borrow(xs)?;
                let r = self.rt("marmot_set_from", &[a, kind]);
                self.release(a, owned);
                Ok((r, t))
            }
            // `xs[i]` known to be a position (`#arr.get`), or read as a row (`#arr.row`: stops outside)
            ("#arr.get" | "#arr.row", [xs, i]) => {
                let (p, _, owned) = self.borrow(xs)?;
                let iv = self.expr(i)?.0;
                // a proven position needs no bounds check (`check/index.rs` proved it)
                let v = self.elem_load(xs, p, iv, name == "#arr.row")?;
                if t.heap() {
                    self.dup(v);
                }
                self.release(p, owned);
                Ok((v, t))
            }
            ("#arr.assign", [xs, i, x]) => {
                let et = match self.res(&self.ty_of(xs)?) {
                    NTy::Arr(et) => (*et).clone(),
                    _ => NTy::Str,
                };
                let vals = self.owned_args(&[xs, i, x])?;
                Ok((self.arr_assign(vals[0], vals[1], vals[2], &et), t))
            }
            // `for (...) xs.push(literal)` as one fill (`fill.rs`)
            ("#arr.pushN", [xs, x, n]) => {
                let vals = self.owned_args(&[xs, x, n])?;
                Ok((self.rt("marmot_arr_push_n", &vals), t))
            }
            ("#arr.pop" | "#arr.shift", [xs]) => {
                let a = self.owned_args(&[xs])?[0];
                let first = self.b.ins().iconst(I64, i64::from(name == "#arr.shift"));
                Ok((self.rt("marmot_arr_pop", &[a, first]), t))
            }
            ("#map.delete", [m, k]) => {
                let mv = self.owned_args(&[m])?[0];
                let (kv, _, owned) = self.borrow(k)?;
                let r = self.rt("marmot_map_delete", &[mv, kv]);
                self.release(kv, owned);
                Ok((r, t))
            }
            // value semantics: the copy is the same value (copied when one side changes it)
            ("#map.copy", [m]) => Ok((self.owned_args(&[m])?[0], t)),
            ("list.set", [xs, i, x]) => {
                let vals = self.owned_args(&[xs, i, x])?;
                Ok((self.rt("marmot_arr_set", &vals), t))
            }
            ("list.map" | "list.filter", [xs, lam]) => {
                let NTy::Arr(et) = self.res(&self.ty_of(xs)?) else {
                    return Err(self.err(e.span, name));
                };
                self.list_map(e, name == "list.map", xs, &et, lam, false)
            }
            ("list.binarySearch", [xs, x]) => {
                let NTy::Arr(et) = self.res(&self.ty_of(xs)?) else {
                    return Err(self.err(e.span, name));
                };
                let kind = match self.res(&et) {
                    NTy::Float => 1,
                    NTy::Str => 2,
                    NTy::Int => 0,
                    _ => return Err(self.err(e.span, "this binarySearch")),
                };
                let (a, _, oa) = self.borrow(xs)?;
                let (v, _, ov) = self.borrow(x)?;
                let k = self.b.ins().iconst(I64, kind);
                let r = self.rt("marmot_arr_binary_search", &[a, v, k]);
                self.release(a, oa);
                self.release(v, ov);
                Ok((r, t))
            }
            ("list.sortByKey", [xs, lam]) => self.list_sort_by_key(xs, lam, t),
            ("list.fold", [xs, init, lam]) => self.list_fold(e, xs, init, lam),
            ("map.map" | "map.filter" | "map.fold", _) => self.map_hof(e, name, args),
            ("#bit.and" | "#bit.or" | "#bit.xor" | "#bit.shl" | "#bit.shr" | "#bit.ushr" | "#bit.not", _) => {
                let op = ["and", "or", "xor", "shl", "shr", "ushr", "not"]
                    .iter()
                    .position(|o| name.strip_prefix("#bit.") == Some(*o));
                let opv = self.b.ins().iconst(I64, op.unwrap_or(6) as i64);
                let a = self.expr(&args[0])?.0;
                let b = match args.get(1) {
                    Some(x) => self.expr(x)?.0,
                    None => self.b.ins().iconst(I64, 0),
                };
                Ok((self.rt("marmot_bit", &[opv, a, b]), t))
            }
            ("#rec.project", [x]) => {
                let NTy::Rec(layout) = self.res(&t) else {
                    return Err(self.err(e.span, "this record"));
                };
                let (p, xt, owned) = self.borrow(x)?;
                let mut vals = Vec::new();
                for (n, ft) in layout.iter() {
                    let v = self.read_field(p, &xt, n, e.span)?;
                    if ft.heap() {
                        self.dup(v);
                    }
                    vals.push(v);
                }
                let r = self.alloc_rec(&layout, &vals);
                self.release(p, owned);
                Ok((r, t))
            }
            ("#nil.null" | "#nil.undefined", []) => Ok((self.none_val(&t), t)),
            // `xs[i]` tested for `undefined` at once: a bounds check, no `Option` record
            ("#nil.is" | "#nil.isUndefined", [x]) if self.index_parts(x).is_some() => {
                let (xs, i) = self.index_parts(x).expect("index");
                let (p, _, owned) = self.borrow(xs)?;
                let iv = self.expr(i)?.0;
                let c = self.arr_in_range(p, iv);
                let v = self.bool_of(c);
                self.release(p, owned);
                Ok((v, t))
            }
            ("#nil.value", [x]) if self.index_parts(x).is_some() => {
                let (xs, i) = self.index_parts(x).expect("index");
                let (p, _, owned) = self.borrow(xs)?;
                let iv = self.expr(i)?.0;
                let v = self.elem_load(xs, p, iv, true)?;
                if t.heap() {
                    self.dup(v);
                }
                self.release(p, owned);
                Ok((v, t))
            }
            ("#nil.or", [x, lam]) if self.code_point_or(x, lam).is_some() => {
                // `s.codePointAt(i) ?? 0`: one call, no `Option` record
                let (recv, i, d) = self.code_point_or(x, lam).expect("code point");
                let d = self.b.ins().iconst(I64, d);
                Ok((self.rt_borrowed_with("marmot_str_code_point_or", &[recv, i], &[d])?, t))
            }
            ("#nil.or", [x, lam]) if self.coll_or_parts(x, lam).is_some() => {
                // `d.front() ?? 0`, `m.get(k) ?? 0` on a VecDeque or BTreeMap of numbers: no `Option` record
                let (recv, f, arg, d) = self.coll_or_parts(x, lam).expect("collection read");
                let (c, _, oc) = self.borrow(recv)?;
                let mut vals = vec![c];
                let mut temp = None;
                match arg {
                    Some(a) => {
                        let (av, _, owned) = self.borrow(a)?;
                        vals.push(av);
                        temp = owned.then_some(av);
                    }
                    None => vals.push(self.b.ins().iconst(I64, i64::from(f == "marmot_deque_back_or"))),
                }
                vals.push(self.expr(d)?.0);
                let r = self.rt(
                    if f.ends_with("front_or") || f.ends_with("back_or") { "marmot_deque_end_or" } else { f },
                    &vals,
                );
                if let Some(a) = temp {
                    self.drop_val(a);
                }
                self.release(c, oc);
                Ok((r, t))
            }
            ("#nil.or", [x, lam]) if self.map_get_or(x, lam).is_some() => {
                // `m.get(k) ?? 0` on a Map of numbers: one lookup, no `Option` record
                let (recv, k, d) = self.map_get_or(x, lam).expect("map get");
                let (dv, _) = self.expr(d)?;
                Ok((self.rt_borrowed_with("marmot_map_get_or", &[recv, k], &[dv])?, t))
            }
            ("#nil.or", [x, lam]) if self.index_parts(x).is_some() => {
                // `xs[i] ?? d`: the element when `i` is a position, else d (evaluated only then)
                let (xs, i) = self.index_parts(x).expect("index");
                let (p, _, owned) = self.borrow(xs)?;
                let iv = self.expr(i)?.0;
                let inside = self.arr_in_range(p, iv);
                let (sb, nb, mb) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
                self.b.append_block_param(mb, I64);
                self.b.ins().brif(inside, sb, &[], nb, &[]);
                self.b.switch_to_block(sb);
                self.b.seal_block(sb);
                let v = self.elem_load(xs, p, iv, false)?;
                if t.heap() {
                    self.dup(v);
                }
                self.b.ins().jump(mb, &[v.into()]);
                self.b.switch_to_block(nb);
                self.b.seal_block(nb);
                self.cond_depth += 1;
                let d = self.lambda(lam, &[])?;
                self.cond_depth -= 1;
                self.b.ins().jump(mb, &[d.into()]);
                self.b.switch_to_block(mb);
                self.b.seal_block(mb);
                let v = self.b.block_params(mb)[0];
                self.release(p, owned);
                Ok((v, t))
            }
            ("#nil.is" | "#nil.isNull" | "#nil.isUndefined", [x]) => {
                let (p, xt, owned) = self.borrow(x)?;
                let v = self.is_some_of(p, &xt);
                self.release(p, owned);
                Ok((v, t))
            }
            ("#nil.value", [x]) => {
                let (p, xt, owned) = self.borrow(x)?;
                if matches!(self.res(&xt), NTy::Opt(_)) {
                    // the value is the optional value itself
                    if !owned {
                        self.dup(p);
                    }
                    return Ok((p, t));
                }
                let v = self.load(p, HEADER + 1);
                if t.heap() {
                    self.dup(v);
                }
                self.release(p, owned);
                Ok((v, t))
            }
            ("#nil.or", [a, lam]) => {
                // `a ?? b`: the value in a, else b (evaluated only then)
                let (p, at, owned) = self.borrow(a)?;
                let keep = self.res(&at) == self.res(&t) || matches!(self.res(&at), NTy::Opt(_));
                let is_some = self.is_some_of(p, &at);
                let (sb, nb, mb) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
                self.b.append_block_param(mb, I64);
                self.b.ins().brif(is_some, sb, &[], nb, &[]);
                self.b.switch_to_block(sb);
                self.b.seal_block(sb);
                let v = if keep { p } else { self.load(p, HEADER + 1) };
                if t.heap() {
                    self.dup(v);
                }
                self.b.ins().jump(mb, &[v.into()]);
                self.b.switch_to_block(nb);
                self.b.seal_block(nb);
                self.cond_depth += 1;
                let d = self.lambda(lam, &[])?;
                self.cond_depth -= 1;
                self.b.ins().jump(mb, &[d.into()]);
                self.b.switch_to_block(mb);
                self.b.seal_block(mb);
                let v = self.b.block_params(mb)[0];
                self.release(p, owned);
                Ok((v, t))
            }
            ("#nil.chain", [a, lam]) => {
                // `a?.rest`: rest on the value in a, else undefined
                let (p, at, owned) = self.borrow(a)?;
                let ExprKind::Lambda { params, ret: Some(ret), .. } = &lam.kind else {
                    return Err(self.err(e.span, "this `?.`"));
                };
                let pt = params[0].ty.as_ref().and_then(|x| self.ty(x));
                let (Some(pt), Some(body)) = (pt, self.ty(ret)) else {
                    return Err(self.err(e.span, "this `?.`"));
                };
                let flat = self.res(&body) == self.res(&t) || matches!(self.res(&t), NTy::Opt(_));
                let is_some = self.is_some_of(p, &at);
                let (sb, nb, mb) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
                self.b.append_block_param(mb, I64);
                self.b.ins().brif(is_some, sb, &[], nb, &[]);
                self.b.switch_to_block(sb);
                self.b.seal_block(sb);
                let v = if matches!(self.res(&at), NTy::Opt(_)) { p } else { self.load(p, HEADER + 1) };
                self.cond_depth += 1;
                let r = self.lambda(lam, &[(v, pt)])?;
                self.cond_depth -= 1;
                let r = if flat { r } else { self.variant("some", Some((r, body))) };
                self.b.ins().jump(mb, &[r.into()]);
                self.b.switch_to_block(nb);
                self.b.seal_block(nb);
                let none = self.none_val(&t);
                self.b.ins().jump(mb, &[none.into()]);
                self.b.switch_to_block(mb);
                self.b.seal_block(mb);
                let v = self.b.block_params(mb)[0];
                self.release(p, owned);
                Ok((v, t))
            }
            _ => Err(self.err(e.span, &format!("the standard function `{name}`"))),
        }
    }
}

impl FnGen<'_, '_, '_> {
    /// A compare function that is `(a, b) => a - b` (`Some(false)`) or `(a, b) => b - a`
    /// (`Some(true)`): a closure without captures whose body only returns that difference.
    fn diff_order(&self, cmp: &Expr) -> Option<bool> {
        let ExprKind::Closure { func, captures, .. } = &cmp.kind else { return None };
        let (_, f) = self.g.fns.get(func)?;
        let ([p, q], [Stmt { kind: StmtKind::Return(r), .. }], true) =
            (f.params.as_slice(), f.body.as_slice(), captures.is_empty())
        else {
            return None;
        };
        let ExprKind::Binary(BinOp::Sub, l, r) = &r.kind else { return None };
        match (&l.kind, &r.kind) {
            (ExprKind::Var(x), ExprKind::Var(y)) if *x == p.name && *y == q.name => Some(false),
            (ExprKind::Var(x), ExprKind::Var(y)) if *x == q.name && *y == p.name => Some(true),
            _ => None,
        }
    }

    /// `m.get(k) ?? <number literal>` on a Map whose values are not heap values.
    /// `d.front() ?? n`, `d.back() ?? n`, `d.get(i) ?? n` and `m.get(k) ?? n` on a `VecDeque` or
    /// `BTreeMap` of numbers (`n` a literal): the collection, the runtime function, the
    /// argument and the literal.
    fn coll_or_parts<'e>(
        &self,
        x: &'e Expr,
        lam: &'e Expr,
    ) -> Option<(&'e Expr, &'static str, Option<&'e Expr>, &'e Expr)> {
        let ExprKind::Method { recv, name, args, .. } = &x.kind else { return None };
        let ExprKind::Lambda { body: LambdaBody::Expr(d), .. } = &lam.kind else { return None };
        if !matches!(d.kind, ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Bool(_)) {
            return None;
        }
        let NTy::Coll(kind, a, vt) = self.res(&self.ty_of(recv).ok()?) else { return None };
        let (f, arg) = match (kind, name.as_str(), args.as_slice()) {
            (CollKind::Deque, "front", []) => ("marmot_deque_front_or", None),
            (CollKind::Deque, "back", []) => ("marmot_deque_back_or", None),
            (CollKind::Deque, "get", [i]) => ("marmot_deque_get_or", Some(i)),
            (CollKind::Sorted, "get", [k]) => ("marmot_sorted_get_or", Some(k)),
            _ => return None,
        };
        let elem = if kind == CollKind::Deque { a } else { vt };
        (!elem.heap() && self.res(&elem) == self.res(&self.ty_of(d).ok()?)).then_some((&**recv, f, arg, &**d))
    }

    fn map_get_or<'e>(&self, x: &'e Expr, lam: &'e Expr) -> Option<(&'e Expr, &'e Expr, &'e Expr)> {
        let ExprKind::Method { recv, name, args, .. } = &x.kind else { return None };
        let ExprKind::Lambda { body: LambdaBody::Expr(d), .. } = &lam.kind else { return None };
        let ([k], true, true) = (
            args.as_slice(),
            name == "get",
            matches!(d.kind, ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Bool(_)),
        ) else {
            return None;
        };
        let NTy::Map(_, vt) = self.res(&self.ty_of(recv).ok()?) else { return None };
        (!vt.heap() && self.res(&vt) == self.res(&self.ty_of(d).ok()?)).then_some((&**recv, k, &**d))
    }

    /// `s.codePointAt(i) ?? <int literal>`: the string, the position and the literal.
    fn code_point_or<'e>(&self, x: &'e Expr, lam: &Expr) -> Option<(&'e Expr, &'e Expr, i64)> {
        let ExprKind::Method { recv, name, args, .. } = &x.kind else { return None };
        let ExprKind::Lambda { body: LambdaBody::Expr(d), .. } = &lam.kind else { return None };
        let ExprKind::Int(d) = d.kind else { return None };
        let ([i], true) = (args.as_slice(), name == "codePointAt") else { return None };
        (self.res(&self.ty_of(recv).ok()?) == NTy::Str).then_some((&**recv, i, d))
    }

    /// The arguments of a call of a function with borrowed parameters (`borrow.rs`): a view of
    /// the caller's value (no `dup`) for each borrowed one, an owned value for the others, and
    /// the temporaries to release after the call. A view of a path rooted at a local that another
    /// argument mentions too is an owned copy instead: that argument may give the local away.
    pub(crate) fn args_with_views(&mut self, args: &[Expr], flags: &[bool]) -> R<(Vec<Value>, Vec<Value>)> {
        let counts: Vec<BTreeMap<String, usize>> = args
            .iter()
            .map(|a| {
                let mut m = BTreeMap::new();
                super::super::live::count_vars(a, &mut m);
                m
            })
            .collect();
        let mut out: Vec<Option<Value>> = vec![None; args.len()];
        let mut cleanup = Vec::new();
        // (another view of the local is harmless: a view never gives anything away)
        let pure_view = |j: usize| flags.get(j).copied().unwrap_or(false) && view_root(&args[j]).is_some();
        // 0: evaluated (an owned value, or a temporary the call only borrows), 1: views of the
        // caller's values, 2: locals given away. Everything that makes values comes first, so
        // nothing that makes one can reuse the memory of a local a view still points into.
        let kind: Vec<u8> = args
            .iter()
            .enumerate()
            .map(|(i, a)| {
                if !flags.get(i).copied().unwrap_or(false) {
                    return if self.is_local(a) { 2 } else { 0 };
                }
                let shared = view_root(a)
                    .is_some_and(|r| (0..args.len()).any(|j| j != i && counts[j].contains_key(r) && !pure_view(j)));
                if shared || self.view_type(a).is_none() {
                    0
                } else {
                    1
                }
            })
            .collect();
        for pass in 0..3u8 {
            for (i, a) in args.iter().enumerate() {
                if kind[i] != pass {
                    continue;
                }
                let borrowed = flags.get(i).copied().unwrap_or(false);
                match (pass, borrowed) {
                    (1, _) => {
                        let (v, _, mut rest) = self.view(a)?;
                        cleanup.append(&mut rest);
                        out[i] = Some(v);
                    }
                    (_, true) => {
                        let (v, _, mut rest) = self.owned_view(a)?;
                        cleanup.append(&mut rest);
                        out[i] = Some(v);
                    }
                    _ => out[i] = Some(self.expr(a)?.0),
                }
            }
        }
        Ok((out.into_iter().flatten().collect(), cleanup))
    }

    /// The type of `e` when it can be viewed without evaluating anything: a local, a field of a
    /// viewed record, the value of a viewed optional value (`view`).
    fn view_type(&self, e: &Expr) -> Option<NTy> {
        match &e.kind {
            ExprKind::Var(x) => self.vars.get(x).map(|v| v.1.clone()),
            ExprKind::Field(b, f) if f != "length" && f != "size" => {
                let bt = self.view_type(b)?;
                matches!(self.res(&bt), NTy::Rec(_) | NTy::Union(_)).then(|| self.ty_of(e).ok()).flatten()
            }
            ExprKind::StdCall { name, args, .. } if name == "#nil.value" && args.len() == 1 => {
                let xt = self.view_type(&args[0])?;
                matches!(self.res(&xt), NTy::Opt(_) | NTy::Union(_)).then(|| self.ty_of(e).ok()).flatten()
            }
            _ => None,
        }
    }

    /// A borrowed look at the value of `e` (a path `view_type` accepts): a local as it is, a
    /// field of a viewed record without counting it, the value of a viewed optional value.
    fn view(&mut self, e: &Expr) -> R<(Value, NTy, Vec<Value>)> {
        match &e.kind {
            // (a local has the type it was declared with; the expression's type may be a narrowed one)
            ExprKind::Var(x) if self.vars.contains_key(x) => {
                self.visit(x);
                let (var, t) = self.vars[x].clone();
                Ok((self.b.use_var(var), t, Vec::new()))
            }
            ExprKind::Field(b, f) if f != "length" && f != "size" => {
                let (p, bt, cl) = self.view(b)?;
                let v = self.read_field(p, &bt, f, e.span)?;
                let t = self.ty_of(e)?;
                Ok((v, t, cl))
            }
            ExprKind::StdCall { name, args, .. } if name == "#nil.value" && args.len() == 1 => {
                let (p, xt, cl) = self.view(&args[0])?;
                let t = self.ty_of(e)?;
                match self.res(&xt) {
                    NTy::Opt(_) => Ok((p, t, cl)),
                    _ => {
                        let v = self.load(p, HEADER + 1);
                        Ok((v, t, cl))
                    }
                }
            }
            _ => self.owned_view(e),
        }
    }

    fn owned_view(&mut self, e: &Expr) -> R<(Value, NTy, Vec<Value>)> {
        let (v, t) = self.expr(e)?;
        let cl = if t.heap() { vec![v] } else { Vec::new() };
        Ok((v, t, cl))
    }
}

/// The local a viewed path starts at (`t` of `t.left`, `#nil.value(t).left`).
fn view_root(e: &Expr) -> Option<&str> {
    match &e.kind {
        ExprKind::Var(x) => Some(x),
        ExprKind::Field(b, _) => view_root(b),
        ExprKind::StdCall { name, args, .. } if name == "#nil.value" && args.len() == 1 => view_root(&args[0]),
        _ => None,
    }
}
