//! Arrays read and written inline. An array is the runtime's `ArrObj`, whose words are
//! `[tag, heap, ptr, len, cap]` (`RVec` in the runtime gives the last three a fixed layout), and
//! the `Rc` strong count is the word two before it. Element reads, `length`, writes to a position
//! inside the array and appends with room left are a few instructions here; everything else
//! (copies, growing, out-of-range errors) calls the runtime as before.
//!
//! Check elimination: a read the checker proved inside (`#arr.get`) has no bounds check; a
//! `xs[i]` whose `undefined` case is tested at once (`if (xs[i])`, `xs[i] ?? d`, the lowering of
//! `xs[i]` in a condition) is a bounds check, not an `Option` record.

use super::*;

/// Word offsets in an `ArrObj`.
const ARR_PTR: i32 = 2;
const ARR_LEN: i32 = 3;
const ARR_CAP: i32 = 4;
/// The `Rc` strong count, two words before the value (`RcInner` is `repr(C)`: strong, weak,
/// value); the runtime test `rc_layout_matches_the_compiler` checks it.
pub(crate) const RC_STRONG: i32 = -2;
/// Tag bit of an immortal value, and the tag of a value freed in check mode (the runtime's
/// `IMMORTAL` and `POISON`).
pub(crate) const IMMORTAL: i64 = 1 << 62;
pub(crate) const POISON: i64 = 0xad;

