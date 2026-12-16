use super::*;

pub(crate) mod matmul;

// ---------- typed arrays (TS `Int32Array`, `Float64Array` …) ----------
//
// A typed array is a `TaObj`: words `[tag, kind, ptr, len, words]`. `ptr` and `len` (elements)
// sit where an array's do, so compiled code reads the length and elements inline (one load of
// the element's width; see the compiler's `native/func/arrays.rs`). The elements are packed
// little-endian in a `Vec<u64>` (8-byte aligned for `Float64Array`, and for C, which gets
// `ptr` as `const double*` …). The length never changes. Every conversion is the one the
// ECMAScript specification gives (ToInt32, ToUint8Clamp, Math.fround …), so a value stored
// reads back as in Node. Bulk work (copies, fills, `simd.*`) is plain loops over slices that
// the Rust compiler vectorizes.

/// The kinds, in the compiler's `TaKind::ALL` order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    I8,
    U8,
    U8C,
    I16,
    U16,
    I32,
    U32,
    F32,
    F64,
}

impl Kind {
    pub(crate) fn of(code: i64) -> Kind {
        [Kind::I8, Kind::U8, Kind::U8C, Kind::I16, Kind::U16, Kind::I32, Kind::U32, Kind::F32, Kind::F64]
            [code.clamp(0, 8) as usize]
    }
    fn size(self) -> usize {
        match self {
            Kind::I8 | Kind::U8 | Kind::U8C => 1,
            Kind::I16 | Kind::U16 => 2,
            Kind::I32 | Kind::U32 | Kind::F32 => 4,
            Kind::F64 => 8,
        }
    }
    pub(crate) fn is_float(self) -> bool {
        matches!(self, Kind::F32 | Kind::F64)
    }
}

/// Tag bit of a detached typed array (`TaObj::detached`).
const DETACHED: i64 = 1 << 57;

#[repr(C)]
pub(crate) struct TaObj {
    tag: i64,
    kind: i64,
    ptr: *mut u8,
    pub(crate) len: usize,
    words: usize,
}

