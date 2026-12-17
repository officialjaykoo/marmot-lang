//! Typed arrays in native code (`check/typed.rs` has the rules, the runtime's `typed.rs` the
//! object). `length` and element reads and writes are inline: a typed array keeps its element
//! pointer and length where an array does (`arrays.rs`), and an element is one load or store of
//! its width with the kind's conversion (sign or zero extension, `fpromote`/`fdemote`, the
//! wrapping of ToInt32 for an `int`, ToUint8Clamp's clamp). Converting a `number` to an integer
//! kind, and everything else, calls the runtime.

use cranelift_codegen::ir::types::F32;

use super::*;
use crate::ir::TaKind;

/// `#ta.search` modes (the runtime's `marmot_ta_search`).
const SEARCH_INDEX: i64 = 0;
const SEARCH_LAST: i64 = 1;
const SEARCH_INCLUDES: i64 = 2;

impl FnGen<'_, '_, '_> {
    /// The address of element `i` of the elements at `data`.
    fn ta_slot_in(&mut self, data: Value, i: Value, k: TaKind) -> Value {
        let off = match k.size() {
            1 => i,
            n => self.b.ins().ishl_imm_u(i, i64::from(n.trailing_zeros())),
        };
        self.b.ins().iadd(data, off)
    }

    /// Element `i` (inside) as compiled code holds it: an `int`, or a `number`'s bits.
    pub(crate) fn ta_load(&mut self, p: Value, i: Value, k: TaKind) -> Value {
        let data = self.load(p, 2);
        self.ta_load_in(data, i, k)
    }

    /// Element `i` of the elements at `data` (`ta_load`).
    pub(crate) fn ta_load_in(&mut self, data: Value, i: Value, k: TaKind) -> Value {
        let at = self.ta_slot_in(data, i, k);
        let fl = MemFlagsData::trusted();
        match k {
            TaKind::Int8 => self.b.ins().sload8(I64, fl, at, 0),
            TaKind::Uint8 | TaKind::Uint8Clamped => self.b.ins().uload8(I64, fl, at, 0),
            TaKind::Int16 => self.b.ins().sload16(I64, fl, at, 0),
            TaKind::Uint16 => self.b.ins().uload16(I64, fl, at, 0),
            TaKind::Int32 => self.b.ins().sload32(fl, at, 0),
            TaKind::Uint32 => self.b.ins().uload32(fl, at, 0),
            TaKind::Float32 => {
                let x = self.b.ins().load(F32, fl, at, 0);
                let d = self.b.ins().fpromote(F64, x);
                self.float_bits(d)
            }
            TaKind::Float64 => {
                // loaded as a double: arithmetic on it then needs no register move
                let d = self.b.ins().load(F64, fl, at, 0);
                self.float_bits(d)
            }
        }
    }

    /// Element `i` of the array or typed array `xs` (value `p`); `checked`: stops outside
    /// (`#arr.row`), else `i` is known to be a position.
    pub(crate) fn elem_load(&mut self, xs: &Expr, p: Value, i: Value, checked: bool) -> R<Value> {
        let k = match self.res(&self.ty_of(xs)?) {
            NTy::Typed(k) => k,
            other => {
                let et = match other {
                    NTy::Arr(et) => (*et).clone(),
                    _ => NTy::Int,
                };
                return Ok(if checked {
                    self.arr_load_checked(p, i, "marmot_arr_row", &et)
                } else {
                    self.arr_load(p, i, &et)
                });
            }
        };
        if !checked {
            return Ok(self.ta_load(p, i, k));
        }
        let inside = self.arr_in_range(p, i);
        let (fb, sb, done) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
        self.b.append_block_param(done, I64);
        self.b.ins().brif(inside, fb, &[], sb, &[]);
        self.b.set_cold_block(sb);
        self.b.switch_to_block(sb);
        self.b.seal_block(sb);
        let r = self.rt("marmot_ta_get", &[p, i]);
        self.b.ins().jump(done, &[r.into()]);
        self.b.switch_to_block(fb);
        self.b.seal_block(fb);
        let v = self.ta_load(p, i, k);
        self.b.ins().jump(done, &[v.into()]);
        self.b.switch_to_block(done);
        self.b.seal_block(done);
        Ok(self.b.block_params(done)[0])
    }

    /// Stores number `x` (`int` when `!is_float`, else a `number`'s bits) as the kind's
    /// `[[Set]]` converts it, at element `i` (inside) of a typed array held alone.
    fn ta_store(&mut self, p: Value, i: Value, x: Value, is_float: bool, k: TaKind) {
        let data = self.load(p, 2);
        self.ta_store_in(data, i, x, is_float, k);
    }

    /// `ta_store` into the elements at `data`.
    fn ta_store_in(&mut self, data: Value, i: Value, x: Value, is_float: bool, k: TaKind) {
        let at = self.ta_slot_in(data, i, k);
        let fl = MemFlagsData::trusted();
        match k {
            TaKind::Float64 => {
                let v =
                    if is_float { self.unbitcast(x, F64).unwrap_or(x) } else { self.b.ins().fcvt_from_sint(F64, x) };
                self.b.ins().store(fl, v, at, 0);
            }
            TaKind::Float32 => {
                // an `int` is an exact double; Math.fround rounds the double
                let d = if is_float { self.as_float(x) } else { self.b.ins().fcvt_from_sint(F64, x) };
                let f = self.b.ins().fdemote(F32, d);
                self.b.ins().store(fl, f, at, 0);
            }
            _ => {
                let v = if is_float {
                    let code = self.b.ins().iconst(I64, k.code());
                    self.rt("marmot_ta_conv", &[code, x])
                } else if k == TaKind::Uint8Clamped {
                    let (lo, hi) = (self.b.ins().iconst(I64, 0), self.b.ins().iconst(I64, 255));
                    let v = self.b.ins().smax(x, lo);
                    self.b.ins().smin(v, hi)
                } else {
                    // ToInt8/16/32 of an integer: its low bits
                    x
                };
                match k.size() {
                    1 => self.b.ins().istore8(fl, v, at, 0),
                    2 => self.b.ins().istore16(fl, v, at, 0),
                    _ => self.b.ins().istore32(fl, v, at, 0),
                };
            }
        }
    }

    /// `t[i] = x` on an owned typed array `t` (consumed): stored in place when `t` is unique and
    /// `i` inside; else the runtime (copies a shared array; outside, nothing happens).
    /// `inside`: `i` is known to be a position.
    pub(crate) fn ta_assign(&mut self, t: Value, i: Value, x: Value, is_float: bool, k: TaKind, inside: bool) -> Value {
        let inside = if inside { self.b.ins().iconst(I8, 1) } else { self.arr_in_range(t, i) };
        let unique = self.unique_inline(t);
        let fast = self.b.ins().band(inside, unique);
        let (fb, sb, done) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
        self.b.append_block_param(done, I64);
        self.b.ins().brif(fast, fb, &[], sb, &[]);
        self.b.switch_to_block(sb);
        self.b.seal_block(sb);
        let fv = self.b.ins().iconst(I64, i64::from(is_float));
        let r = self.rt("marmot_ta_assign", &[t, i, x, fv]);
        self.b.ins().jump(done, &[r.into()]);
        self.b.switch_to_block(fb);
        self.b.seal_block(fb);
        self.ta_store(t, i, x, is_float, k);
        self.b.ins().jump(done, &[t.into()]);
        self.b.switch_to_block(done);
        self.b.seal_block(done);
        self.b.block_params(done)[0]
    }

    fn is_float_expr(&self, x: &Expr) -> R<bool> {
        Ok(self.res(&self.ty_of(x)?) == NTy::Float)
    }

    fn kind_of(&self, x: &Expr) -> R<TaKind> {
        match self.res(&self.ty_of(x)?) {
            NTy::Typed(k) => Ok(k),
            _ => Err(self.err(x.span, "this typed array")),
        }
    }

    /// A method of a typed array (`t.at(i)`, `t.slice(a, b)` …).
    pub(crate) fn typed_method(&mut self, e: &Expr, recv: &Expr, name: &str, args: &[Expr]) -> R<(Value, NTy)> {
        let t = self.ty_of(e)?;
        let (p, _, owned) = self.borrow(recv)?;
        let mut vals = vec![p];
        for a in args {
            vals.push(self.expr(a)?.0);
        }
        let c = |f: &mut Self, v: i64| f.b.ins().iconst(I64, v);
        let r = match name {
            "at" => self.rt("marmot_ta_at_rel", &vals),
            "indexOf" | "lastIndexOf" | "includes" => {
                let fl = c(self, i64::from(self.is_float_expr(&args[0])?));
                vals.insert(2, fl);
                if vals.len() == 3 {
                    let from = if name == "lastIndexOf" { i64::MAX } else { 0 };
                    vals.push(c(self, from));
                }
                let mode = match name {
                    "indexOf" => SEARCH_INDEX,
                    "lastIndexOf" => SEARCH_LAST,
                    _ => SEARCH_INCLUDES,
                };
                vals.push(c(self, mode));
                self.rt("marmot_ta_search", &vals)
            }
            "join" | "toString" => {
                if vals.len() == 1 {
                    let comma = self.str_lit(",");
                    vals.push(comma);
                }
                self.rt("marmot_ta_join", &vals)
            }
            "slice" => {
                while vals.len() < 3 {
                    let d = if vals.len() == 1 { 0 } else { i64::MAX };
                    vals.push(c(self, d));
                }
                self.rt("marmot_ta_slice", &vals)
            }
            "toSorted" => self.rt("marmot_ta_sorted", &vals),
            "toReversed" => self.rt("marmot_ta_reversed", &vals),
            "with" => {
                let fl = c(self, i64::from(self.is_float_expr(&args[1])?));
                vals.push(fl);
                self.rt("marmot_ta_with", &vals)
            }
            _ => return Err(self.err(e.span, &format!("the typed array method `.{name}`"))),
        };
        self.release(p, owned);
        Ok((r, t))
    }

    /// `#ta.*` and `simd.*` standard calls; `None` for any other name.
    pub(crate) fn typed_std_call(&mut self, e: &Expr, name: &str, args: &[Expr]) -> Option<R<(Value, NTy)>> {
        if !(name.starts_with("#ta.") || name.starts_with("simd.")) {
            return None;
        }
        Some(self.typed_std_inner(e, name, args))
    }

    fn typed_std_inner(&mut self, e: &Expr, name: &str, args: &[Expr]) -> R<(Value, NTy)> {
        let t = self.ty_of(e)?;
        let kind = |f: &mut Self| -> R<Value> {
            match f.res(&t) {
                NTy::Typed(k) => Ok(f.b.ins().iconst(I64, k.code())),
                _ => Err(f.err(e.span, "this typed array")),
            }
        };
        let c = |f: &mut Self, v: i64| f.b.ins().iconst(I64, v);
        let r = match (name, args) {
            ("#ta.zeros" | "#ta.zerosF", [n]) => {
                let k = kind(self)?;
                let n = self.expr(n)?.0;
                self.rt(if name == "#ta.zeros" { "marmot_ta_new" } else { "marmot_ta_new_f" }, &[k, n])
            }
            ("#ta.fromArr", [xs]) => {
                let k = kind(self)?;
                let fl = match self.res(&self.ty_of(xs)?) {
                    NTy::Arr(el) => i64::from(self.res(&el) == NTy::Float),
                    _ => 0,
                };
                let fl = c(self, fl);
                let (p, _, owned) = self.borrow(xs)?;
                let r = self.rt("marmot_ta_from_arr", &[k, p, fl]);
                self.release(p, owned);
                r
            }
            ("#ta.fromTa", [src]) => {
                let k = kind(self)?;
                let (p, _, owned) = self.borrow(src)?;
                let r = self.rt("marmot_ta_from_ta", &[k, p]);
                self.release(p, owned);
                r
            }
            ("#ta.assign", [ta, i, x]) => {
                let k = self.kind_of(ta)?;
                let fl = self.is_float_expr(x)?;
                let at = self.known_at(ta, i);
                let vals = self.owned_args(&[ta, i, x])?;
                match at {
                    Some(Some(h)) => {
                        self.took_array(ta)?;
                        self.ta_store_in(h.data, vals[1], vals[2], fl, k);
                        vals[0]
                    }
                    a => self.ta_assign(vals[0], vals[1], vals[2], fl, k, a.is_some()),
                }
            }
            ("#ta.fill", [ta, x, rest @ ..]) => {
                let fl = self.is_float_expr(x)?;
                let refs: Vec<&Expr> = std::iter::once(ta).chain(std::iter::once(x)).chain(rest.iter()).collect();
                let mut vals = self.owned_args(&refs)?;
                let flv = c(self, i64::from(fl));
                vals.insert(2, flv);
                while vals.len() < 5 {
                    let d = if vals.len() == 3 { 0 } else { i64::MAX };
                    vals.push(c(self, d));
                }
                self.rt("marmot_ta_fill", &vals)
            }
            ("#ta.set", [ta, src, rest @ ..]) => {
                let src_kind = match self.res(&self.ty_of(src)?) {
                    NTy::Typed(_) => 2,
                    NTy::Arr(el) => i64::from(self.res(&el) == NTy::Float),
                    _ => return Err(self.err(src.span, "this typed array source")),
                };
                let tv = self.owned_args(&[ta])?[0];
                let (sp, _, owned) = self.borrow(src)?;
                let off = match rest.first() {
                    Some(o) => self.expr(o)?.0,
                    None => c(self, 0),
                };
                let sk = c(self, src_kind);
                let r = self.rt("marmot_ta_set", &[tv, sp, sk, off]);
                self.release(sp, owned);
                r
            }
            ("#ta.sort" | "#ta.reverse", [ta]) => {
                let tv = self.owned_args(&[ta])?[0];
                self.rt(if name == "#ta.sort" { "marmot_ta_sort" } else { "marmot_ta_reverse" }, &[tv])
            }
            ("#ta.toArray", [ta]) => self.rt_borrowed("marmot_ta_to_array", &[ta])?,
            ("simd.add" | "simd.sub" | "simd.mul" | "simd.div" | "simd.minimum" | "simd.maximum", [a, b]) => {
                let op = ["add", "sub", "mul", "div", "minimum", "maximum"]
                    .iter()
                    .position(|o| name.strip_prefix("simd.") == Some(*o))
                    .unwrap_or(0);
                let opv = c(self, op as i64);
                self.rt_borrowed_with("marmot_simd_binary", &[a, b], &[opv])?
            }
            ("simd.matmul" | "simd.matmulFast", [a, b, m, k, n]) => {
                let dims = [self.expr(m)?.0, self.expr(k)?.0, self.expr(n)?.0];
                // `matmulFast` is the `tensor` package's native function (the `gemm` crate)
                let symbol = if name == "simd.matmulFast" { "marmot_simd_matmul_fast" } else { "marmot_simd_matmul" };
                self.rt_borrowed_with(symbol, &[a, b], &[dims[0], dims[1], dims[2]])?
            }
            ("simd.scale", [a, k]) => self.rt_borrowed("marmot_simd_scale", &[a, k])?,
            ("simd.sum", [a]) => self.rt_borrowed("marmot_simd_sum", &[a])?,
            ("simd.sumFast", [a]) => self.rt_borrowed("marmot_simd_sum_fast", &[a])?,
            ("simd.dot", [a, b]) => self.rt_borrowed("marmot_simd_dot", &[a, b])?,
            ("simd.amin" | "simd.amax", [a]) => {
                let m = c(self, i64::from(name == "simd.amax"));
                self.rt_borrowed_with("marmot_simd_reduce", &[a], &[m])?
            }
            _ => return Err(self.err(e.span, &format!("the standard function `{name}`"))),
        };
        Ok((r, t))
    }
}