impl FnGen<'_, '_, '_> {
    pub(crate) fn arr_len(&mut self, p: Value) -> Value {
        self.load(p, ARR_LEN)
    }

    /// `s.length` of string `p`: the runtime keeps the UTF-16 length in the string's second word
    /// (`StrObj::len16`, 0 until counted), so a string that was measured once is one load; the
    /// runtime counts the rest.
    pub(crate) fn str_length(&mut self, p: Value) -> Value {
        let known = self.load(p, 1);
        let (fast, slow, done) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
        self.b.append_block_param(done, I64);
        self.b.ins().brif(known, fast, &[], slow, &[]);
        self.b.set_cold_block(slow);
        self.b.switch_to_block(slow);
        self.b.seal_block(slow);
        let r = self.rt("marmot_str_utf16_len", &[p]);
        self.b.ins().jump(done, &[r.into()]);
        self.b.switch_to_block(fast);
        self.b.seal_block(fast);
        self.b.ins().jump(done, &[known.into()]);
        self.b.switch_to_block(done);
        self.b.seal_block(done);
        self.b.block_params(done)[0]
    }

    /// The address of element `i` of array `p`.
    fn arr_slot(&mut self, p: Value, i: Value) -> Value {
        let data = self.load(p, ARR_PTR);
        let off = self.b.ins().ishl_imm_u(i, 3);
        self.b.ins().iadd(data, off)
    }

    /// 1 when array `p` of booleans is packed (one byte per element; the runtime's `PACKED`).
    fn arr_packed(&mut self, p: Value) -> Value {
        let heap = self.load(p, 1);
        self.b.ins().icmp_imm_s(IntCC::Equal, heap, 2)
    }

    /// Runs `packed` or `words` (each makes the result) by the form of array `p` of booleans.
    fn by_form(
        &mut self,
        p: Value,
        packed: &mut dyn FnMut(&mut Self) -> Value,
        words: &mut dyn FnMut(&mut Self) -> Value,
    ) -> Value {
        let is_packed = self.arr_packed(p);
        let (pb, wb, done) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
        self.b.append_block_param(done, I64);
        self.b.ins().brif(is_packed, pb, &[], wb, &[]);
        self.b.switch_to_block(pb);
        self.b.seal_block(pb);
        let v = packed(self);
        self.b.ins().jump(done, &[v.into()]);
        self.b.switch_to_block(wb);
        self.b.seal_block(wb);
        let v = words(self);
        self.b.ins().jump(done, &[v.into()]);
        self.b.switch_to_block(done);
        self.b.seal_block(done);
        self.b.block_params(done)[0]
    }

    fn arr_is_bool(&self, et: &NTy) -> bool {
        self.res(et) == NTy::Bool
    }

    /// The fields of `et` when arrays of it can be stored inline (the runtime's `INLINE`): a
    /// record of 1 to 32 fields that are all numbers or booleans.
    pub(crate) fn inline_layout(&self, et: &NTy) -> Option<Rc<Vec<(String, NTy)>>> {
        match self.res(et) {
            NTy::Rec(fs) if (1..=32).contains(&fs.len()) && fs.iter().all(|(_, t)| !t.heap()) => Some(fs),
            _ => None,
        }
    }

    /// 1 when array `p` stores its records inline (`heap & 0xff == INLINE`).
    fn arr_inline(&mut self, p: Value) -> Value {
        let heap = self.load(p, 1);
        let form = self.b.ins().band_imm_s(heap, 0xff);
        self.b.ins().icmp_imm_s(IntCC::Equal, form, 3)
    }

    /// Turns inline array `p` into an array of record values (a call that does nothing for any
    /// other array), so that the element read after it is a pointer to a record.
    fn ensure_boxed(&mut self, p: Value) {
        let inl = self.arr_inline(p);
        let (unpack, done) = (self.b.create_block(), self.b.create_block());
        self.b.ins().brif(inl, unpack, &[], done, &[]);
        self.b.set_cold_block(unpack);
        self.b.switch_to_block(unpack);
        self.b.seal_block(unpack);
        self.rt("marmot_arr_unpack", &[p]);
        self.b.ins().jump(done, &[]);
        self.b.switch_to_block(done);
        self.b.seal_block(done);
    }

    /// A pointer from which the fields of element `i` (inside) of `p` are read as the fields of a
    /// record are (`load(ptr, HEADER + k)`): the record itself, or for an inline array the
    /// address of the element's words moved back by the record header. It is only for reading
    /// fields: it is no value (no header, no reference count).
    pub(crate) fn arr_fieldbase(&mut self, p: Value, i: Value, stride: usize) -> Value {
        // no branch: both candidates are computed and one chosen (the word at `data[i]` is read
        // in either form: an inline array has at least as many words as elements)
        let inl = self.arr_inline(p);
        let data = self.load(p, ARR_PTR);
        let step = self.b.ins().iconst(I64, stride as i64 * 8);
        let one = self.b.ins().iconst(I64, 8);
        let step = self.b.ins().select(inl, step, one);
        let off = self.b.ins().imul(i, step);
        let at = self.b.ins().iadd(data, off);
        let words = self.b.ins().iadd_imm_s(at, -i64::from(HEADER) * 8);
        let rec = self.b.ins().load(I64, MemFlagsData::trusted(), at, 0);
        self.b.ins().select(inl, words, rec)
    }

    /// A new empty inline array for records laid out as `layout` (`INLINE`).
    pub(crate) fn new_inline_array(&mut self, layout: &[(String, NTy)]) -> Value {
        let names: Vec<&str> = layout.iter().map(|(n, _)| n.as_str()).collect();
        let stride = self.b.ins().iconst(I64, layout.len() as i64);
        let sh = self.b.ins().iconst(I64, shape(&names));
        self.rt("marmot_arr_new_inline", &[stride, sh])
    }

    /// Element `i` of `a` as the argument `pidx` of arrow function `lam`: where its fields lie
    /// (`arr_fieldbase`) when the function only reads fields of it and `et` can be stored inline,
    /// else the element (`arr_load`).
    pub(crate) fn elem_for(&mut self, lam: &Expr, pidx: usize, a: Value, i: Value, et: &NTy) -> Value {
        match self.inline_layout(et) {
            Some(layout) if super::super::borrow::lambda_param_only_field_reads(lam, pidx) => {
                self.arr_fieldbase(a, i, layout.len())
            }
            _ => self.arr_load(a, i, et),
        }
    }

    /// `xs[i].f` where `xs` is an array of records that may be stored inline: the field is read
    /// where it lies, with no record made or counted. `None` when `xs` is not such an array.
    pub(crate) fn elem_field(&mut self, xs: &Expr, i: &Expr, checked: bool, f: &str, span: Span) -> R<Option<Value>> {
        let NTy::Arr(et) = self.res(&self.ty_of(xs)?) else { return Ok(None) };
        let Some(layout) = self.inline_layout(&et) else { return Ok(None) };
        // a position a versioned loop proved (`versions.rs`)
        let checked = checked && self.known_at(xs, i).is_none();
        let (p, _, owned) = self.borrow(xs)?;
        let iv = self.expr(i)?.0;
        let base = if checked {
            let ok = self.arr_in_range(p, iv);
            let (fast, bad, done) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
            self.b.append_block_param(done, I64);
            self.b.ins().brif(ok, fast, &[], bad, &[]);
            self.b.set_cold_block(bad);
            self.b.switch_to_block(bad);
            self.b.seal_block(bad);
            let r = self.rt("marmot_arr_row", &[p, iv]);
            self.b.ins().jump(done, &[r.into()]);
            self.b.switch_to_block(fast);
            self.b.seal_block(fast);
            let b = self.arr_fieldbase(p, iv, layout.len());
            self.b.ins().jump(done, &[b.into()]);
            self.b.switch_to_block(done);
            self.b.seal_block(done);
            self.b.block_params(done)[0]
        } else {
            self.arr_fieldbase(p, iv, layout.len())
        };
        let v = self.read_field(base, &et, f, span)?;
        self.release(p, owned);
        Ok(Some(v))
    }

    /// Element `i` (known to be inside), borrowed; `et`: the element type.
    pub(crate) fn arr_load(&mut self, p: Value, i: Value, et: &NTy) -> Value {
        if self.arr_is_bool(et) {
            return self.by_form(
                p,
                &mut |f| {
                    let data = f.load(p, ARR_PTR);
                    let at = f.b.ins().iadd(data, i);
                    f.b.ins().uload8(I64, MemFlagsData::trusted(), at, 0)
                },
                &mut |f| {
                    let at = f.arr_slot(p, i);
                    f.b.ins().load(I64, MemFlagsData::trusted(), at, 0)
                },
            );
        }
        if self.inline_layout(et).is_some() {
            self.ensure_boxed(p);
        }
        let at = self.arr_slot(p, i);
        self.word_load(at, et)
    }

    /// The element word at `at`; a `number` is loaded as a double (arithmetic on it then needs no
    /// register move).
    pub(crate) fn word_load(&mut self, at: Value, et: &NTy) -> Value {
        if self.res(et) == NTy::Float {
            let d = self.b.ins().load(F64, MemFlagsData::trusted(), at, 0);
            return self.float_bits(d);
        }
        self.b.ins().load(I64, MemFlagsData::trusted(), at, 0)
    }

    /// Stores element word `x` at `at` (a double made just before is stored as it is).
    pub(crate) fn word_store(&mut self, at: Value, x: Value) {
        let x = self.unbitcast(x, F64).unwrap_or(x);
        self.b.ins().store(MemFlagsData::trusted(), x, at, 0);
    }

    /// Stores `x` at element `i` (inside) of an array held alone.
    fn arr_store(&mut self, p: Value, i: Value, x: Value, et: &NTy) {
        if self.arr_is_bool(et) {
            self.by_form(
                p,
                &mut |f| {
                    let data = f.load(p, ARR_PTR);
                    let at = f.b.ins().iadd(data, i);
                    f.b.ins().istore8(MemFlagsData::trusted(), x, at, 0);
                    x
                },
                &mut |f| {
                    let at = f.arr_slot(p, i);
                    f.b.ins().store(MemFlagsData::trusted(), x, at, 0);
                    x
                },
            );
            return;
        }
        let at = self.arr_slot(p, i);
        self.word_store(at, x);
    }

    /// 1 when `0 <= i < xs.length` (one unsigned compare).
    pub(crate) fn arr_in_range(&mut self, p: Value, i: Value) -> Value {
        let n = self.arr_len(p);
        self.b.ins().icmp(IntCC::UnsignedLessThan, i, n)
    }

    /// Element `i` of `p`; outside the array the runtime stops with `what`'s message (checked
    /// first for a freed array in check mode).
    pub(crate) fn arr_load_checked(&mut self, p: Value, i: Value, slow: &'static str, et: &NTy) -> Value {
        let ok = self.arr_in_range(p, i);
        let (fast, bad, done) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
        self.b.append_block_param(done, I64);
        self.b.ins().brif(ok, fast, &[], bad, &[]);
        self.b.set_cold_block(bad);
        self.b.switch_to_block(bad);
        self.b.seal_block(bad);
        let v = self.rt(slow, &[p, i]);
        self.b.ins().jump(done, &[v.into()]);
        self.b.switch_to_block(fast);
        self.b.seal_block(fast);
        let v = self.arr_load(p, i, et);
        self.b.ins().jump(done, &[v.into()]);
        self.b.switch_to_block(done);
        self.b.seal_block(done);
        self.b.block_params(done)[0]
    }

    /// 1 when the caller's reference to heap value `p` is the only one.
    pub(crate) fn unique_inline(&mut self, p: Value) -> Value {
        let strong = self.load(p, RC_STRONG);
        self.b.ins().icmp_imm_s(IntCC::Equal, strong, 1)
    }

    /// Counts an update in place made here (the runtime counts its own): `MARMOT_LEAK_CHECK`
    /// reports the sum, which the golden test `reuse` checks.
    /// The runtime's `marmot_count_reuse` (not 0 under `MARMOT_LEAK_CHECK`).
    pub(crate) fn reuse_flag(&mut self) -> Value {
        let flag_id = self
            .g
            .module
            .declare_data("marmot_count_reuse", cranelift_module::Linkage::Import, true, false)
            .expect("data declaration");
        let flag_at = self.data_addr(flag_id);
        self.b.ins().load(I64, MemFlagsData::trusted(), flag_at, 0)
    }

    fn note_reuse_inline(&mut self) {
        let id = self
            .g
            .module
            .declare_data("marmot_reused_inline", cranelift_module::Linkage::Import, true, false)
            .expect("data declaration");
        let at = self.data_addr(id);
        let flag = self.reuse_flag();
        let (count, done) = (self.b.create_block(), self.b.create_block());
        self.b.ins().brif(flag, count, &[], done, &[]);
        self.b.switch_to_block(count);
        self.b.seal_block(count);
        let n = self.b.ins().load(I64, MemFlagsData::trusted(), at, 0);
        let n = self.b.ins().iadd_imm_s(n, 1);
        self.b.ins().store(MemFlagsData::trusted(), n, at, 0);
        self.b.ins().jump(done, &[]);
        self.b.switch_to_block(done);
        self.b.seal_block(done);
    }

    /// `xs[i] = x` on an owned array `a` (consumed, like `x`): stored in place when `a` is
    /// unique, `i` inside and the elements are not heap values; else the runtime. `inside`: `i`
    /// is known to be a position.
    pub(crate) fn arr_assign(&mut self, a: Value, i: Value, x: Value, et: &NTy, inside: bool) -> Value {
        if et.heap() {
            return self.rt("marmot_arr_assign", &[a, i, x]);
        }
        let inside = if inside { self.b.ins().iconst(I8, 1) } else { self.arr_in_range(a, i) };
        let unique = self.unique_inline(a);
        let fast = self.b.ins().band(inside, unique);
        let (fb, sb, done) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
        self.b.append_block_param(done, I64);
        self.b.ins().brif(fast, fb, &[], sb, &[]);
        self.b.switch_to_block(sb);
        self.b.seal_block(sb);
        let r = self.rt("marmot_arr_assign", &[a, i, x]);
        self.b.ins().jump(done, &[r.into()]);
        self.b.switch_to_block(fb);
        self.b.seal_block(fb);
        self.arr_store(a, i, x, et);
        self.note_reuse_inline();
        self.b.ins().jump(done, &[a.into()]);
        self.b.switch_to_block(done);
        self.b.seal_block(done);
        self.b.block_params(done)[0]
    }

    /// `xs.push(x)` on an owned array `a` (consumed, like `x`): written in place when `a` is
    /// unique and has room; else the runtime (which grows or copies it).
    pub(crate) fn arr_push(&mut self, a: Value, x: Value, et: &NTy) -> Value {
        let n = self.arr_len(a);
        let cap = self.load(a, ARR_CAP);
        let room = self.b.ins().icmp(IntCC::UnsignedLessThan, n, cap);
        let unique = self.unique_inline(a);
        let mut fast = self.b.ins().band(room, unique);
        if self.inline_layout(et).is_some() {
            // an inline array is appended to by the runtime (it copies the record's fields)
            let inl = self.arr_inline(a);
            let boxed = self.b.ins().icmp_imm_s(IntCC::Equal, inl, 0);
            fast = self.b.ins().band(fast, boxed);
        }
        let (fb, sb, done) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
        self.b.append_block_param(done, I64);
        self.b.ins().brif(fast, fb, &[], sb, &[]);
        self.b.switch_to_block(sb);
        self.b.seal_block(sb);
        let r = self.rt("marmot_arr_push", &[a, x]);
        self.b.ins().jump(done, &[r.into()]);
        self.b.switch_to_block(fb);
        self.b.seal_block(fb);
        self.arr_store(a, n, x, et);
        let n1 = self.b.ins().iadd_imm_s(n, 1);
        self.b.ins().store(MemFlagsData::trusted(), n1, a, ARR_LEN * 8);
        self.note_reuse_inline();
        self.b.ins().jump(done, &[a.into()]);
        self.b.switch_to_block(done);
        self.b.seal_block(done);
        self.b.block_params(done)[0]
    }

    /// `xs.push({ ... })` of a record of numbers whose field values are `vals` (in layout order)
    /// on owned array `a`: an inline array held alone with room gets the fields written in
    /// place; any other array gets the record made and pushed as `arr_push` does.
    pub(crate) fn arr_push_fields(&mut self, a: Value, layout: &[(String, NTy)], vals: &[Value]) -> Value {
        let n = self.arr_len(a);
        let cap = self.load(a, ARR_CAP);
        let room = self.b.ins().icmp(IntCC::UnsignedLessThan, n, cap);
        let unique = self.unique_inline(a);
        let inl = self.arr_inline(a);
        // the array holds records of this very shape (its `shape` word, after `cap`)
        let sh = self.load(a, ARR_CAP + 1);
        let names: Vec<&str> = layout.iter().map(|(n, _)| n.as_str()).collect();
        let same = self.b.ins().icmp_imm_s(IntCC::Equal, sh, shape(&names));
        let fast = self.b.ins().band(room, unique);
        let fast = self.b.ins().band(fast, inl);
        let fast = self.b.ins().band(fast, same);
        let (fb, sb, done) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
        self.b.append_block_param(done, I64);
        self.b.ins().brif(fast, fb, &[], sb, &[]);
        self.b.switch_to_block(sb);
        self.b.seal_block(sb);
        let rec = self.alloc_rec(layout, vals);
        let et = NTy::Rec(Rc::new(layout.to_vec()));
        let r = self.arr_push(a, rec, &et);
        self.b.ins().jump(done, &[r.into()]);
        self.b.switch_to_block(fb);
        self.b.seal_block(fb);
        let data = self.load(a, ARR_PTR);
        let off = self.b.ins().imul_imm_s(n, layout.len() as i64 * 8);
        let at = self.b.ins().iadd(data, off);
        for (k, v) in vals.iter().enumerate() {
            self.b.ins().store(MemFlagsData::trusted(), *v, at, k as i32 * 8);
        }
        let n1 = self.b.ins().iadd_imm_s(n, 1);
        self.b.ins().store(MemFlagsData::trusted(), n1, a, ARR_LEN * 8);
        self.note_reuse_inline();
        self.b.ins().jump(done, &[a.into()]);
        self.b.switch_to_block(done);
        self.b.seal_block(done);
        self.b.block_params(done)[0]
    }

    /// The array behind `xs[i]` when its `undefined` case can be a bounds check: `x` is
    /// `Index(xs, i)` of an array.
    pub(crate) fn index_parts<'e>(&self, x: &'e Expr) -> Option<(&'e Expr, &'e Expr)> {
        let ExprKind::Index(a, i) = &x.kind else { return None };
        let at = self.ty_of(a).ok()?;
        let et = match self.res(&at) {
            NTy::Arr(et) => et,
            NTy::Typed(k) => Rc::new(if k.is_float() { NTy::Float } else { NTy::Int }),
            _ => return None,
        };
        // the read is `Option<element>` (an element that is itself optional stays a record)
        let opt = self.g.opt_nty((*et).clone(), false);
        let flat = !matches!(self.res(&et), NTy::Union(_));
        (flat && self.ty_of(x).ok().is_some_and(|t| self.res(&t) == opt)).then_some((&**a, &**i))
    }
}