impl TaObj {
    pub(crate) fn new(kind: Kind, len: usize) -> TaObj {
        let n = (len * kind.size()).div_ceil(8);
        let mut v = ManuallyDrop::new(vec![0u64; n]);
        TaObj { tag: T_TA, kind: kind as i64, ptr: v.as_mut_ptr() as *mut u8, len, words: v.capacity() }
    }
    pub(crate) fn kind(&self) -> Kind {
        Kind::of(self.kind)
    }
    fn bytes(&self) -> &[u8] {
        // SAFETY: `ptr` holds `words` u64s, at least `len * size` bytes, all initialized.
        unsafe { std::slice::from_raw_parts(self.ptr, self.len * self.kind().size()) }
    }
    fn bytes_mut(&mut self) -> &mut [u8] {
        // SAFETY: as `bytes`, and `&mut self` is the only access.
        unsafe { std::slice::from_raw_parts_mut(self.ptr, self.len * self.kind().size()) }
    }
    /// Element `i` as a double (every element is one exactly).
    pub(crate) fn get(&self, i: usize) -> f64 {
        let k = self.kind();
        let b = &self.bytes()[i * k.size()..(i + 1) * k.size()];
        match k {
            Kind::I8 => f64::from(b[0] as i8),
            Kind::U8 | Kind::U8C => f64::from(b[0]),
            Kind::I16 => f64::from(i16::from_le_bytes([b[0], b[1]])),
            Kind::U16 => f64::from(u16::from_le_bytes([b[0], b[1]])),
            Kind::I32 => f64::from(i32::from_le_bytes([b[0], b[1], b[2], b[3]])),
            Kind::U32 => f64::from(u32::from_le_bytes([b[0], b[1], b[2], b[3]])),
            Kind::F32 => f64::from(f32::from_le_bytes([b[0], b[1], b[2], b[3]])),
            Kind::F64 => f64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]),
        }
    }
    /// Stores `x` converted as the kind's `[[Set]]` does.
    pub(crate) fn put(&mut self, i: usize, x: f64) {
        let k = self.kind();
        let at = i * k.size();
        let b = &mut self.bytes_mut()[at..at + k.size()];
        match k {
            Kind::I8 | Kind::U8 => b[0] = to_uint(x, 8) as u8,
            Kind::U8C => b[0] = to_uint8_clamp(x),
            Kind::I16 | Kind::U16 => b.copy_from_slice(&(to_uint(x, 16) as u16).to_le_bytes()),
            Kind::I32 | Kind::U32 => b.copy_from_slice(&(to_uint(x, 32) as u32).to_le_bytes()),
            Kind::F32 => b.copy_from_slice(&(x as f32).to_le_bytes()),
            Kind::F64 => b.copy_from_slice(&x.to_le_bytes()),
        }
    }
    /// Element `i` as compiled code holds it: an `int`, or the bits of a `number`.
    fn word(&self, i: usize) -> V {
        let x = self.get(i);
        if self.kind().is_float() {
            x.to_bits() as V
        } else {
            x as V
        }
    }
    /// Check mode: no elements left (reads go out of range) and the tag says freed.
    pub(crate) fn poison(&mut self) {
        // SAFETY: as in `drop`.
        drop(unsafe {
            Vec::from_raw_parts(self.ptr as *mut u64, (self.len * self.kind().size()).div_ceil(8), self.words)
        });
        let mut v = ManuallyDrop::new(Vec::<u64>::new());
        (self.ptr, self.len, self.words) = (v.as_mut_ptr() as *mut u8, 0, 0);
        self.tag = POISON;
    }

    /// Whether its buffer was transferred away (`postMessage(msg, [t.buffer])`): length 0, and
    /// transferring or sending it again is a `DataCloneError`, as in TS.
    pub(crate) fn detached(&self) -> bool {
        self.tag & DETACHED != 0
    }

    /// A detached typed array of `kind` (a new live value).
    pub(crate) fn detached_of(kind: Kind) -> TaObj {
        let mut o = TaObj::new(kind, 0);
        o.tag |= DETACHED;
        o
    }

    /// Moves the elements into a new typed array (counted as live); this one is left detached.
    pub(crate) fn take_buffer(&mut self) -> TaObj {
        live_add(1);
        let out = TaObj { tag: T_TA, kind: self.kind, ptr: self.ptr, len: self.len, words: self.words };
        let mut v = ManuallyDrop::new(Vec::<u64>::new());
        (self.ptr, self.len, self.words) = (v.as_mut_ptr() as *mut u8, 0, 0);
        self.tag |= DETACHED;
        out
    }

    /// The address of the elements (tests: a transfer keeps it).
    pub(crate) fn ptr_addr(&self) -> usize {
        self.ptr as usize
    }

    pub(crate) fn copy(&self) -> TaObj {
        let mut o = TaObj::new(self.kind(), self.len);
        o.bytes_mut().copy_from_slice(self.bytes());
        o
    }
}

impl Clone for TaObj {
    fn clone(&self) -> Self {
        live_add(1);
        self.copy()
    }
}

impl Drop for TaObj {
    fn drop(&mut self) {
        live_add(-1);
        // SAFETY: `ptr` and `words` come from the `Vec<u64>` made in `TaObj::new`.
        drop(unsafe {
            Vec::from_raw_parts(self.ptr as *mut u64, (self.len * self.kind().size()).div_ceil(8), self.words)
        });
        self.words = 0;
    }
}

/// ECMAScript ToUint8/16/32 (and, read back signed, ToInt8/16/32): the integer part modulo
/// 2^bits; NaN and the infinities are 0.
pub(crate) fn to_uint(x: f64, bits: u32) -> u64 {
    if !x.is_finite() {
        return 0;
    }
    let m = (1u64 << bits) as f64;
    // `%` on doubles is exact
    let mut r = x.trunc() % m;
    if r < 0.0 {
        r += m;
    }
    r as u64
}

/// ECMAScript ToUint8Clamp: clamped to 0..=255, halves rounded to even.
pub(crate) fn to_uint8_clamp(x: f64) -> u8 {
    if x.is_nan() || x <= 0.0 {
        return 0;
    }
    if x >= 255.0 {
        return 255;
    }
    // `round_ties_even` is the spec's steps (round to nearest, a half to the even integer)
    x.round_ties_even() as u8
}

