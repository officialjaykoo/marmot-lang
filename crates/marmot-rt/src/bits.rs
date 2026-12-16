use super::*;

// ---------- `BitSet` (marmot extra) ----------
//
// A bit set is a `BitObj`: words `[tag, 0, ptr, len, words]`. `ptr` and `len` (bits) sit where
// a typed array's do, so compiled code reads `length` inline and tests or sets a bit with a load
// (or a load and a store) of one u64. The bits are packed in `u64` words, bit `i` in word
// `i / 64` at position `i % 64`; the bits at and after `len` in the last word are always 0 (so
// `countOnes` is a plain popcount). The length never changes.

#[repr(C)]
pub(crate) struct BitObj {
    tag: i64,
    pad: i64,
    ptr: *mut u64,
    len: usize,
    words: usize,
}

impl BitObj {
    fn new(len: usize, value: bool) -> BitObj {
        let n = len.div_ceil(64);
        // an all-zero set is a zeroed allocation (the system hands out zero pages lazily)
        let mut v = ManuallyDrop::new(if value { vec![u64::MAX; n] } else { vec![0u64; n] });
        if value && len & 63 != 0 {
            v[n - 1] = (1u64 << (len & 63)) - 1;
        }
        BitObj { tag: T_BIT, pad: 0, ptr: v.as_mut_ptr(), len, words: v.capacity() }
    }
    fn bits(&self) -> &[u64] {
        // SAFETY: `ptr` holds at least `len.div_ceil(64)` initialized u64s.
        unsafe { std::slice::from_raw_parts(self.ptr, self.len.div_ceil(64)) }
    }
    fn bits_mut(&mut self) -> &mut [u64] {
        // SAFETY: as `bits`, and `&mut self` is the only access.
        unsafe { std::slice::from_raw_parts_mut(self.ptr, self.len.div_ceil(64)) }
    }
    /// Check mode: no bits left (reads go out of range) and the tag says freed.
    pub(crate) fn poison(&mut self) {
        // SAFETY: as in `drop`.
        drop(unsafe { Vec::from_raw_parts(self.ptr, self.len.div_ceil(64), self.words) });
        let mut v = ManuallyDrop::new(Vec::<u64>::new());
        (self.ptr, self.len, self.words) = (v.as_mut_ptr(), 0, 0);
        self.tag = POISON;
    }
}

impl BitObj {
    fn copy(&self) -> BitObj {
        let mut v = ManuallyDrop::new(self.bits().to_vec());
        BitObj { tag: T_BIT, pad: 0, ptr: v.as_mut_ptr(), len: self.len, words: v.capacity() }
    }
}

impl Clone for BitObj {
    fn clone(&self) -> Self {
        live_add(1);
        self.copy()
    }
}

impl Drop for BitObj {
    fn drop(&mut self) {
        live_add(-1);
        // SAFETY: `ptr` and `words` come from the `Vec<u64>` made in `BitObj::new` or `clone`.
        drop(unsafe { Vec::from_raw_parts(self.ptr, self.len.div_ceil(64), self.words) });
        self.words = 0;
    }
}

pub(crate) fn bit<'a>(p: V) -> &'a BitObj {
    live(p);
    // SAFETY: p is a live bit set.
    unsafe { &*(p as *const BitObj) }
}

fn bit_mut<'a>(p: V) -> &'a mut BitObj {
    live(p);
    // SAFETY: p is a live bit set with a single holder (from `make_mut`).
    unsafe { &mut *(p as *mut BitObj) }
}

fn outside(i: i64, len: usize) -> ! {
    panic_msg(&format!("RangeError: BitSet position {i} outside 0..{len}"))
}

/// `new BitSet(n, initial)`. A negative or too large length stops the program, as a typed array's.
#[no_mangle]
pub extern "C" fn marmot_bit_new(n: i64, value: i64) -> V {
    if !(0..=(1i64 << 40)).contains(&n) {
        panic_msg(&format!("RangeError: Invalid BitSet length: {n}"));
    }
    new_obj(BitObj::new(n as usize, value != 0))
}

/// `bs.get(i)` (borrowed). Compiled code tests the bit itself when `i` is inside; this runs
/// when it is not.
#[no_mangle]
pub extern "C" fn marmot_bit_get(b: V, i: i64) -> i64 {
    let o = bit(b);
    if i < 0 || i as usize >= o.len {
        outside(i, o.len);
    }
    ((o.bits()[i as usize / 64] >> (i as usize % 64)) & 1) as i64
}

/// `bs.set(i, v)` on a local (consumes `b`). Compiled code stores the bit itself when `b` is
/// the only holder and `i` inside; this runs for a shared set (copied) or `i` outside (stops).
#[no_mangle]
pub extern "C" fn marmot_bit_set(b: V, i: i64, value: i64) -> V {
    let len = bit(b).len;
    if i < 0 || i as usize >= len {
        outside(i, len);
    }
    let b = make_mut::<BitObj>(b);
    let w = &mut bit_mut(b).bits_mut()[i as usize / 64];
    let m = 1u64 << (i as usize % 64);
    if value != 0 {
        *w |= m;
    } else {
        *w &= !m;
    }
    b
}

/// `bs.countOnes()` (borrowed).
#[no_mangle]
pub extern "C" fn marmot_bit_count(b: V) -> i64 {
    bit(b).bits().iter().map(|w| i64::from(w.count_ones())).sum()
}

/// `bs.clone()` (borrowed): a copy that shares nothing.
#[no_mangle]
pub extern "C" fn marmot_bit_clone(b: V) -> V {
    new_obj(bit(b).copy())
}
