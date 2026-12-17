//! `BitSet` in native code (`check/bits.rs` has the rules, the runtime's `bits.rs` the object).
//! `length`, `get` and `set` are inline: the object keeps its word pointer and bit count where
//! an array keeps its element pointer and length, so a read is one bounds compare, one load and
//! a shift, and a write on a set held alone is a load, an or/and-not and a store. A position
//! outside, a shared set (copied first) and `countOnes` call the runtime.

use super::*;

impl FnGen<'_, '_, '_> {
    /// The address of the word of bit `i` in the words at `data`.
    fn bit_word_in(&mut self, data: Value, i: Value) -> Value {
        let w = self.b.ins().ushr_imm_u(i, 6);
        let off = self.b.ins().ishl_imm_u(w, 3);
        self.b.ins().iadd(data, off)
    }

    /// Bit `i` (inside) of the words at `data`.
    pub(crate) fn bit_read_in(&mut self, data: Value, i: Value) -> Value {
        let at = self.bit_word_in(data, i);
        let word = self.b.ins().load(I64, MemFlagsData::trusted(), at, 0);
        let sh = self.b.ins().ushr(word, i);
        self.b.ins().band_imm_s(sh, 1)
    }

    /// Writes bit `i` (inside) of the words at `data`: `v`, or the literal `known`.
    fn bit_write_in(&mut self, data: Value, i: Value, v: Value, known: Option<bool>) {
        let at = self.bit_word_in(data, i);
        let fl = MemFlagsData::trusted();
        let word = self.b.ins().load(I64, fl, at, 0);
        let one = self.b.ins().iconst(I64, 1);
        let mask = self.b.ins().ishl(one, i);
        // a literal `true` or `false` needs only one of the two updates
        let new = match known {
            Some(true) => self.b.ins().bor(word, mask),
            Some(false) => self.b.ins().band_not(word, mask),
            None => {
                let set = self.b.ins().bor(word, mask);
                let clear = self.b.ins().band_not(word, mask);
                self.b.ins().select(v, set, clear)
            }
        };
        self.b.ins().store(fl, new, at, 0);
    }

    /// Bit `i` (0 or 1) of `p`; outside the set the runtime stops the program.
    pub(crate) fn bit_get(&mut self, p: Value, i: Value, known: bool) -> Value {
        if known {
            let data = self.load(p, 2);
            return self.bit_read_in(data, i);
        }
        let inside = self.arr_in_range(p, i);
        let (fb, sb, done) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
        self.b.append_block_param(done, I64);
        self.b.ins().brif(inside, fb, &[], sb, &[]);
        self.b.set_cold_block(sb);
        self.b.switch_to_block(sb);
        self.b.seal_block(sb);
        let r = self.rt("marmot_bit_get", &[p, i]);
        self.b.ins().jump(done, &[r.into()]);
        self.b.switch_to_block(fb);
        self.b.seal_block(fb);
        let data = self.load(p, 2);
        let bit = self.bit_read_in(data, i);
        self.b.ins().jump(done, &[bit.into()]);
        self.b.switch_to_block(done);
        self.b.seal_block(done);
        self.b.block_params(done)[0]
    }

    /// `bs.set(i, v)` on an owned set (consumed): in place when it is held alone and `i` is
    /// inside, else the runtime (copies a shared set; outside it stops the program).
    /// `inside`: `i` is known to be a position.
    fn bit_set(&mut self, p: Value, i: Value, v: Value, known: Option<bool>, inside: bool) -> Value {
        let inside = if inside { self.b.ins().iconst(I8, 1) } else { self.arr_in_range(p, i) };
        let unique = self.unique_inline(p);
        let fast = self.b.ins().band(inside, unique);
        let (fb, sb, done) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
        self.b.append_block_param(done, I64);
        self.b.ins().brif(fast, fb, &[], sb, &[]);
        self.b.set_cold_block(sb);
        self.b.switch_to_block(sb);
        self.b.seal_block(sb);
        let r = self.rt("marmot_bit_set", &[p, i, v]);
        self.b.ins().jump(done, &[r.into()]);
        self.b.switch_to_block(fb);
        self.b.seal_block(fb);
        let data = self.load(p, 2);
        self.bit_write_in(data, i, v, known);
        self.b.ins().jump(done, &[p.into()]);
        self.b.switch_to_block(done);
        self.b.seal_block(done);
        self.b.block_params(done)[0]
    }

    /// `bs.get(i)` and `bs.countOnes()`.
    pub(crate) fn bit_method(&mut self, e: &Expr, recv: &Expr, name: &str, args: &[Expr]) -> R<(Value, NTy)> {
        let t = self.ty_of(e)?;
        let r = match (name, args) {
            ("get", [ie]) => {
                let known = self.known_at(recv, ie);
                let (p, _, owned) = self.borrow(recv)?;
                let i = self.expr(ie)?.0;
                let r = match known {
                    Some(Some(h)) => self.bit_read_in(h.data, i),
                    k => self.bit_get(p, i, k.is_some()),
                };
                self.release(p, owned);
                r
            }
            ("clone", []) => self.rt_borrowed("marmot_bit_clone", &[recv])?,
            ("countOnes", []) => self.rt_borrowed("marmot_bit_count", &[recv])?,
            _ => return Err(self.err(e.span, &format!("the BitSet method `.{name}`"))),
        };
        Ok((r, t))
    }

    /// `#bits.new` and `#bits.set`; `None` for any other name.
    pub(crate) fn bit_std_call(&mut self, e: &Expr, name: &str, args: &[Expr]) -> Option<R<(Value, NTy)>> {
        if !name.starts_with("#bits.") {
            return None;
        }
        Some(self.bit_std_inner(e, name, args))
    }

    fn bit_std_inner(&mut self, e: &Expr, name: &str, args: &[Expr]) -> R<(Value, NTy)> {
        let t = self.ty_of(e)?;
        let r = match (name, args) {
            ("#bits.new", [n, init]) => {
                let n = self.expr(n)?.0;
                let init = self.expr(init)?.0;
                self.rt("marmot_bit_new", &[n, init])
            }
            ("#bits.set", [bs, i, v]) => {
                let at = self.known_at(bs, i);
                let vals = self.owned_args(&[bs, i, v])?;
                let known = match &v.kind {
                    ExprKind::Bool(b) => Some(*b),
                    _ => None,
                };
                match at {
                    Some(Some(h)) => {
                        self.took_array(bs)?;
                        self.bit_write_in(h.data, vals[1], vals[2], known);
                        vals[0]
                    }
                    k => self.bit_set(vals[0], vals[1], vals[2], known, k.is_some()),
                }
            }
            _ => return Err(self.err(e.span, &format!("the standard function `{name}`"))),
        };
        Ok((r, t))
    }
}