pub(crate) fn ta<'a>(p: V) -> &'a TaObj {
    live(p);
    // SAFETY: p is a live typed array.
    unsafe { &*(p as *const TaObj) }
}

fn ta_mut<'a>(p: V) -> &'a mut TaObj {
    live(p);
    // SAFETY: p is a live typed array with a single holder (from `make_mut`).
    unsafe { &mut *(p as *mut TaObj) }
}

pub(crate) fn new_ta(o: TaObj) -> V {
    new_obj(o)
}

/// A number argument: `int` (`is_float` 0) or the bits of a `number`.
fn num(x: V, is_float: i64) -> f64 {
    if is_float == 1 {
        f64::from_bits(x as u64)
    } else {
        x as f64
    }
}

fn range_error(msg: &str) -> ! {
    panic_msg(&format!("RangeError: {msg}"))
}

/// `new K(n)`: `n` zeros. A negative or too large length is a RangeError in TS: the program
/// stops.
#[no_mangle]
pub extern "C" fn marmot_ta_new(kind: i64, n: i64) -> V {
    if !(0..=(1i64 << 32)).contains(&n) {
        range_error(&format!("Invalid typed array length: {n}"));
    }
    new_ta(TaObj::new(Kind::of(kind), n as usize))
}

/// `new K(x)` with a `number` length: ECMAScript ToIndex (the integer part; NaN is 0).
#[no_mangle]
pub extern "C" fn marmot_ta_new_f(kind: i64, bits: i64) -> V {
    let x = f64::from_bits(bits as u64);
    let t = if x.is_nan() { 0.0 } else { x.trunc() };
    if !(0.0..=4294967296.0).contains(&t) {
        range_error(&format!("Invalid typed array length: {}", js_num(x)));
    }
    new_ta(TaObj::new(Kind::of(kind), t as usize))
}

/// `new K(xs)` / `K.from(xs)` of an array of numbers (`is_float` when its elements are
/// `number`s), borrowed.
#[no_mangle]
pub extern "C" fn marmot_ta_from_arr(kind: i64, a: V, is_float: i64) -> V {
    let v = &arr(a).v;
    let mut o = TaObj::new(Kind::of(kind), v.len());
    for (i, x) in v.iter().enumerate() {
        o.put(i, num(*x, is_float));
    }
    new_ta(o)
}

/// `new K(t)` / `K.from(t)` of another typed array (borrowed): each element converted.
#[no_mangle]
pub extern "C" fn marmot_ta_from_ta(kind: i64, t: V) -> V {
    let src = ta(t);
    let k = Kind::of(kind);
    if k == src.kind() {
        return new_ta(src.copy());
    }
    let mut o = TaObj::new(k, src.len);
    for i in 0..src.len {
        o.put(i, src.get(i));
    }
    new_ta(o)
}

/// `t[i]` read as `Option` (not known to be a position).
#[no_mangle]
pub extern "C" fn marmot_ta_at(t: V, i: i64) -> V {
    let o = ta(t);
    if i >= 0 && (i as usize) < o.len {
        some(o.word(i as usize), false)
    } else {
        none()
    }
}

/// `t.at(i)`: negative positions count from the end.
#[no_mangle]
pub extern "C" fn marmot_ta_at_rel(t: V, i: i64) -> V {
    let n = ta(t).len as i64;
    marmot_ta_at(t, if i < 0 { i + n } else { i })
}

/// Element `i`, known to be a position (borrowed array). Out of range: a compiler bug.
#[no_mangle]
pub extern "C" fn marmot_ta_get(t: V, i: i64) -> V {
    let o = ta(t);
    if i < 0 || i as usize >= o.len {
        panic_msg(&format!("position {i} outside a typed array of length {} (compiler bug)", o.len));
    }
    o.word(i as usize)
}

/// The kind's conversion of a double for an integer kind, as compiled code stores it (the low
/// bits are the element).
#[no_mangle]
pub extern "C" fn marmot_ta_conv(kind: i64, bits: i64) -> i64 {
    let x = f64::from_bits(bits as u64);
    match Kind::of(kind) {
        Kind::U8C => i64::from(to_uint8_clamp(x)),
        Kind::I8 | Kind::U8 => to_uint(x, 8) as i64,
        Kind::I16 | Kind::U16 => to_uint(x, 16) as i64,
        _ => to_uint(x, 32) as i64,
    }
}

/// `t[i] = x` on a local (consumes `t`): outside the array nothing happens, as in TS.
#[no_mangle]
pub extern "C" fn marmot_ta_assign(t: V, i: i64, x: V, is_float: i64) -> V {
    if i < 0 || i as usize >= ta(t).len {
        return t;
    }
    let t = make_mut::<TaObj>(t);
    ta_mut(t).put(i as usize, num(x, is_float));
    t
}

#[no_mangle]
pub extern "C" fn marmot_ta_slice(t: V, start: i64, end: i64) -> V {
    let o = ta(t);
    let (from, to) = (relative(start, o.len), relative(end, o.len));
    let mut out = TaObj::new(o.kind(), to.saturating_sub(from));
    let size = o.kind().size();
    if from < to {
        out.bytes_mut().copy_from_slice(&o.bytes()[from * size..to * size]);
    }
    new_ta(out)
}

/// `indexOf` (mode 0, strict equality: NaN is never found), `lastIndexOf` (1), `includes` (2,
/// SameValueZero: NaN is found).
#[no_mangle]
pub extern "C" fn marmot_ta_search(t: V, x: V, is_float: i64, from: i64, mode: i64) -> i64 {
    let o = ta(t);
    let x = num(x, is_float);
    let n = o.len;
    let hit = |i: usize| {
        let y = o.get(i);
        y == x || (mode == 2 && x.is_nan() && y.is_nan())
    };
    if mode == 1 {
        if n == 0 {
            return -1;
        }
        let start = if from < 0 { from + n as i64 } else { from.min(n as i64 - 1) };
        if start < 0 {
            return -1;
        }
        return (0..=start as usize).rev().find(|i| hit(*i)).map_or(-1, |i| i as i64);
    }
    let found = (relative(from, n)..n).find(|i| hit(*i));
    match mode {
        2 => i64::from(found.is_some()),
        _ => found.map_or(-1, |i| i as i64),
    }
}

/// `join(sep)` and `toString()`: each element as JS writes a number.
#[no_mangle]
pub extern "C" fn marmot_ta_join(t: V, sep: V) -> V {
    let o = ta(t);
    let parts: Vec<String> = (0..o.len).map(|i| js_num(o.get(i))).collect();
    new_str(parts.join(s(sep)))
}

/// Numeric order as TS sorts typed arrays: -0 before +0, NaN last.
fn sort_in_place(o: &mut TaObj) {
    let mut xs: Vec<f64> = (0..o.len).map(|i| o.get(i)).collect();
    xs.sort_by(|a, b| match (a.is_nan(), b.is_nan()) {
        (true, true) => std::cmp::Ordering::Equal,
        (true, false) => std::cmp::Ordering::Greater,
        (false, true) => std::cmp::Ordering::Less,
        _ => a.total_cmp(b),
    });
    for (i, x) in xs.into_iter().enumerate() {
        o.put(i, x);
    }
}

#[no_mangle]
pub extern "C" fn marmot_ta_sorted(t: V) -> V {
    let mut o = ta(t).copy();
    sort_in_place(&mut o);
    new_ta(o)
}

/// `t.sort()` on a local (consumes `t`).
#[no_mangle]
pub extern "C" fn marmot_ta_sort(t: V) -> V {
    let t = make_mut::<TaObj>(t);
    sort_in_place(ta_mut(t));
    t
}

fn reverse_in_place(o: &mut TaObj) {
    let size = o.kind().size();
    let b = o.bytes_mut();
    b.reverse();
    // each element's bytes are now backwards too
    for c in b.chunks_exact_mut(size) {
        c.reverse();
    }
}

#[no_mangle]
pub extern "C" fn marmot_ta_reversed(t: V) -> V {
    let mut o = ta(t).copy();
    reverse_in_place(&mut o);
    new_ta(o)
}

#[no_mangle]
pub extern "C" fn marmot_ta_reverse(t: V) -> V {
    let t = make_mut::<TaObj>(t);
    reverse_in_place(ta_mut(t));
    t
}

/// `t.with(i, x)`: a copy with one element changed; `i` outside is a RangeError.
#[no_mangle]
pub extern "C" fn marmot_ta_with(t: V, i: i64, x: V, is_float: i64) -> V {
    let o = ta(t);
    let n = o.len as i64;
    let at = if i < 0 { i + n } else { i };
    if !(0..n).contains(&at) {
        range_error(&format!("Invalid typed array index: with({i}, …) on an array of length {n}"));
    }
    let mut c = o.copy();
    c.put(at as usize, num(x, is_float));
    new_ta(c)
}

/// `t.fill(x, start, end)` on a local (consumes `t`).
#[no_mangle]
pub extern "C" fn marmot_ta_fill(t: V, x: V, is_float: i64, start: i64, end: i64) -> V {
    let n = ta(t).len;
    let (from, to) = (relative(start, n), relative(end, n));
    if from >= to {
        return t;
    }
    let t = make_mut::<TaObj>(t);
    let o = ta_mut(t);
    o.put(from, num(x, is_float));
    // the rest are copies of the first element's bytes
    let size = o.kind().size();
    let b = o.bytes_mut();
    let (first, rest) = b[from * size..to * size].split_at_mut(size);
    for c in rest.chunks_exact_mut(size) {
        c.copy_from_slice(first);
    }
    t
}

/// `t.set(src, offset)` on a local (consumes `t`; borrows `src`): `src` is an array of `int`s
/// (`src_kind` 0), of `number`s (1) or a typed array (2). Not fitting is a RangeError.
#[no_mangle]
pub extern "C" fn marmot_ta_set(t: V, src: V, src_kind: i64, offset: i64) -> V {
    let n = ta(t).len;
    let vals: Vec<f64> = match src_kind {
        2 => {
            let o = ta(src);
            (0..o.len).map(|i| o.get(i)).collect()
        }
        k => arr(src).v.iter().map(|x| num(*x, k)).collect(),
    };
    if offset < 0 || offset as usize + vals.len() > n {
        range_error(&format!(
            "offset is out of bounds: set at offset {offset} of {} values into a length of {n}",
            vals.len()
        ));
    }
    let t = make_mut::<TaObj>(t);
    let o = ta_mut(t);
    for (i, x) in vals.into_iter().enumerate() {
        o.put(offset as usize + i, x);
    }
    t
}

/// `[...t]`: the elements as an array (`int`s, or `number` bits for the float kinds).
#[no_mangle]
pub extern "C" fn marmot_ta_to_array(t: V) -> V {
    let o = ta(t);
    new_arr(0, (0..o.len).map(|i| o.word(i)).collect())
}

// ---------- simd: element-wise work on whole typed arrays (marmot extras) ----------
//
// `simd.add(a, b)` gives what `for (i …) out[i] = a[i] + b[i]` gives with `out` of a's kind:
// each element computed in doubles and stored with the kind's conversion. The loops below run
// over packed slices, which the Rust compiler turns into vector instructions. `sum` and `dot`
// add in 4 interleaved partial sums, combined as ((s0 + s1) + (s2 + s3)): the same order on
// every computer, which can differ from a left-to-right loop in the last bits of a `number`.

fn same_len(a: &TaObj, b: &TaObj, what: &str) {
    if a.len != b.len {
        range_error(&format!("simd.{what}: lengths differ ({} and {})", a.len, b.len));
    }
}

fn f64s(o: &TaObj) -> Option<&[f64]> {
    if o.kind() != Kind::F64 {
        return None;
    }
    // SAFETY: a Float64Array's bytes are `len` 8-byte aligned doubles (the buffer is `u64`s).
    Some(unsafe { std::slice::from_raw_parts(o.ptr as *const f64, o.len) })
}

pub(crate) fn f64s_mut(o: &mut TaObj) -> Option<&mut [f64]> {
    if o.kind() != Kind::F64 {
        return None;
    }
    // SAFETY: as `f64s`, and `&mut` is the only access.
    Some(unsafe { std::slice::from_raw_parts_mut(o.ptr as *mut f64, o.len) })
}

fn i32s(o: &TaObj) -> Option<&[i32]> {
    if o.kind() != Kind::I32 {
        return None;
    }
    // SAFETY: an Int32Array's bytes are `len` 4-byte aligned `i32`s.
    Some(unsafe { std::slice::from_raw_parts(o.ptr as *const i32, o.len) })
}

fn i32s_mut(o: &mut TaObj) -> Option<&mut [i32]> {
    if o.kind() != Kind::I32 {
        return None;
    }
    // SAFETY: as `i32s`, and `&mut` is the only access.
    Some(unsafe { std::slice::from_raw_parts_mut(o.ptr as *mut i32, o.len) })
}

/// op: 0 add, 1 sub, 2 mul, 3 div, 4 min, 5 max (JS `Math.min`/`Math.max`: NaN wins, -0 < +0).
fn apply(op: i64, x: f64, y: f64) -> f64 {
    match op {
        0 => x + y,
        1 => x - y,
        2 => x * y,
        3 => x / y,
        4 => js_min(x, y),
        _ => js_max(x, y),
    }
}

fn js_min(x: f64, y: f64) -> f64 {
    if x.is_nan() || y.is_nan() {
        f64::NAN
    } else if x == y {
        if x.is_sign_negative() {
            x
        } else {
            y
        }
    } else {
        x.min(y)
    }
}

fn js_max(x: f64, y: f64) -> f64 {
    if x.is_nan() || y.is_nan() {
        f64::NAN
    } else if x == y {
        if x.is_sign_positive() {
            x
        } else {
            y
        }
    } else {
        x.max(y)
    }
}

/// `simd.add/sub/mul/div/minimum/maximum(a, b)`: a new typed array of a's kind (both borrowed).
#[no_mangle]
pub extern "C" fn marmot_simd_binary(a: V, b: V, op: i64) -> V {
    let (x, y) = (ta(a), ta(b));
    const NAMES: [&str; 6] = ["add", "sub", "mul", "div", "min", "max"];
    same_len(x, y, NAMES[op.clamp(0, 5) as usize]);
    let mut out = TaObj::new(x.kind(), x.len);
    match (f64s(x), f64s(y), op) {
        (Some(p), Some(q), 0..=3) => {
            let o = f64s_mut(&mut out).unwrap_or_default();
            for ((r, a), b) in o.iter_mut().zip(p).zip(q) {
                *r = apply(op, *a, *b);
            }
        }
        _ => match (i32s(x), i32s(y), op) {
            // exact in doubles, then ToInt32: the wrapping machine operation
            (Some(p), Some(q), 0..=2) => {
                let o = i32s_mut(&mut out).unwrap_or_default();
                for ((r, a), b) in o.iter_mut().zip(p).zip(q) {
                    *r = match op {
                        0 => a.wrapping_add(*b),
                        1 => a.wrapping_sub(*b),
                        // the double product of two i32s can round above 2^53: as TS does
                        _ => to_uint(f64::from(*a) * f64::from(*b), 32) as u32 as i32,
                    };
                }
            }
            _ => {
                for i in 0..x.len {
                    out.put(i, apply(op, x.get(i), y.get(i)));
                }
            }
        },
    }
    new_ta(out)
}

/// `simd.scale(a, k)`: each element times `k` (a number), a new typed array of a's kind.
#[no_mangle]
pub extern "C" fn marmot_simd_scale(a: V, kbits: i64) -> V {
    let x = ta(a);
    let k = f64::from_bits(kbits as u64);
    let mut out = TaObj::new(x.kind(), x.len);
    match f64s(x) {
        Some(p) => {
            let o = f64s_mut(&mut out).unwrap_or_default();
            for (r, a) in o.iter_mut().zip(p) {
                *r = a * k;
            }
        }
        None => {
            for i in 0..x.len {
                out.put(i, x.get(i) * k);
            }
        }
    }
    new_ta(out)
}

/// Four interleaved partial sums of `f(i)`, combined in a fixed order.
fn sum4(n: usize, f: impl Fn(usize) -> f64) -> f64 {
    let mut s = [0.0f64; 4];
    let full = n / 4 * 4;
    let mut i = 0;
    while i < full {
        s[0] += f(i);
        s[1] += f(i + 1);
        s[2] += f(i + 2);
        s[3] += f(i + 3);
        i += 4;
    }
    for (j, k) in (full..n).enumerate() {
        s[j] += f(k);
    }
    (s[0] + s[1]) + (s[2] + s[3])
}

/// `simd.sum(a)`: a `number`.
#[no_mangle]
pub extern "C" fn marmot_simd_sum(a: V) -> i64 {
    let x = ta(a);
    let r = match f64s(x) {
        Some(p) => sum4(p.len(), |i| p[i]),
        None => sum4(x.len, |i| x.get(i)),
    };
    r.to_bits() as i64
}

/// The vector sum of `simd.sumFast`: the widest vector unit of the CPU, four independent
/// accumulators; the order of the additions depends on the vector width.
struct SumFast<'a>(&'a [f64]);

impl pulp::WithSimd for SumFast<'_> {
    type Output = f64;
    #[inline(always)]
    fn with_simd<S: pulp::Simd>(self, simd: S) -> f64 {
        let (head, tail) = S::as_simd_f64s(self.0);
        let z = simd.splat_f64s(0.0);
        let (mut a0, mut a1, mut a2, mut a3) = (z, z, z, z);
        let (groups, rest) = head.as_chunks::<4>();
        for c in groups {
            a0 = simd.add_f64s(a0, c[0]);
            a1 = simd.add_f64s(a1, c[1]);
            a2 = simd.add_f64s(a2, c[2]);
            a3 = simd.add_f64s(a3, c[3]);
        }
        for v in rest {
            a0 = simd.add_f64s(a0, *v);
        }
        let all = simd.add_f64s(simd.add_f64s(a0, a1), simd.add_f64s(a2, a3));
        simd.reduce_sum_f64s(all) + tail.iter().sum::<f64>()
    }
}

/// `simd.sumFast(a)`: the sum with the CPU's vector width (a `number`). Not the order of the TS
/// loop or of `simd.sum`: the last digits can differ between CPUs.
#[no_mangle]
pub extern "C" fn marmot_simd_sum_fast(a: V) -> i64 {
    let x = ta(a);
    let r = match f64s(x) {
        Some(p) => pulp::Arch::new().dispatch(SumFast(p)),
        None => sum4(x.len, |i| x.get(i)),
    };
    r.to_bits() as i64
}

/// `simd.dot(a, b)`: Σ a[i]·b[i], a `number`.
#[no_mangle]
pub extern "C" fn marmot_simd_dot(a: V, b: V) -> i64 {
    let (x, y) = (ta(a), ta(b));
    same_len(x, y, "dot");
    let r = match (f64s(x), f64s(y)) {
        (Some(p), Some(q)) => sum4(p.len(), |i| p[i] * q[i]),
        _ => sum4(x.len, |i| x.get(i) * y.get(i)),
    };
    r.to_bits() as i64
}

/// `simd.minimum(a)` / `simd.maximum(a)` (`max` 1): `Math.min(...a)` — Infinity (-Infinity) when
/// empty, NaN when any is NaN.
#[no_mangle]
pub extern "C" fn marmot_simd_reduce(a: V, max: i64) -> i64 {
    let x = ta(a);
    let mut acc = if max == 1 { f64::NEG_INFINITY } else { f64::INFINITY };
    for i in 0..x.len {
        acc = if max == 1 { js_max(acc, x.get(i)) } else { js_min(acc, x.get(i)) };
    }
    acc.to_bits() as i64
}

/// A new `Uint8Array` holding a copy of `b` (for `fs.readBytes`, `TextEncoder`).
pub(crate) fn u8_array(b: &[u8]) -> V {
    let mut o = TaObj::new(Kind::U8, b.len());
    o.bytes_mut().copy_from_slice(b);
    new_ta(o)
}

/// The bytes of a `Uint8Array` (or any typed array: its raw bytes), borrowed.
pub(crate) fn ta_bytes<'a>(p: V) -> &'a [u8] {
    ta(p).bytes()
}
