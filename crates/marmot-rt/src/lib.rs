//! MarmotLang native runtime: a static library linked into every `marmot build --target native`
//! program, a thin layer over the Rust standard library (and `serde_json` for parsing JSON).
//!
//! Every heap value is an `Rc` (`Rc::into_raw` pointer) whose first word is its tag: 0 record
//! (`Rc<[i64]>`: `[0 | n << 8, heap-field mask, shape, fields...]`, laid out by the compiler;
//! past 64 fields the mask word is 0 and the mask follows the fields, one word per 64 fields),
//! 1 string, 2 array, 3 Map, 4 decimal. String literals are immortal (one reference is never
//! released). Unless a function says it consumes an argument, it borrows its arguments and
//! returns a new reference; consuming functions update in place through `Rc::make_mut` when
//! they hold the only reference.
#![allow(dead_code, clippy::missing_safety_doc)]

use std::collections::HashMap;
use std::io::Write;
use std::mem::ManuallyDrop;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};

type V = i64;

const T_REC: i64 = 0;
const T_STR: i64 = 1;
const T_ARR: i64 = 2;
const T_MAP: i64 = 3;
const T_DEC: i64 = 4;
const REC_HEADER: usize = 3;
/// Tag bit of an immortal value (string literals): `dup` and `drop` leave it alone.
const IMMORTAL: i64 = 1 << 16;
/// `float` values that convert to `int` exactly: [-2^63, 2^63).
const INT_LIMIT: f64 = 9_223_372_036_854_775_808.0;
/// First word of a value freed in check mode (`MARMOT_RC_CHECK=1`); no live value has this tag.
const POISON: i64 = 0xad;
/// A value that is always freed: the heap fields of a freed record point here.
static POISONED: i64 = POISON;

static LIVE: AtomicI64 = AtomicI64::new(0);
static REUSED: AtomicI64 = AtomicI64::new(0);
thread_local! {
    /// Values made minus values freed on this thread (each thread has its own heap): a request
    /// or a worker message must leave it as it found it.
    static HERE_LIVE: std::cell::Cell<i64> = const { std::cell::Cell::new(0) };
}

fn live_add(n: i64) {
    LIVE.fetch_add(n, Ordering::Relaxed);
    HERE_LIVE.with(|c| c.set(c.get() + n));
}

fn here_live() -> i64 {
    HERE_LIVE.with(std::cell::Cell::get)
}

/// With `MARMOT_LEAK_CHECK`, reports on stderr when the values made while doing `what` (a request,
/// a worker message) on this thread were not all freed (`before` from `here_live`).
fn leak_check(before: i64, what: &str) {
    let left = here_live() - before;
    if left != 0 && std::env::var_os("MARMOT_LEAK_CHECK").is_some() {
        eprintln!("marmot: {what} left {left} values alive");
    }
}

/// `MARMOT_RC_CHECK=1`: freed values keep their memory, poisoned, and any later use stops.
static RC_CHECK: AtomicBool = AtomicBool::new(false);

#[cfg(not(test))]
extern "C" {
    fn marmot_main(argc: i64, argv: i64) -> i64;
}

#[repr(C)]
struct StrObj {
    tag: i64,
    s: String,
    /// Index cache for UTF-16 positions: `None` inside means the text is ASCII (positions are
    /// byte offsets); `Some(units)` holds its UTF-16 units. Filled on first use, cleared when
    /// the builder appends.
    view: std::cell::OnceCell<Option<Box<[u16]>>>,
}

#[repr(C)]
struct ArrObj {
    tag: i64,
    /// 1 when elements are heap values.
    heap: i64,
    v: Vec<V>,
}

#[repr(C)]
struct MapObj {
    tag: i64,
    /// 1 when keys are strings, 2 when they are doubles (stored as their bits after `num_key`),
    /// else raw ints.
    skeys: i64,
    /// 1 when values are heap values.
    heap: i64,
    keys: Vec<V>,
    vals: Vec<V>,
    ints: HashMap<i64, usize>,
    strs: HashMap<String, usize>,
}

#[repr(C)]
struct DecObj {
    tag: i64,
    units: i128,
    scale: i64,
}

// Copies made by `Rc::make_mut` own new references to their elements; every object freed
// leaves the live count.
impl Clone for StrObj {
    fn clone(&self) -> Self {
        live_add(1);
        StrObj { tag: T_STR, s: self.s.clone(), view: Default::default() }
    }
}

impl Clone for ArrObj {
    fn clone(&self) -> Self {
        live_add(1);
        let v = self.v.iter().map(|x| dup_if(self.heap == 1, *x)).collect();
        ArrObj { tag: T_ARR, heap: self.heap, v }
    }
}

impl Clone for MapObj {
    fn clone(&self) -> Self {
        live_add(1);
        MapObj {
            tag: T_MAP,
            skeys: self.skeys,
            heap: self.heap,
            keys: self.keys.iter().map(|k| dup_if(self.skeys == 1, *k)).collect(),
            vals: self.vals.iter().map(|v| dup_if(self.heap == 1, *v)).collect(),
            ints: self.ints.clone(),
            strs: self.strs.clone(),
        }
    }
}

impl Drop for StrObj {
    fn drop(&mut self) {
        live_add(-1);
    }
}

impl Drop for DecObj {
    fn drop(&mut self) {
        live_add(-1);
    }
}

impl Drop for ArrObj {
    fn drop(&mut self) {
        live_add(-1);
        if self.heap == 1 {
            self.v.iter().for_each(|x| marmot_drop(*x));
        }
    }
}

impl Drop for MapObj {
    fn drop(&mut self) {
        live_add(-1);
        if self.skeys == 1 {
            self.keys.iter().for_each(|x| marmot_drop(*x));
        }
        if self.heap == 1 {
            self.vals.iter().for_each(|x| marmot_drop(*x));
        }
    }
}

// ---------- memory ----------

/// Stops when `p` was freed (check mode keeps freed memory, so reading its first word is safe).
fn live(p: V) {
    // SAFETY: every heap value starts with its tag word.
    if unsafe { *(p as *const i64) } == POISON {
        memory_error("a value was used after it was freed");
    }
}

/// A memory error found by check mode is a compiler or runtime bug: the whole program stops
/// (exit code 102), even inside a request or a worker.
fn memory_error(what: &str) -> ! {
    let _ = std::io::stdout().flush();
    eprintln!("marmot: memory error: {what} (compiler or runtime bug)");
    std::process::exit(102);
}

fn tag(p: V) -> i64 {
    live(p);
    // SAFETY: every heap value starts with its tag word.
    unsafe { *(p as *const i64) & 0xff }
}

fn new_obj<T>(o: T) -> V {
    live_add(1);
    Rc::into_raw(Rc::new(o)) as V
}

/// Mask words after the fields: none up to 64 fields (the mask is in the header).
fn wide_mask_words(n: usize) -> usize {
    if n <= 64 {
        0
    } else {
        n.div_ceil(64)
    }
}

/// A record's `Rc<[i64]>` pointer (its length follows from the first word).
fn rec_ptr(p: V) -> *const [i64] {
    let n = rec_len(p);
    std::ptr::slice_from_raw_parts(p as *const i64, REC_HEADER + n + wide_mask_words(n))
}

/// Whether field `i` of the record words `w` (header first) holds a heap value.
fn heap_bit(w: &[i64], i: usize) -> bool {
    let n = (w[0] >> 8) as usize;
    let word = if n <= 64 { w[1] } else { w[REC_HEADER + n + i / 64] };
    (word >> (i % 64)) & 1 == 1
}

fn heap_field(p: V, i: usize) -> bool {
    // SAFETY: p is a live record; `rec_ptr` covers its header, fields and mask words.
    heap_bit(unsafe { &*rec_ptr(p) }, i)
}

/// A record of `heap.len()` fields (all 0) with the heap-field mask set; the caller stores them.
fn alloc_rec(heap: &[bool], shape: i64) -> V {
    let n = heap.len();
    let p = marmot_alloc(n as i64, 0, shape);
    // SAFETY: just made, only this reference: the mask words are ours to write.
    let w = unsafe { &mut *(rec_ptr(p) as *mut [i64]) };
    for (i, _) in heap.iter().enumerate().filter(|(_, h)| **h) {
        let at = if n <= 64 { 1 } else { REC_HEADER + n + i / 64 };
        w[at] |= 1i64 << (i % 64);
    }
    p
}

/// A record of `n` fields; `mask` marks the heap fields when `n <= 64`. Wider records get their
/// mask words after the fields (the compiler stores them; see `wide_mask_words`).
#[no_mangle]
pub extern "C" fn marmot_alloc(n: i64, mask: i64, shape: i64) -> V {
    let mut words = vec![0i64; REC_HEADER + n as usize + wide_mask_words(n as usize)];
    words[0] = T_REC | (n << 8);
    words[1] = mask;
    words[2] = shape;
    let rc: Rc<[i64]> = Rc::from(words);
    live_add(1);
    Rc::into_raw(rc) as *const i64 as V
}

fn field(p: V, i: usize) -> V {
    live(p);
    // SAFETY: callers index within the record.
    unsafe { *(p as *const i64).add(REC_HEADER + i) }
}

fn set_field(p: V, i: usize, v: V) {
    // SAFETY: callers index within a record they alone hold (just made).
    unsafe { *(p as *mut i64).add(REC_HEADER + i) = v }
}

fn rec_len(p: V) -> usize {
    // SAFETY: p is a record.
    (unsafe { *(p as *const i64) } >> 8) as usize
}

fn rec_shape(p: V) -> i64 {
    // SAFETY: p is a record.
    unsafe { *(p as *const i64).add(2) }
}

/// The number of references to heap value `p`.
fn strong(p: V) -> usize {
    /// SAFETY: `q` comes from `Rc::into_raw` of an `Rc<T>` that is still alive.
    unsafe fn count<T: ?Sized>(q: *const T) -> usize {
        Rc::strong_count(&ManuallyDrop::new(Rc::from_raw(q)))
    }
    // SAFETY: the tag says which `Rc` made `p`.
    unsafe {
        match tag(p) {
            T_REC => count(rec_ptr(p)),
            T_STR => count(p as *const StrObj),
            T_ARR => count(p as *const ArrObj),
            T_MAP => count(p as *const MapObj),
            _ => count(p as *const DecObj),
        }
    }
}

/// 1 when the caller holds the only reference to `p` (the compiler then updates a record in
/// place).
#[no_mangle]
pub extern "C" fn marmot_unique(p: V) -> i64 {
    i64::from(strong(p) == 1)
}

#[no_mangle]
pub extern "C" fn marmot_dup(p: V) {
    if is_immortal(p) {
        return;
    }
    // SAFETY: p is a live heap value; the tag says which `Rc` made it.
    unsafe {
        match tag(p) {
            T_REC => Rc::increment_strong_count(rec_ptr(p)),
            T_STR => Rc::increment_strong_count(p as *const StrObj),
            T_ARR => Rc::increment_strong_count(p as *const ArrObj),
            T_MAP => Rc::increment_strong_count(p as *const MapObj),
            _ => Rc::increment_strong_count(p as *const DecObj),
        }
    }
}

#[no_mangle]
pub extern "C" fn marmot_drop(p: V) {
    if is_immortal(p) {
        return;
    }
    if rc_check() && strong(p) == 1 {
        poison(p);
        return;
    }
    // SAFETY: p is a live heap value and each reference is dropped once. Records have no
    // `Drop` of their own: the last reference drops their heap fields first.
    unsafe {
        match tag(p) {
            T_REC => {
                if strong(p) == 1 {
                    live_add(-1);
                    for i in 0..rec_len(p) {
                        if heap_field(p, i) {
                            marmot_drop(field(p, i));
                        }
                    }
                }
                Rc::decrement_strong_count(rec_ptr(p));
            }
            T_STR => Rc::decrement_strong_count(p as *const StrObj),
            T_ARR => Rc::decrement_strong_count(p as *const ArrObj),
            T_MAP => Rc::decrement_strong_count(p as *const MapObj),
            _ => Rc::decrement_strong_count(p as *const DecObj),
        }
    }
}

fn rc_check() -> bool {
    // ---------- sort with a compare function: V8's TimSort ----------

    /// `xs.toSorted(cmp)` (and `xs.sort(cmp)`): a sorted copy of `a` (borrowed). `cmp` is a
    /// function value `(a, b) => number` (borrowed), called as compiled code calls one: its code
    /// with the closure and the two elements (owned). The order of the calls is V8's (Node's)
    /// TimSort, `third_party/v8/builtins/array-sort.tq`, which follows CPython's `listsort`: the
    /// same comparisons in the same order, so a compare function that is not a consistent order,
    /// or that counts its calls, gives what Node gives. A NaN result counts as 0. When the
    /// compare function throws, the copy is freed and 0 returned (the caller sees the exception).
    #[no_mangle]
    pub extern "C" fn marmot_arr_sort_fn(a: V, cmp: V) -> V {
        let c = marmot_arr_copy(a);
        let heap = arr(c).heap == 1;
        let mut work = std::mem::take(&mut arr_mut(c).v);
        let code = unsafe { *(cmp as *const i64).add(REC_HEADER) };
        // SAFETY: a closure's first field is the address of its code, compiled with the C calling
        // convention of the platform; it takes the closure and owned arguments and returns a word.
        let f: extern "C" fn(V, V, V) -> V = unsafe { std::mem::transmute::<i64, extern "C" fn(V, V, V) -> V>(code) };
        let mut compare = |x: V, y: V| -> Option<f64> {
            let r = f(cmp, dup_if(heap, x), dup_if(heap, y));
            if marmot_exc_pending() != 0 {
                return None;
            }
            let v = f64::from_bits(r as u64);
            Some(if v.is_nan() { 0.0 } else { v })
        };
        let orig = work.clone();
        let done = TimSort { work: &mut work, min_gallop: MIN_GALLOP, runs: Vec::new(), cmp: &mut compare }.sort();
        // a merge stopped half way holds some elements twice: free the elements as copied
        arr_mut(c).v = if done.is_some() { work } else { orig };
        if done.is_none() {
            marmot_drop(c);
            return 0;
        }
        c
    }

    const MIN_GALLOP: usize = 7;

    struct TimSort<'a> {
        work: &'a mut Vec<V>,
        min_gallop: usize,
        /// (base, length) of the pending runs
        runs: Vec<(usize, usize)>,
        cmp: &'a mut dyn FnMut(V, V) -> Option<f64>,
    }

    /// `None`: the compare function threw.
    type Sorted<T> = Option<T>;

    impl TimSort<'_> {
        fn sort(&mut self) -> Sorted<()> {
            let length = self.work.len();
            if length < 2 {
                return Some(());
            }
            let mut remaining = length;
            let mut low = 0;
            let min_run = min_run_length(remaining);
            while remaining != 0 {
                let mut run = self.count_and_make_run(low, low + remaining)?;
                if run < min_run {
                    let forced = min_run.min(remaining);
                    self.binary_insertion_sort(low, low + run, low + forced)?;
                    run = forced;
                }
                self.runs.push((low, run));
                self.merge_collapse()?;
                low += run;
                remaining -= run;
            }
            self.merge_force_collapse()
        }

        fn binary_insertion_sort(&mut self, low: usize, start: usize, high: usize) -> Sorted<()> {
            let mut start = if low == start { start + 1 } else { start };
            while start < high {
                let (mut left, mut right) = (low, start);
                let pivot = self.work[start];
                while left < right {
                    let mid = left + ((right - left) >> 1);
                    let order = (self.cmp)(pivot, self.work[mid])?;
                    if order < 0.0 {
                        right = mid;
                    } else {
                        left = mid + 1;
                    }
                }
                let mut p = start;
                while p > left {
                    self.work[p] = self.work[p - 1];
                    p -= 1;
                }
                self.work[left] = pivot;
                start += 1;
            }
            Some(())
        }

        fn count_and_make_run(&mut self, low_arg: usize, high: usize) -> Sorted<usize> {
            let low = low_arg + 1;
            if low == high {
                return Some(1);
            }
            let mut run = 2;
            let element_low = self.work[low];
            let element_low_pre = self.work[low - 1];
            let order = (self.cmp)(element_low, element_low_pre)?;
            let descending = order < 0.0;
            let mut previous = element_low;
            let mut idx = low + 1;
            while idx < high {
                let current = self.work[idx];
                let order = (self.cmp)(current, previous)?;
                if descending {
                    if order >= 0.0 {
                        break;
                    }
                } else if order < 0.0 {
                    break;
                }
                previous = current;
                run += 1;
                idx += 1;
            }
            if descending {
                self.work[low_arg..low_arg + run].reverse();
            }
            Some(run)
        }

        fn invariant(&self, n: usize) -> bool {
            if n < 2 {
                return true;
            }
            let len = |i: usize| self.runs[i].1;
            len(n - 2) > len(n - 1) + len(n)
        }

        fn merge_collapse(&mut self) -> Sorted<()> {
            while self.runs.len() > 1 {
                let mut n = self.runs.len() - 2;
                if !self.invariant(n + 1) || !self.invariant(n) {
                    if self.runs[n - 1].1 < self.runs[n + 1].1 {
                        n -= 1;
                    }
                    self.merge_at(n)?;
                } else if self.runs[n].1 <= self.runs[n + 1].1 {
                    self.merge_at(n)?;
                } else {
                    break;
                }
            }
            Some(())
        }

        fn merge_force_collapse(&mut self) -> Sorted<()> {
            while self.runs.len() > 1 {
                let mut n = self.runs.len() - 2;
                if n > 0 && self.runs[n - 1].1 < self.runs[n + 1].1 {
                    n -= 1;
                }
                self.merge_at(n)?;
            }
            Some(())
        }

        fn merge_at(&mut self, i: usize) -> Sorted<()> {
            let (mut base_a, mut len_a) = self.runs[i];
            let (base_b, mut len_b) = self.runs[i + 1];
            self.runs[i].1 = len_a + len_b;
            self.runs.remove(i + 1);
            let key_right = self.work[base_b];
            let k = gallop_right(self.cmp, self.work, key_right, base_a, len_a, 0)?;
            base_a += k;
            len_a -= k;
            if len_a == 0 {
                return Some(());
            }
            let key_left = self.work[base_a + len_a - 1];
            len_b = gallop_left(self.cmp, self.work, key_left, base_b, len_b, len_b - 1)?;
            if len_b == 0 {
                return Some(());
            }
            if len_a <= len_b {
                self.merge_low(base_a, len_a, base_b, len_b)
            } else {
                self.merge_high(base_a, len_a, base_b, len_b)
            }
        }

        fn merge_low(&mut self, base_a: usize, len_a: usize, base_b: usize, len_b: usize) -> Sorted<()> {
            let (mut len_a, mut len_b) = (len_a, len_b);
            let temp: Vec<V> = self.work[base_a..base_a + len_a].to_vec();
            let (mut dest, mut cursor_temp, mut cursor_b) = (base_a, 0usize, base_b);
            self.work[dest] = self.work[cursor_b];
            dest += 1;
            cursor_b += 1;
            // 0: succeed, 1: copy B (the last element of A goes at the end)
            let end = 'merge: {
                len_b -= 1;
                if len_b == 0 {
                    break 'merge 0;
                }
                if len_a == 1 {
                    break 'merge 1;
                }
                let mut min_gallop = self.min_gallop;
                loop {
                    let (mut wins_a, mut wins_b) = (0usize, 0usize);
                    loop {
                        let order = (self.cmp)(self.work[cursor_b], temp[cursor_temp])?;
                        if order < 0.0 {
                            self.work[dest] = self.work[cursor_b];
                            dest += 1;
                            cursor_b += 1;
                            wins_b += 1;
                            len_b -= 1;
                            wins_a = 0;
                            if len_b == 0 {
                                break 'merge 0;
                            }
                            if wins_b >= min_gallop {
                                break;
                            }
                        } else {
                            self.work[dest] = temp[cursor_temp];
                            dest += 1;
                            cursor_temp += 1;
                            wins_a += 1;
                            len_a -= 1;
                            wins_b = 0;
                            if len_a == 1 {
                                break 'merge 1;
                            }
                            if wins_a >= min_gallop {
                                break;
                            }
                        }
                    }
                    min_gallop += 1;
                    let mut first = true;
                    while wins_a >= MIN_GALLOP || wins_b >= MIN_GALLOP || first {
                        first = false;
                        min_gallop = min_gallop.saturating_sub(1).max(1);
                        self.min_gallop = min_gallop;
                        wins_a = gallop_right(self.cmp, &temp, self.work[cursor_b], cursor_temp, len_a, 0)?;
                        if wins_a > 0 {
                            self.work[dest..dest + wins_a].copy_from_slice(&temp[cursor_temp..cursor_temp + wins_a]);
                            dest += wins_a;
                            cursor_temp += wins_a;
                            len_a -= wins_a;
                            if len_a == 1 {
                                break 'merge 1;
                            }
                            // impossible for a consistent compare function, but it may not be one
                            if len_a == 0 {
                                break 'merge 0;
                            }
                        }
                        self.work[dest] = self.work[cursor_b];
                        dest += 1;
                        cursor_b += 1;
                        len_b -= 1;
                        if len_b == 0 {
                            break 'merge 0;
                        }
                        wins_b = gallop_left(self.cmp, self.work, temp[cursor_temp], cursor_b, len_b, 0)?;
                        if wins_b > 0 {
                            self.work.copy_within(cursor_b..cursor_b + wins_b, dest);
                            dest += wins_b;
                            cursor_b += wins_b;
                            len_b -= wins_b;
                            if len_b == 0 {
                                break 'merge 0;
                            }
                        }
                        self.work[dest] = temp[cursor_temp];
                        dest += 1;
                        cursor_temp += 1;
                        len_a -= 1;
                        if len_a == 1 {
                            break 'merge 1;
                        }
                    }
                    min_gallop += 1;
                    self.min_gallop = min_gallop;
                }
            };
            if end == 0 {
                if len_a > 0 {
                    self.work[dest..dest + len_a].copy_from_slice(&temp[cursor_temp..cursor_temp + len_a]);
                }
            } else {
                self.work.copy_within(cursor_b..cursor_b + len_b, dest);
                self.work[dest + len_b] = temp[cursor_temp];
            }
            Some(())
        }

        fn merge_high(&mut self, base_a: usize, len_a: usize, base_b: usize, len_b: usize) -> Sorted<()> {
            let (mut len_a, mut len_b) = (len_a, len_b);
            let temp: Vec<V> = self.work[base_b..base_b + len_b].to_vec();
            // signed cursors: they may step to one before the start
            let mut dest = (base_b + len_b - 1) as isize;
            let mut cursor_temp = len_b as isize - 1;
            let mut cursor_a = (base_a + len_a - 1) as isize;
            let w = |i: isize| i as usize;
            self.work[w(dest)] = self.work[w(cursor_a)];
            dest -= 1;
            cursor_a -= 1;
            // 0: succeed, 1: copy A (the first element of B goes at the start)
            let end = 'merge: {
                len_a -= 1;
                if len_a == 0 {
                    break 'merge 0;
                }
                if len_b == 1 {
                    break 'merge 1;
                }
                let mut min_gallop = self.min_gallop;
                loop {
                    let (mut wins_a, mut wins_b) = (0usize, 0usize);
                    loop {
                        let order = (self.cmp)(temp[w(cursor_temp)], self.work[w(cursor_a)])?;
                        if order < 0.0 {
                            self.work[w(dest)] = self.work[w(cursor_a)];
                            dest -= 1;
                            cursor_a -= 1;
                            wins_a += 1;
                            len_a -= 1;
                            wins_b = 0;
                            if len_a == 0 {
                                break 'merge 0;
                            }
                            if wins_a >= min_gallop {
                                break;
                            }
                        } else {
                            self.work[w(dest)] = temp[w(cursor_temp)];
                            dest -= 1;
                            cursor_temp -= 1;
                            wins_b += 1;
                            len_b -= 1;
                            wins_a = 0;
                            if len_b == 1 {
                                break 'merge 1;
                            }
                            if wins_b >= min_gallop {
                                break;
                            }
                        }
                    }
                    min_gallop += 1;
                    let mut first = true;
                    while wins_a >= MIN_GALLOP || wins_b >= MIN_GALLOP || first {
                        first = false;
                        min_gallop = min_gallop.saturating_sub(1).max(1);
                        self.min_gallop = min_gallop;
                        let k = gallop_right(self.cmp, self.work, temp[w(cursor_temp)], base_a, len_a, len_a - 1)?;
                        wins_a = len_a - k;
                        if wins_a > 0 {
                            dest -= wins_a as isize;
                            cursor_a -= wins_a as isize;
                            self.work.copy_within(w(cursor_a + 1)..w(cursor_a + 1) + wins_a, w(dest + 1));
                            len_a -= wins_a;
                            if len_a == 0 {
                                break 'merge 0;
                            }
                        }
                        self.work[w(dest)] = temp[w(cursor_temp)];
                        dest -= 1;
                        cursor_temp -= 1;
                        len_b -= 1;
                        if len_b == 1 {
                            break 'merge 1;
                        }
                        let k = gallop_left(self.cmp, &temp, self.work[w(cursor_a)], 0, len_b, len_b - 1)?;
                        wins_b = len_b - k;
                        if wins_b > 0 {
                            dest -= wins_b as isize;
                            cursor_temp -= wins_b as isize;
                            let from = w(cursor_temp + 1);
                            self.work[w(dest + 1)..w(dest + 1) + wins_b].copy_from_slice(&temp[from..from + wins_b]);
                            len_b -= wins_b;
                            if len_b == 1 {
                                break 'merge 1;
                            }
                            // impossible for a consistent compare function, but it may not be one
                            if len_b == 0 {
                                break 'merge 0;
                            }
                        }
                        self.work[w(dest)] = self.work[w(cursor_a)];
                        dest -= 1;
                        cursor_a -= 1;
                        len_a -= 1;
                        if len_a == 0 {
                            break 'merge 0;
                        }
                    }
                    min_gallop += 1;
                    self.min_gallop = min_gallop;
                }
            };
            if end == 0 {
                if len_b > 0 {
                    let at = w(dest - (len_b as isize - 1));
                    self.work[at..at + len_b].copy_from_slice(&temp[..len_b]);
                }
            } else {
                dest -= len_a as isize;
                cursor_a -= len_a as isize;
                self.work.copy_within(w(cursor_a + 1)..w(cursor_a + 1) + len_a, w(dest + 1));
                self.work[w(dest)] = temp[w(cursor_temp)];
            }
            Some(())
        }
    }

    fn min_run_length(mut n: usize) -> usize {
        let mut r = 0;
        while n >= 64 {
            r |= n & 1;
            n >>= 1;
        }
        n + r
    }

    /// The position in the sorted `a[base..base + length]` where `key` goes, before equal
    /// elements; the search starts at `hint`.
    fn gallop_left(
        cmp: &mut dyn FnMut(V, V) -> Option<f64>,
        a: &[V],
        key: V,
        base: usize,
        length: usize,
        hint: usize,
    ) -> Sorted<usize> {
        let (mut last_ofs, mut offset): (isize, isize) = (0, 1);
        let hint = hint as isize;
        let length = length as isize;
        let at = |i: isize| a[(base as isize + i) as usize];
        let order = cmp(at(hint), key)?;
        if order < 0.0 {
            let max_ofs = length - hint;
            while offset < max_ofs {
                if cmp(at(hint + offset), key)? >= 0.0 {
                    break;
                }
                last_ofs = offset;
                offset = (offset << 1) + 1;
            }
            offset = offset.min(max_ofs);
            last_ofs += hint;
            offset += hint;
        } else {
            let max_ofs = hint + 1;
            while offset < max_ofs {
                if cmp(at(hint - offset), key)? < 0.0 {
                    break;
                }
                last_ofs = offset;
                offset = (offset << 1) + 1;
            }
            offset = offset.min(max_ofs);
            let tmp = last_ofs;
            last_ofs = hint - offset;
            offset = hint - tmp;
        }
        last_ofs += 1;
        while last_ofs < offset {
            let m = last_ofs + ((offset - last_ofs) >> 1);
            if cmp(at(m), key)? < 0.0 {
                last_ofs = m + 1;
            } else {
                offset = m;
            }
        }
        Some(offset as usize)
    }

    /// As `gallop_left`, but after equal elements.
    fn gallop_right(
        cmp: &mut dyn FnMut(V, V) -> Option<f64>,
        a: &[V],
        key: V,
        base: usize,
        length: usize,
        hint: usize,
    ) -> Sorted<usize> {
        let (mut last_ofs, mut offset): (isize, isize) = (0, 1);
        let hint = hint as isize;
        let length = length as isize;
        let at = |i: isize| a[(base as isize + i) as usize];
        let order = cmp(key, at(hint))?;
        if order < 0.0 {
            let max_ofs = hint + 1;
            while offset < max_ofs {
                if cmp(key, at(hint - offset))? >= 0.0 {
                    break;
                }
                last_ofs = offset;
                offset = (offset << 1) + 1;
            }
            offset = offset.min(max_ofs);
            let tmp = last_ofs;
            last_ofs = hint - offset;
            offset = hint - tmp;
        } else {
            let max_ofs = length - hint;
            while offset < max_ofs {
                if cmp(key, at(hint + offset))? < 0.0 {
                    break;
                }
                last_ofs = offset;
                offset = (offset << 1) + 1;
            }
            offset = offset.min(max_ofs);
            last_ofs += hint;
            offset += hint;
        }
        last_ofs += 1;
        while last_ofs < offset {
            let m = last_ofs + ((offset - last_ofs) >> 1);
            if cmp(key, at(m))? < 0.0 {
                offset = m;
            } else {
                last_ofs = m + 1;
            }
        }
        Some(offset as usize)
    }

    #[cfg(test)]
    return tests::RC_CHECK_HERE.with(std::cell::Cell::get);
    #[cfg(not(test))]
    RC_CHECK.load(Ordering::Relaxed)
}

/// Check mode's last `drop`: releases what `p` holds and marks it freed, but keeps its memory
/// (one reference is never given back) so that a later use reads the mark instead of memory
/// someone else now owns.
fn poison(p: V) {
    /// SAFETY: `q` comes from `Rc::into_raw` of an `Rc<T>` whose only reference the caller holds.
    unsafe fn contents<T: ?Sized>(q: *const T, f: impl FnOnce(&mut T)) {
        let mut rc = ManuallyDrop::new(Rc::from_raw(q));
        f(Rc::get_mut(&mut rc).unwrap_or_else(|| memory_error("a freed value is still shared")));
    }
    live_add(-1);
    // SAFETY: the tag says which `Rc` made `p`, and `strong(p) == 1`.
    unsafe {
        match tag(p) {
            T_REC => contents(rec_ptr(p), |w| {
                let n = (w[0] >> 8) as usize;
                for i in 0..n {
                    if heap_bit(w, i) {
                        marmot_drop(w[REC_HEADER + i]);
                    }
                    w[REC_HEADER + i] = &POISONED as *const i64 as V;
                }
                w[0] = POISON;
            }),
            T_STR => contents(p as *const StrObj, |o| {
                o.s = String::new();
                o.tag = POISON;
            }),
            T_ARR => contents(p as *const ArrObj, |o| {
                let v = std::mem::take(&mut o.v);
                if o.heap == 1 {
                    v.into_iter().for_each(|x| marmot_drop(x));
                }
                o.tag = POISON;
            }),
            T_MAP => contents(p as *const MapObj, |o| {
                let (keys, vals) = (std::mem::take(&mut o.keys), std::mem::take(&mut o.vals));
                if o.skeys == 1 {
                    keys.into_iter().for_each(|x| marmot_drop(x));
                }
                if o.heap == 1 {
                    vals.into_iter().for_each(|x| marmot_drop(x));
                }
                (o.ints, o.strs) = (HashMap::new(), HashMap::new());
                o.tag = POISON;
            }),
            _ => contents(p as *const DecObj, |o| o.tag = POISON),
        }
    }
}

/// Consumes `p` (an `Rc<T>` pointer) and returns the value to update in place: the same one
/// when it was the only reference (counted as reused), else a copy (`Rc::make_mut`).
fn make_mut<T: Clone>(p: V) -> V {
    // SAFETY: `p` comes from `Rc::into_raw` of an `Rc<T>`, and the caller gives up its reference.
    let mut rc = unsafe { Rc::from_raw(p as *const T) };
    if Rc::strong_count(&rc) == 1 {
        REUSED.fetch_add(1, Ordering::Relaxed);
    }
    Rc::make_mut(&mut rc);
    Rc::into_raw(rc) as V
}

fn dup_if(heap: bool, v: V) -> V {
    if heap {
        marmot_dup(v);
    }
    v
}

// ---------- panics ----------

fn panic_msg(msg: &str) -> ! {
    let _ = std::io::stdout().flush();
    handler_crashed(msg);
    eprintln!("marmot: {msg}");
    std::process::exit(101);
}

#[no_mangle]
pub extern "C" fn marmot_panic(code: i64) -> ! {
    panic_msg(match code {
        1 => "int overflow (beyond 64-bit signed range)",
        2 => "division by zero in intDiv",
        3 => "remainder by zero (%)",
        4 => "unreachable switch case",
        6 => "int result not exact as a TS number (beyond 2^53 a double rounds it)",
        _ => "out of memory",
    })
}

/// Every `int` is a number TS (a double) holds exactly: beyond ±2^53 not every integer is
/// one, and TS would round where marmot would not.
pub fn exact_int(n: i64) -> bool {
    (n as f64) as i128 == i128::from(n)
}

/// Stops (code 6) when `n` is not exact as a TS number. Compiled code calls it only when `n`
/// is beyond ±2^53, and on every `int` a C function returns.
#[no_mangle]
pub extern "C" fn marmot_int_exact(n: i64) {
    if !exact_int(n) {
        marmot_panic(6);
    }
}

// ---------- records built by the runtime (Option, Result, Json) ----------

/// FNV-1a of the sorted field names joined by NUL; must match the compiler.
fn shape(names: &[&str]) -> i64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for (i, n) in names.iter().enumerate() {
        if i > 0 {
            h ^= 0;
            h = h.wrapping_mul(0x100_0000_01b3);
        }
        for b in n.bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x100_0000_01b3);
        }
    }
    (h & 0x7fff_ffff_ffff_ffff) as i64
}

/// A record from (name, value, is-heap) in sorted name order.
fn record(fields: &[(&str, V, bool)]) -> V {
    let names: Vec<&str> = fields.iter().map(|f| f.0).collect();
    let heap: Vec<bool> = fields.iter().map(|f| f.2).collect();
    let p = alloc_rec(&heap, shape(&names));
    for (i, f) in fields.iter().enumerate() {
        set_field(p, i, f.1);
    }
    p
}

thread_local! {
    static LITS: std::cell::RefCell<HashMap<&'static str, V>> = std::cell::RefCell::new(HashMap::new());
}

/// An immortal string for a runtime literal.
fn lit(s: &'static str) -> V {
    LITS.with(|m| *m.borrow_mut().entry(s).or_insert_with(|| immortal(s.to_string())))
}

/// A string that is never freed (literals): `dup` and `drop` skip it, one extra reference
/// keeps it from being updated in place, and it is not counted as live.
fn immortal(s: String) -> V {
    let p = Rc::into_raw(Rc::new(StrObj { tag: T_STR | IMMORTAL, s, view: Default::default() })) as V;
    // SAFETY: just made from `Rc::into_raw`.
    unsafe { Rc::increment_strong_count(p as *const StrObj) };
    p
}

fn is_immortal(p: V) -> bool {
    live(p);
    // SAFETY: every heap value starts with its tag word.
    unsafe { *(p as *const i64) & IMMORTAL != 0 }
}

fn some(v: V, heap: bool) -> V {
    record(&[("kind", lit("some"), true), ("value", v, heap)])
}

fn none() -> V {
    record(&[("kind", lit("none"), true)])
}

fn ok(v: V, heap: bool) -> V {
    record(&[("kind", lit("ok"), true), ("value", v, heap)])
}

fn err(e: V, heap: bool) -> V {
    record(&[("error", e, heap), ("kind", lit("err"), true)])
}

// ---------- strings ----------

fn s<'a>(p: V) -> &'a str {
    live(p);
    // SAFETY: p is a live string.
    unsafe { &(*(p as *const StrObj)).s }
}

fn new_str(s: String) -> V {
    new_obj(StrObj { tag: T_STR, s, view: Default::default() })
}

fn bytes<'a>(ptr: V, len: i64) -> &'a str {
    // SAFETY: the compiler passes UTF-8 literal bytes it emitted.
    unsafe { std::str::from_utf8_unchecked(std::slice::from_raw_parts(ptr as *const u8, len as usize)) }
}

#[no_mangle]
pub extern "C" fn marmot_str_static(ptr: V, len: i64) -> V {
    immortal(bytes(ptr, len).to_string())
}

#[no_mangle]
pub extern "C" fn marmot_str_eq(a: V, b: V) -> i64 {
    i64::from(a == b || s(a) == s(b))
}

#[no_mangle]
pub extern "C" fn marmot_str_concat(a: V, b: V) -> V {
    new_str(format!("{}{}", s(a), s(b)))
}

/// A new, empty string to append to (the compiler owns it alone while building a template).
#[no_mangle]
pub extern "C" fn marmot_sb_new() -> V {
    new_str(String::new())
}

fn sb<'a>(p: V) -> &'a mut String {
    live(p);
    // SAFETY: the builder is a fresh string with a single owner.
    unsafe {
        let o = &mut *(p as *mut StrObj);
        o.view = Default::default();
        &mut o.s
    }
}

#[no_mangle]
pub extern "C" fn marmot_sb_str(b: V, x: V) {
    sb(b).push_str(s(x));
}

#[no_mangle]
pub extern "C" fn marmot_sb_lit(b: V, ptr: V, len: i64) {
    sb(b).push_str(bytes(ptr, len));
}

#[no_mangle]
pub extern "C" fn marmot_sb_int(b: V, x: i64) {
    sb(b).push_str(&int_text(x));
}

/// An `int` as TS prints the number: every digit up to 2^53, beyond it the shortest digits
/// that give back the double (`2 ** 60` is `1152921504606847000`).
fn int_text(n: i64) -> String {
    if (-(1i64 << 53)..=(1i64 << 53)).contains(&n) {
        n.to_string()
    } else {
        js_num(n as f64)
    }
}

#[no_mangle]
pub extern "C" fn marmot_sb_float(b: V, x: i64) {
    sb(b).push_str(&js_num(f64::from_bits(x as u64)));
}

#[no_mangle]
pub extern "C" fn marmot_sb_bool(b: V, x: i64) {
    sb(b).push_str(if x != 0 { "true" } else { "false" });
}

#[no_mangle]
pub extern "C" fn marmot_sb_dec(b: V, x: V) {
    sb(b).push_str(&dec_text(x));
}

/// JS `Number.prototype.toString()`.
fn js_num(x: f64) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    if x == 0.0 {
        return "0".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Infinity".into() } else { "-Infinity".into() };
    }
    let e = format!("{:e}", x.abs());
    let (mant, exp) = e.split_once('e').unwrap_or((&e, "0"));
    let mut exp: i32 = exp.parse().unwrap_or(0);
    let mut digits: String = mant.chars().filter(|c| *c != '.').collect();
    // Rust and JS both give the shortest digits that read back as `x`; when two such are equally
    // close (`x` lies exactly halfway, possible only from 16 digits on), JS takes the even one
    if digits.len() >= 16 {
        if let Some((d, e2)) = even_tie(x.abs(), digits.len()) {
            (digits, exp) = (d, e2);
        }
    }
    let k = digits.len() as i32;
    let n = exp + 1;
    let body = if k <= n && n <= 21 {
        format!("{digits}{}", "0".repeat((n - k) as usize))
    } else if 0 < n && n <= 21 {
        format!("{}.{}", &digits[..n as usize], &digits[n as usize..])
    } else if -6 < n && n <= 0 {
        format!("0.{}{digits}", "0".repeat((-n) as usize))
    } else {
        let e = n - 1;
        let sign = if e >= 0 { '+' } else { '-' };
        if k == 1 {
            format!("{digits}e{sign}{}", e.abs())
        } else {
            format!("{}.{}e{sign}{}", &digits[..1], &digits[1..], e.abs())
        }
    };
    if x < 0.0 {
        format!("-{body}")
    } else {
        body
    }
}

/// When `x` (positive) lies exactly halfway between two `k`-digit decimals, the even one (digits,
/// exponent of the first digit); `None` otherwise. Exact: a halfway `x` has k + 1 significant
/// digits, which 61 correctly rounded digits show exactly.
fn even_tie(x: f64, k: usize) -> Option<(String, i32)> {
    let e = format!("{x:.60e}");
    let (mant, exp) = e.split_once('e')?;
    let exp: i32 = exp.parse().ok()?;
    let all: Vec<u8> = mant.bytes().filter(|c| *c != b'.').collect();
    if all.get(k) != Some(&b'5') || all[k + 1..].iter().any(|c| *c != b'0') {
        return None;
    }
    let mut low = all[..k].to_vec();
    if (low[k - 1] - b'0').is_multiple_of(2) {
        return Some((String::from_utf8(low).ok()?, exp));
    }
    // the upper neighbour: add one to the last digit, carrying
    let mut i = k;
    loop {
        if i == 0 {
            low.insert(0, b'1');
            low.pop();
            return Some((trim_zeros(low), exp + 1));
        }
        i -= 1;
        if low[i] == b'9' {
            low[i] = b'0';
        } else {
            low[i] += 1;
            break;
        }
    }
    Some((trim_zeros(low), exp))
}

fn trim_zeros(mut d: Vec<u8>) -> String {
    while d.len() > 1 && d.last() == Some(&b'0') {
        d.pop();
    }
    String::from_utf8(d).unwrap_or_default()
}

/// JS `String.prototype.trim` whitespace: WhiteSpace and LineTerminator.
fn js_space(c: char) -> bool {
    matches!(
        c,
        '\u{9}' | '\u{a}' | '\u{b}' | '\u{c}' | '\u{d}' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}'
    )
}

#[no_mangle]
pub extern "C" fn marmot_str_trim(a: V) -> V {
    new_str(s(a).trim_matches(js_space).to_string())
}

#[no_mangle]
pub extern "C" fn marmot_str_lower(a: V) -> V {
    new_str(s(a).to_lowercase())
}

#[no_mangle]
pub extern "C" fn marmot_str_upper(a: V) -> V {
    new_str(s(a).to_uppercase())
}

/// The byte offset of UTF-16 position `pos` (clamped to the string) and whether that position
/// is at a character boundary (false: in the middle of a surrogate pair; the offset is the end
/// of that character).
fn byte_of_u16(x: &str, pos: i64) -> (usize, bool) {
    let pos = pos.max(0) as u64;
    let mut units = 0u64;
    for (i, c) in x.char_indices() {
        if units == pos {
            return (i, true);
        }
        units += c.len_utf16() as u64;
        if units > pos {
            return (i + c.len_utf8(), false);
        }
    }
    (x.len(), true)
}

/// `startsWith(search, position)`; `position` 0 when left out.
#[no_mangle]
pub extern "C" fn marmot_str_starts(a: V, b: V, pos: i64) -> i64 {
    let (x, p) = (s(a), s(b));
    let (at, whole) = byte_of_u16(x, pos);
    i64::from(if whole { x[at..].starts_with(p) } else { p.is_empty() })
}

/// `endsWith(search, endPosition)`; `endPosition` is `i64::MAX` when left out.
#[no_mangle]
pub extern "C" fn marmot_str_ends(a: V, b: V, end: i64) -> i64 {
    let (x, p) = (s(a), s(b));
    let (at, whole) = byte_of_u16(x, end);
    i64::from(if whole { x[..at].ends_with(p) } else { p.is_empty() })
}

/// `includes(search, position)`; `position` 0 when left out.
#[no_mangle]
pub extern "C" fn marmot_str_includes(a: V, b: V, pos: i64) -> i64 {
    let x = s(a);
    i64::from(x[byte_of_u16(x, pos).0..].contains(s(b)))
}

fn str_array(items: Vec<String>) -> V {
    new_arr(1, items.into_iter().map(new_str).collect())
}

/// JS `split` with a string separator (an empty separator splits into code points).
#[no_mangle]
pub extern "C" fn marmot_str_split(a: V, sep: V) -> V {
    let (x, p) = (s(a), s(sep));
    if p.is_empty() {
        // one element per UTF-16 unit, as in JS; JS cuts a character past U+FFFF into two lone
        // surrogates, which a marmot string cannot hold: stop instead of differing silently
        cut_pair_check(x, "s.split(\"\")");
        return str_array(x.chars().map(String::from).collect());
    }
    str_array(x.split(p).map(String::from).collect())
}

/// JS `replaceAll(string, string)`, including the `$$`, `$&`, `` $` ``, `$'` replacement patterns.
#[no_mangle]
pub extern "C" fn marmot_str_replace_all(a: V, from: V, to: V) -> V {
    let (x, f) = (s(a), s(from));
    let mut positions = Vec::new();
    if f.is_empty() {
        // JS puts the replacement before every UTF-16 unit and at the end: also between the
        // halves of a surrogate pair, which then become U+FFFD each
        cut_pair_check(x, "s.replaceAll(\"\", t)");
        let (units, t) = (x.encode_utf16().collect::<Vec<u16>>(), utf16(to));
        let mut out: Vec<u16> = Vec::new();
        for k in 0..=units.len() {
            expand16(&t, &units[..k], &units[k..], &mut out);
            if let Some(u) = units.get(k) {
                out.push(*u);
            }
        }
        return new_str(String::from_utf16_lossy(&out));
    } else {
        let mut i = 0;
        while let Some(j) = x[i..].find(f) {
            positions.push(i + j);
            i += j + f.len();
        }
    }
    new_str(replace_at(x, f, s(to), &positions))
}

/// TS `s.replace(from, to)` with a string pattern: the first match only.
#[no_mangle]
pub extern "C" fn marmot_str_replace(a: V, from: V, to: V) -> V {
    let (x, f) = (s(a), s(from));
    let positions: Vec<usize> = x.find(f).into_iter().collect();
    new_str(replace_at(x, f, s(to), &positions))
}

/// `x` with `f` at each byte position replaced by `t` read as a replacement pattern
/// (`$$`, `$&`, `` $` ``, `$'`).
/// Stops when `x` has a character past U+FFFF: `what` would split it into two UTF-16 halves
/// (JS gives lone surrogates, which a marmot string cannot hold).
fn cut_pair_check(x: &str, what: &str) {
    if let Some(c) = x.chars().find(|c| u32::from(*c) > 0xFFFF) {
        panic_msg(&format!(
            "{what} would cut {c:?} (U+{:X}) into two UTF-16 halves as TS does; use str.chars(s) for whole characters",
            u32::from(c)
        ));
    }
}

/// JS GetSubstitution for an empty string pattern, in UTF-16 units: `$$` is `$`, `$&` the
/// (empty) match, `` $` `` the text before it, `$'` the text after it; other `$` stay as written.
fn expand16(t: &[u16], before: &[u16], after: &[u16], out: &mut Vec<u16>) {
    let dollar = u16::from(b'$');
    let mut i = 0;
    while i < t.len() {
        if t[i] == dollar && i + 1 < t.len() {
            let next = t[i + 1];
            if next == dollar {
                out.push(dollar);
                i += 2;
                continue;
            } else if next == u16::from(b'&') {
                i += 2;
                continue;
            } else if next == u16::from(b'`') {
                out.extend_from_slice(before);
                i += 2;
                continue;
            } else if next == u16::from(b'\'') {
                out.extend_from_slice(after);
                i += 2;
                continue;
            }
        }
        out.push(t[i]);
        i += 1;
    }
}

fn replace_at(x: &str, f: &str, t: &str, positions: &[usize]) -> String {
    let mut out = String::new();
    let mut last = 0;
    for &pos in positions {
        out.push_str(&x[last..pos]);
        let mut cs = t.char_indices().peekable();
        while let Some((_, c)) = cs.next() {
            if c == '$' {
                match cs.peek().map(|p| p.1) {
                    Some('$') => {
                        out.push('$');
                        cs.next();
                        continue;
                    }
                    Some('&') => {
                        out.push_str(f);
                        cs.next();
                        continue;
                    }
                    Some('`') => {
                        out.push_str(&x[..pos]);
                        cs.next();
                        continue;
                    }
                    Some('\'') => {
                        out.push_str(&x[pos + f.len()..]);
                        cs.next();
                        continue;
                    }
                    _ => {}
                }
            }
            out.push(c);
        }
        last = pos + f.len();
    }
    out.push_str(&x[last..]);
    out
}

// ---------- TS string methods on UTF-16 positions ----------
// A slice that cuts a surrogate pair gets U+FFFD for the lone half (a Rust string cannot hold it).

fn utf16(a: V) -> Vec<u16> {
    s(a).encode_utf16().collect()
}

/// UTF-16 positions of a string: ASCII text is indexed by byte, other text by its cached units.
enum Units<'a> {
    Ascii(&'a str),
    Wide(&'a [u16]),
}

impl Units<'_> {
    fn len(&self) -> usize {
        match self {
            Units::Ascii(x) => x.len(),
            Units::Wide(u) => u.len(),
        }
    }
    /// The text of positions `from..to` (both within `0..=len`, `from <= to`).
    fn piece(&self, from: usize, to: usize) -> V {
        match self {
            Units::Ascii(x) => new_str(x[from..to].to_string()),
            Units::Wide(u) => from_utf16(&u[from..to]),
        }
    }
}

fn units<'a>(a: V) -> Units<'a> {
    let x = s(a);
    // SAFETY: a is a live string (checked by `s`); the cache lives as long as the string.
    let cache = unsafe { &(*(a as *const StrObj)).view };
    match cache.get_or_init(|| if x.is_ascii() { None } else { Some(x.encode_utf16().collect()) }) {
        None => Units::Ascii(x),
        Some(u) => Units::Wide(u),
    }
}

fn from_utf16(u: &[u16]) -> V {
    new_str(String::from_utf16_lossy(u))
}

/// ECMAScript relative index: negative counts from the end, then clamped to `0..=n`.
fn relative(i: i64, n: usize) -> usize {
    let n = n as i64;
    (if i < 0 { (n + i).max(0) } else { i.min(n) }) as usize
}

#[no_mangle]
pub extern "C" fn marmot_str_same(a: V) -> V {
    marmot_dup(a);
    a
}

#[no_mangle]
pub extern "C" fn marmot_str_at(a: V, i: i64) -> V {
    let u = units(a);
    let k = if i < 0 { i + u.len() as i64 } else { i };
    if k >= 0 && (k as usize) < u.len() {
        some(u.piece(k as usize, k as usize + 1), true)
    } else {
        none()
    }
}

#[no_mangle]
pub extern "C" fn marmot_str_char_at(a: V, i: i64) -> V {
    let u = units(a);
    if i >= 0 && (i as usize) < u.len() {
        u.piece(i as usize, i as usize + 1)
    } else {
        new_str(String::new())
    }
}

#[no_mangle]
pub extern "C" fn marmot_str_code_point_at(a: V, i: i64) -> V {
    let u = match units(a) {
        Units::Ascii(x) => {
            return if i >= 0 && (i as usize) < x.len() {
                some(i64::from(x.as_bytes()[i as usize]), false)
            } else {
                none()
            }
        }
        Units::Wide(u) => u,
    };
    if i < 0 || i as usize >= u.len() {
        return none();
    }
    let k = i as usize;
    let first = u[k];
    let cp = match char::decode_utf16(u[k..].iter().copied()).next() {
        Some(Ok(c)) => c as i64,
        _ => i64::from(first),
    };
    some(cp, false)
}

fn utf16_len(x: &str) -> i64 {
    x.encode_utf16().count() as i64
}

#[no_mangle]
pub extern "C" fn marmot_str_index_of(a: V, b: V, from: i64) -> i64 {
    let x = s(a);
    if s(b).is_empty() {
        // an empty string is found at any position, also inside a surrogate pair
        return from.clamp(0, utf16_len(x));
    }
    let at = byte_of_u16(x, from).0;
    x[at..].find(s(b)).map_or(-1, |p| utf16_len(&x[..at + p]))
}

#[no_mangle]
pub extern "C" fn marmot_str_last_index_of(a: V, b: V, from: i64) -> i64 {
    let x = s(a);
    if s(b).is_empty() {
        return from.clamp(0, utf16_len(x));
    }
    // the last match that starts at or before `from` (a position inside a pair counts as before)
    let (at, whole) = byte_of_u16(x, from);
    let limit = if whole { at } else { at - x[..at].chars().next_back().map_or(0, char::len_utf8) };
    x.rmatch_indices(s(b)).map(|(p, _)| p).find(|p| *p <= limit).map_or(-1, |p| utf16_len(&x[..p]))
}

#[no_mangle]
pub extern "C" fn marmot_str_slice16(a: V, start: i64, end: i64) -> V {
    let u = units(a);
    let (from, to) = (relative(start, u.len()), relative(end, u.len()));
    u.piece(from, to.max(from))
}

#[no_mangle]
pub extern "C" fn marmot_str_substring(a: V, start: i64, end: i64) -> V {
    let u = units(a);
    let clamp = |x: i64| x.clamp(0, u.len() as i64) as usize;
    let (p, q) = (clamp(start), clamp(end));
    u.piece(p.min(q), p.max(q))
}

/// `padStart`/`padEnd`: `fill` repeated and cut to reach `len` UTF-16 units.
#[no_mangle]
pub extern "C" fn marmot_str_pad(a: V, len: i64, fill: V, start: i64) -> V {
    let u = utf16(a);
    let f = utf16(fill);
    if len <= u.len() as i64 || f.is_empty() {
        marmot_dup(a);
        return a;
    }
    let pad: Vec<u16> = f.iter().copied().cycle().take(len as usize - u.len()).collect();
    let all: Vec<u16> = if start != 0 { [pad, u].concat() } else { [u, pad].concat() };
    from_utf16(&all)
}

#[no_mangle]
pub extern "C" fn marmot_str_repeat(a: V, n: i64) -> V {
    if n < 0 {
        panic_msg("RangeError: repeat count must be non-negative");
    }
    new_str(s(a).repeat(n as usize))
}

#[no_mangle]
pub extern "C" fn marmot_str_trim_start(a: V) -> V {
    new_str(s(a).trim_start_matches(js_space).to_string())
}

#[no_mangle]
pub extern "C" fn marmot_str_trim_end(a: V) -> V {
    new_str(s(a).trim_end_matches(js_space).to_string())
}

// ---------- Number and Math ----------

fn fl(x: i64) -> f64 {
    f64::from_bits(x as u64)
}

fn bits(x: f64) -> i64 {
    x.to_bits() as i64
}

#[no_mangle]
pub extern "C" fn marmot_int_abs(x: i64) -> i64 {
    if x == i64::MIN {
        marmot_panic(1);
    }
    x.abs()
}

#[no_mangle]
pub extern "C" fn marmot_int_sign(x: i64) -> i64 {
    x.signum()
}

/// `Math.f(x)`: `code` is the position in the compiler's `MATH_F1` list, 100 `abs`, 101 `sign`.
#[no_mangle]
pub extern "C" fn marmot_math1(code: i64, x: i64) -> i64 {
    let x = fl(x);
    bits(match code {
        0 => x.acos(),
        1 => x.acosh(),
        2 => x.asin(),
        3 => x.asinh(),
        4 => x.atan(),
        5 => x.atanh(),
        6 => x.cbrt(),
        7 => x.ceil(),
        8 => x.cos(),
        9 => x.cosh(),
        10 => x.exp(),
        11 => x.exp_m1(),
        12 => x.floor(),
        13 => f64::from(x as f32),
        14 => x.ln(),
        15 => x.log10(),
        16 => x.ln_1p(),
        17 => x.log2(),
        18 => js_round(x),
        19 => x.sin(),
        20 => x.sinh(),
        21 => x.sqrt(),
        22 => x.tan(),
        23 => x.tanh(),
        24 => x.trunc(),
        100 => x.abs(),
        _ => {
            if x.is_nan() || x == 0.0 {
                x
            } else {
                x.signum()
            }
        }
    })
}

/// `Math.round`: halves go up (toward +∞), and the sign of zero stays.
fn js_round(x: f64) -> f64 {
    if !x.is_finite() || x == 0.0 {
        return x;
    }
    let f = x.floor();
    let r = if x - f >= 0.5 { f + 1.0 } else { f };
    if r == 0.0 && x < 0.0 {
        -0.0
    } else {
        r
    }
}

/// `Math.pow` (0), `Math.atan2` (1), `Math.min` (2), `Math.max` (3) of two values.
#[no_mangle]
pub extern "C" fn marmot_math2(code: i64, a: i64, b: i64) -> i64 {
    let (x, y) = (fl(a), fl(b));
    bits(match code {
        0 => {
            if y.is_nan() || (x.abs() == 1.0 && y.is_infinite()) {
                f64::NAN
            } else {
                x.powf(y)
            }
        }
        1 => x.atan2(y),
        _ if x.is_nan() || y.is_nan() => f64::NAN,
        2 if x == 0.0 && y == 0.0 => {
            if x.is_sign_negative() || y.is_sign_negative() {
                -0.0
            } else {
                0.0
            }
        }
        3 if x == 0.0 && y == 0.0 => {
            if x.is_sign_positive() || y.is_sign_positive() {
                0.0
            } else {
                -0.0
            }
        }
        2 => x.min(y),
        _ => x.max(y),
    })
}

#[no_mangle]
pub extern "C" fn marmot_math_hypot(a: V) -> i64 {
    let xs: Vec<f64> = arr(a).v.iter().map(|x| fl(*x)).collect();
    if xs.iter().any(|x| x.is_infinite()) {
        return bits(f64::INFINITY);
    }
    bits(xs.iter().fold(0.0f64, |acc, x| acc.hypot(*x)))
}

/// `Number.isInteger` (0), `isSafeInteger` (1), `isFinite` (2), `isNaN` (3).
#[no_mangle]
pub extern "C" fn marmot_num_is(code: i64, x: i64) -> i64 {
    let x = fl(x);
    let int = x.is_finite() && x.trunc() == x;
    i64::from(match code {
        0 => int,
        1 => int && x.abs() <= 9_007_199_254_740_991.0,
        2 => x.is_finite(),
        _ => x.is_nan(),
    })
}

/// `x.toFixed(digits)`: the exact value rounded half up (as ECMAScript picks the larger n).
#[no_mangle]
pub extern "C" fn marmot_float_to_fixed(x: i64, digits: i64) -> V {
    if !(0..=100).contains(&digits) {
        panic_msg("RangeError: toFixed() digits argument must be between 0 and 100");
    }
    let x = fl(x);
    if !x.is_finite() || x.abs() >= 1e21 {
        return new_str(js_num(x));
    }
    let d = digits as usize;
    // every finite double has an exact decimal expansion of at most 1074 fraction digits
    let exact = format!("{:.1074}", x.abs());
    let (int, frac) = exact.split_once('.').unwrap_or((&exact, ""));
    let mut digs: Vec<u8> = int.bytes().chain(frac.bytes().take(d)).collect();
    if frac.as_bytes().get(d).is_some_and(|c| *c >= b'5') {
        let mut i = digs.len();
        loop {
            if i == 0 {
                digs.insert(0, b'1');
                break;
            }
            i -= 1;
            if digs[i] == b'9' {
                digs[i] = b'0';
            } else {
                digs[i] += 1;
                break;
            }
        }
    }
    let k = digs.len() - d;
    let mut out = String::from(if x < 0.0 { "-" } else { "" });
    out.push_str(std::str::from_utf8(&digs[..k]).unwrap_or("0"));
    if d > 0 {
        out.push('.');
        out.push_str(std::str::from_utf8(&digs[k..]).unwrap_or(""));
    }
    new_str(out)
}

/// The first `n` significant decimal digits of a finite positive `x` (rounded half up on the
/// exact value, as ECMAScript picks the larger candidate) and the decimal exponent `e` of the
/// first digit (`x` is about `d.ddd × 10^e`).
fn sig_digits(x: f64, n: usize) -> (Vec<u8>, i32) {
    // `{:e}` with a long precision is the exact expansion (at most 767 significant digits)
    let exact = format!("{:.800e}", x);
    let (mant, exp) = exact.split_once('e').unwrap_or((&exact, "0"));
    let mut e: i32 = exp.parse().unwrap_or(0);
    let all: Vec<u8> = mant.bytes().filter(u8::is_ascii_digit).collect();
    let mut digs: Vec<u8> = all.iter().copied().take(n).collect();
    digs.resize(n, b'0');
    if all.get(n).is_some_and(|c| *c >= b'5') {
        let mut i = n;
        loop {
            if i == 0 {
                // 99.9 → 100: one more digit before the point
                digs.insert(0, b'1');
                digs.pop();
                e += 1;
                break;
            }
            i -= 1;
            if digs[i] == b'9' {
                digs[i] = b'0';
            } else {
                digs[i] += 1;
                break;
            }
        }
    }
    (digs, e)
}

fn exp_text(digs: &[u8], e: i32) -> String {
    let d = std::str::from_utf8(digs).unwrap_or("0");
    let sign = if e < 0 { '-' } else { '+' };
    if d.len() == 1 {
        format!("{d}e{sign}{}", e.abs())
    } else {
        format!("{}.{}e{sign}{}", &d[..1], &d[1..], e.abs())
    }
}

/// `x.toExponential(digits)`; `digits` is -1 when left out (as many digits as it takes).
#[no_mangle]
pub extern "C" fn marmot_float_to_exponential(x: i64, digits: i64) -> V {
    let x = fl(x);
    if !(-1..=100).contains(&digits) {
        panic_msg("RangeError: toExponential() argument must be between 0 and 100");
    }
    if !x.is_finite() {
        return new_str(js_num(x));
    }
    let sign = if x < 0.0 { "-" } else { "" };
    let a = x.abs();
    let body = if a == 0.0 {
        exp_text(&vec![b'0'; if digits < 0 { 1 } else { digits as usize + 1 }], 0)
    } else if digits < 0 {
        // the shortest digits that read back as the same number
        let short = format!("{a:e}");
        let (mant, exp) = short.split_once('e').unwrap_or((&short, "0"));
        let digs: Vec<u8> = mant.bytes().filter(u8::is_ascii_digit).collect();
        exp_text(&digs, exp.parse().unwrap_or(0))
    } else {
        let (digs, e) = sig_digits(a, digits as usize + 1);
        exp_text(&digs, e)
    };
    new_str(format!("{sign}{body}"))
}

/// `x.toPrecision(p)`; `p` is -1 when left out (the same as `toString()`).
#[no_mangle]
pub extern "C" fn marmot_float_to_precision(x: i64, p: i64) -> V {
    let x = fl(x);
    if p == -1 || !x.is_finite() {
        return new_str(js_num(x));
    }
    if !(1..=100).contains(&p) {
        panic_msg("RangeError: toPrecision() argument must be between 1 and 100");
    }
    let n = p as usize;
    let sign = if x < 0.0 { "-" } else { "" };
    let a = x.abs();
    if a == 0.0 {
        return new_str(if n == 1 { "0".to_string() } else { format!("0.{}", "0".repeat(n - 1)) });
    }
    let (digs, e) = sig_digits(a, n);
    let d = std::str::from_utf8(&digs).unwrap_or("0");
    let body = if e < -6 || e >= p as i32 {
        exp_text(&digs, e)
    } else if e == p as i32 - 1 {
        d.to_string()
    } else if e >= 0 {
        format!("{}.{}", &d[..e as usize + 1], &d[e as usize + 1..])
    } else {
        format!("0.{}{d}", "0".repeat((-(e + 1)) as usize))
    };
    new_str(format!("{sign}{body}"))
}

/// `x.toString(radix)` on a number, exactly V8's algorithm (`DoubleToRadixCString`): fraction
/// digits only as far as the double's precision, rounded to even.
fn to_radix(value: f64, radix: i64) -> String {
    if !(2..=36).contains(&radix) {
        panic_msg("RangeError: toString() radix must be between 2 and 36");
    }
    if radix == 10 || !value.is_finite() || value == 0.0 {
        return js_num(value);
    }
    let radix = radix as u32;
    const CHARS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let negative = value < 0.0;
    let value = value.abs();
    let mut integer = value.floor();
    let mut fraction = value - integer;
    // only the digits the double can tell apart
    let mut delta = 0.5 * (f64::from_bits(value.to_bits() + 1) - value);
    delta = delta.max(f64::from_bits(1));
    let mut frac_digits: Vec<u8> = Vec::new();
    if fraction >= delta {
        loop {
            fraction *= f64::from(radix);
            delta *= f64::from(radix);
            let digit = fraction as u32;
            frac_digits.push(CHARS[digit as usize]);
            fraction -= f64::from(digit);
            if (fraction > 0.5 || (fraction == 0.5 && digit & 1 == 1)) && fraction + delta > 1.0 {
                // round up, carrying back through the digits already written
                loop {
                    let Some(c) = frac_digits.pop() else {
                        integer += 1.0;
                        break;
                    };
                    let dv = if c > b'9' { u32::from(c - b'a') + 10 } else { u32::from(c - b'0') };
                    if dv + 1 < radix {
                        frac_digits.push(CHARS[dv as usize + 1]);
                        break;
                    }
                }
                break;
            }
            if fraction < delta {
                break;
            }
        }
    }
    // integer digits; digits beyond the double's precision are zeros
    let mut int_digits: Vec<u8> = Vec::new();
    // V8 fills digits beyond the double's precision in a way a power-of-two radix does not
    // meet (it is exact there); for other radixes stop instead of printing a different text
    if integer >= 9007199254740992.0 && !radix.is_power_of_two() {
        panic_msg("RangeError: toString(radix) of a number beyond 2^53 is supported only for radix 2, 4, 8, 16 and 32");
    }
    loop {
        let rem = integer % f64::from(radix);
        int_digits.push(CHARS[rem as usize]);
        integer = (integer - rem) / f64::from(radix);
        if integer <= 0.0 {
            break;
        }
    }
    let mut out = String::new();
    if negative {
        out.push('-');
    }
    out.extend(int_digits.iter().rev().map(|c| *c as char));
    if !frac_digits.is_empty() {
        out.push('.');
        out.extend(frac_digits.iter().map(|c| *c as char));
    }
    out
}

#[no_mangle]
pub extern "C" fn marmot_float_to_radix(x: i64, radix: i64) -> V {
    new_str(to_radix(fl(x), radix))
}

#[no_mangle]
pub extern "C" fn marmot_int_to_radix(x: i64, radix: i64) -> V {
    new_str(to_radix(x as f64, radix))
}

/// TS `s.length`: UTF-16 code units.
#[no_mangle]
pub extern "C" fn marmot_str_utf16_len(a: V) -> i64 {
    units(a).len() as i64
}

#[no_mangle]
pub extern "C" fn marmot_str_len(a: V) -> i64 {
    s(a).chars().count() as i64
}

#[no_mangle]
pub extern "C" fn marmot_str_chars(a: V) -> V {
    str_array(s(a).chars().map(String::from).collect())
}

/// `str.compare(a, b)`: UTF-16 unit order, the order of TS's `a < b` and of `toSorted()`
/// (it differs from code point order only for characters past U+FFFF against U+E000–U+FFFF).
#[no_mangle]
pub extern "C" fn marmot_str_compare(a: V, b: V) -> i64 {
    match s(a).encode_utf16().cmp(s(b).encode_utf16()) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    }
}

#[no_mangle]
pub extern "C" fn marmot_str_strip_prefix(a: V, p: V) -> V {
    match s(a).strip_prefix(s(p)) {
        Some(r) => some(new_str(r.to_string()), true),
        None => none(),
    }
}

#[no_mangle]
pub extern "C" fn marmot_str_strip_suffix(a: V, p: V) -> V {
    match s(a).strip_suffix(s(p)) {
        Some(r) => some(new_str(r.to_string()), true),
        None => none(),
    }
}

#[no_mangle]
pub extern "C" fn marmot_str_slice(a: V, start: i64, end: i64) -> V {
    let cs: Vec<char> = s(a).chars().collect();
    let n = cs.len() as i64;
    let from = start.clamp(0, n);
    let to = end.clamp(from, n);
    new_str(cs[from as usize..to as usize].iter().collect())
}

fn is_digits(x: &str) -> bool {
    !x.is_empty() && x.bytes().all(|b| b.is_ascii_digit())
}

#[no_mangle]
pub extern "C" fn marmot_to_int(a: V) -> V {
    let x = s(a);
    if !is_digits(x.strip_prefix('-').unwrap_or(x)) {
        return none();
    }
    match x.parse::<i64>() {
        Ok(n) if exact_int(n) => some(n, false),
        _ => none(),
    }
}

// ---------- Number(s), parseFloat, parseInt (ECMAScript, with V8's choices where it may choose) ----------

/// The value of the digits `ds` (each below `radix`, a power of two), rounded to nearest, ties to
/// even, as the specification asks for radix 2, 4, 8, 16 and 32.
fn pow2_digits(ds: &[u32], radix: u32) -> f64 {
    let bits = radix.trailing_zeros();
    let ds = &ds[ds.iter().position(|d| *d != 0).unwrap_or(ds.len())..];
    // the first 128 bits exactly; a sticky last bit for whatever follows
    let (mut top, mut used, mut sticky, mut rest) = (0u128, 0u32, false, 0i32);
    for d in ds {
        for b in (0..bits).rev() {
            let bit = (d >> b) & 1;
            if used == 0 && bit == 0 {
                continue;
            }
            if used < 127 {
                top = (top << 1) | u128::from(bit);
                used += 1;
            } else {
                sticky |= bit == 1;
                rest += 1;
            }
        }
    }
    if sticky {
        top = (top << 1) | 1;
        rest -= 1;
    }
    (top as f64) * 2f64.powi(rest)
}

/// V8's loop for other radixes (parts of at most 32 bits, joined with doubles; the
/// specification allows an approximation there).
fn generic_digits(ds: &[u32], radix: u32) -> f64 {
    const MAX_MULTIPLIER: u32 = 0xFFFF_FFFF / 36;
    let (mut result, mut i) = (0f64, 0);
    while i < ds.len() {
        let (mut part, mut multiplier) = (0u32, 1u32);
        while i < ds.len() {
            let m = multiplier * radix;
            if m > MAX_MULTIPLIER {
                break;
            }
            part = part * radix + ds[i];
            multiplier = m;
            i += 1;
        }
        result = result * f64::from(multiplier) + f64::from(part);
    }
    result
}

/// The digits of `s` from the start that are below `radix`.
fn radix_digits(s: &str, radix: u32) -> Vec<u32> {
    s.chars().map_while(|c| c.to_digit(36).filter(|d| *d < radix)).collect()
}

fn int_value(text: &str, ds: &[u32], radix: u32) -> f64 {
    match radix {
        // V8 reads at most 310 decimal digits (more is Infinity anyway) and rounds correctly
        10 => text[..ds.len().min(310)].parse::<f64>().unwrap_or(f64::NAN),
        2 | 4 | 8 | 16 | 32 => pow2_digits(ds, radix),
        _ => generic_digits(ds, radix),
    }
}

/// The longest prefix of `s` that is a StrDecimalLiteral without sign: its length.
fn decimal_prefix(s: &str) -> usize {
    if s.starts_with("Infinity") {
        return 8;
    }
    let b = s.as_bytes();
    let digits = |mut i: usize| {
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        i
    };
    let int_end = digits(0);
    let mut end = int_end;
    if end < b.len() && b[end] == b'.' {
        let frac_end = digits(end + 1);
        if int_end > 0 || frac_end > end + 1 {
            end = frac_end;
        }
    }
    if end == 0 || (end == 1 && b[0] == b'.') {
        return 0;
    }
    if end < b.len() && (b[end] == b'e' || b[end] == b'E') {
        let mut j = end + 1;
        if j < b.len() && (b[j] == b'+' || b[j] == b'-') {
            j += 1;
        }
        let k = digits(j);
        if k > j {
            end = k;
        }
    }
    end
}

/// A StrDecimalLiteral read as Rust does (correctly rounded); "Infinity" by name.
fn decimal_value(t: &str) -> f64 {
    if t == "Infinity" {
        f64::INFINITY
    } else {
        t.parse::<f64>().unwrap_or(f64::NAN)
    }
}

/// `Number(s)` (StringToNumber): white space around, then empty (0), `0x`/`0o`/`0b` digits, or a
/// signed decimal literal; anything else is NaN.
#[no_mangle]
pub extern "C" fn marmot_str_to_number(a: V) -> i64 {
    let t = s(a).trim_matches(js_space);
    let x = if t.is_empty() {
        0.0
    } else if let Some((radix, body)) = [("0x", 16), ("0X", 16), ("0o", 8), ("0O", 8), ("0b", 2), ("0B", 2)]
        .iter()
        .find_map(|(p, r)| t.strip_prefix(p).map(|b| (*r, b)))
    {
        let ds = radix_digits(body, radix);
        if ds.is_empty() || ds.len() != body.len() {
            f64::NAN
        } else {
            pow2_digits(&ds, radix)
        }
    } else {
        let (neg, body) = match t.as_bytes()[0] {
            b'-' => (true, &t[1..]),
            b'+' => (false, &t[1..]),
            _ => (false, t),
        };
        if decimal_prefix(body) != body.len() || body.is_empty() {
            f64::NAN
        } else {
            let v = decimal_value(body);
            if neg {
                -v
            } else {
                v
            }
        }
    };
    x.to_bits() as i64
}

/// `parseFloat(s)`: white space before, then the longest decimal literal prefix; else NaN.
#[no_mangle]
pub extern "C" fn marmot_parse_float(a: V) -> i64 {
    let t = s(a).trim_start_matches(js_space);
    let (neg, body) = match t.as_bytes().first() {
        Some(b'-') => (true, &t[1..]),
        Some(b'+') => (false, &t[1..]),
        _ => (false, t),
    };
    let n = decimal_prefix(body);
    let x = if n == 0 { f64::NAN } else { decimal_value(&body[..n]) };
    (if neg { -x } else { x }).to_bits() as i64
}

/// `parseInt(s, radix)`: `radix` is the double the program gave (NaN when it gave none).
#[no_mangle]
pub extern "C" fn marmot_parse_int(a: V, radix: i64) -> i64 {
    let t = s(a).trim_start_matches(js_space);
    let (neg, mut body) = match t.as_bytes().first() {
        Some(b'-') => (true, &t[1..]),
        Some(b'+') => (false, &t[1..]),
        _ => (false, t),
    };
    let r = i64::from(to_int32(radix));
    let mut strip = true;
    let mut r = if r != 0 {
        if !(2..=36).contains(&r) {
            return f64::NAN.to_bits() as i64;
        }
        strip = r == 16;
        r as u32
    } else {
        10
    };
    if strip {
        if let Some(b) = body.strip_prefix("0x").or_else(|| body.strip_prefix("0X")) {
            body = b;
            r = 16;
        }
    }
    let ds = radix_digits(body, r);
    if ds.is_empty() {
        return f64::NAN.to_bits() as i64;
    }
    let x = int_value(body, &ds, r);
    (if neg { -x } else { x }).to_bits() as i64
}

/// `str.toFloat`: `-?\d+(\.\d+)?([eE][+-]?\d+)?` only.
#[no_mangle]
pub extern "C" fn marmot_str_to_float(a: V) -> V {
    let x = s(a);
    let body = x.strip_prefix('-').unwrap_or(x);
    let (num, exp) = match body.find(['e', 'E']) {
        Some(i) => (&body[..i], Some(&body[i + 1..])),
        None => (body, None),
    };
    let (int, frac) = match num.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (num, None),
    };
    let exp_ok = exp.is_none_or(|e| is_digits(e.strip_prefix(['+', '-']).unwrap_or(e)));
    if !is_digits(int) || !frac.is_none_or(is_digits) || !exp_ok {
        return none();
    }
    let v: f64 = x.parse().unwrap_or(f64::NAN);
    if v.is_finite() {
        some((if v == 0.0 { 0.0f64 } else { v }).to_bits() as i64, false)
    } else {
        none()
    }
}

#[no_mangle]
pub extern "C" fn marmot_str_from_int(n: i64) -> V {
    new_str(int_text(n))
}

#[no_mangle]
pub extern "C" fn marmot_str_from_float(x: i64) -> V {
    new_str(js_num(f64::from_bits(x as u64)))
}

#[no_mangle]
pub extern "C" fn marmot_float_to_int(x: i64) -> V {
    let f = f64::from_bits(x as u64);
    if f.fract() == 0.0 && (-INT_LIMIT..INT_LIMIT).contains(&f) {
        some(f as i64, false)
    } else {
        none()
    }
}

/// ECMAScript ToIntegerOrInfinity of a number for an integer position of a built-in method
/// (`s.slice(1.7)`): NaN is 0, fractions go toward 0, the infinities saturate.
#[no_mangle]
pub extern "C" fn marmot_num_to_integer(x: i64) -> i64 {
    let f = f64::from_bits(x as u64);
    if f.is_nan() {
        0
    } else {
        f.trunc() as i64
    }
}

/// A number used as an array index (`xs[i]`): the index when it is an integer from 0 up
/// (`-0` is `0`), else -1 (no element: TS reads a property that is not there, `undefined`).
#[no_mangle]
pub extern "C" fn marmot_num_index(x: i64) -> i64 {
    let f = f64::from_bits(x as u64);
    if f.fract() == 0.0 && (0.0..INT_LIMIT).contains(&f) {
        f as i64
    } else {
        -1
    }
}

/// The integer bound of `for (let i = a; i < x; i++)` with a number `x`: the loop runs while
/// `i < ceil(x)`; NaN runs no round, +Infinity runs until `i` leaves the exact integers.
#[no_mangle]
pub extern "C" fn marmot_num_ceil(x: i64) -> i64 {
    let f = f64::from_bits(x as u64);
    if f.is_nan() {
        i64::MIN
    } else {
        f.ceil() as i64
    }
}

/// ECMAScript ToInt32 of a number (bits of an f64).
fn to_int32(x: i64) -> i32 {
    let f = f64::from_bits(x as u64);
    if !f.is_finite() {
        return 0;
    }
    // the integer part modulo 2^32 (|f| < 2^63 fits i64 exactly; larger ones are multiples of 2^32)
    let t = f.trunc();
    if t.abs() >= 9.2e18 {
        return 0;
    }
    (t as i64) as i32
}

/// `a & b`, `a | b`, `a ^ b`, `a << b`, `a >> b`, `a >>> b` (op 0..5) and `~a` (op 6) on numbers.
#[no_mangle]
pub extern "C" fn marmot_bit(op: i64, a: i64, b: i64) -> i64 {
    let (x, y) = (to_int32(a), to_int32(b));
    let s = (y as u32) & 31;
    match op {
        0 => i64::from(x & y),
        1 => i64::from(x | y),
        2 => i64::from(x ^ y),
        3 => i64::from(x.wrapping_shl(s)),
        4 => i64::from(x >> s),
        5 => i64::from((x as u32) >> s),
        _ => i64::from(!x),
    }
}

/// JS truthiness of a number: not 0 and not NaN.
#[no_mangle]
pub extern "C" fn marmot_num_truthy(x: i64) -> i64 {
    let f = f64::from_bits(x as u64);
    i64::from(f != 0.0 && !f.is_nan())
}

/// JS `%` on numbers.
#[no_mangle]
pub extern "C" fn marmot_fmod(a: i64, b: i64) -> i64 {
    (f64::from_bits(a as u64) % f64::from_bits(b as u64)).to_bits() as i64
}

#[no_mangle]
pub extern "C" fn marmot_note_reuse() {
    REUSED.fetch_add(1, Ordering::Relaxed);
}

// ---------- decimal (exact; i128 units, beyond that the program stops) ----------

fn d<'a>(p: V) -> &'a DecObj {
    live(p);
    // SAFETY: p is a live decimal.
    unsafe { &*(p as *const DecObj) }
}

fn new_dec(units: i128, scale: i64) -> V {
    new_obj(DecObj { tag: T_DEC, units, scale })
}

const DEC_RANGE: &str =
    "decimal out of range (38 digits; each dec.mul adds the factors' decimal places: round with dec.round(d, places))";

fn pow10(n: i64) -> i128 {
    u32::try_from(n).ok().and_then(|n| 10i128.checked_pow(n)).unwrap_or_else(|| panic_msg(DEC_RANGE))
}

fn checked(x: Option<i128>) -> i128 {
    x.unwrap_or_else(|| panic_msg(DEC_RANGE))
}

fn align(a: &DecObj, b: &DecObj) -> (i128, i128, i64) {
    let sc = a.scale.max(b.scale);
    (checked(a.units.checked_mul(pow10(sc - a.scale))), checked(b.units.checked_mul(pow10(sc - b.scale))), sc)
}

fn parse_dec(x: &str) -> Option<(i128, i64)> {
    let neg = x.starts_with('-');
    let body = x.strip_prefix('-').unwrap_or(x);
    let (int, frac) = match body.split_once('.') {
        Some((i, f)) => (i, f),
        None => (body, ""),
    };
    if !is_digits(int) || (body.contains('.') && !is_digits(frac)) {
        return None;
    }
    let units: i128 = format!("{int}{frac}").parse().unwrap_or_else(|_| panic_msg(DEC_RANGE));
    Some((if neg { -units } else { units }, frac.len() as i64))
}

fn dec_text(p: V) -> String {
    let x = d(p);
    let neg = x.units < 0;
    let digits = format!("{:0>width$}", x.units.unsigned_abs(), width = x.scale as usize + 1);
    let cut = digits.len() - x.scale as usize;
    let frac = if x.scale > 0 { format!(".{}", &digits[cut..]) } else { String::new() };
    format!("{}{}{frac}", if neg { "-" } else { "" }, &digits[..cut])
}

#[no_mangle]
pub extern "C" fn marmot_dec_parse(a: V) -> V {
    match parse_dec(s(a)) {
        Some((u, sc)) => some(new_dec(u, sc), true),
        None => none(),
    }
}

#[no_mangle]
pub extern "C" fn marmot_dec_lit(a: V) -> V {
    match parse_dec(s(a)) {
        Some((u, sc)) => new_dec(u, sc),
        None => panic_msg(&format!("bad decimal literal {}", s(a))),
    }
}

#[no_mangle]
pub extern "C" fn marmot_dec_from_int(n: i64) -> V {
    new_dec(i128::from(n), 0)
}

#[no_mangle]
pub extern "C" fn marmot_dec_add(a: V, b: V) -> V {
    let (x, y, sc) = align(d(a), d(b));
    new_dec(checked(x.checked_add(y)), sc)
}

#[no_mangle]
pub extern "C" fn marmot_dec_sub(a: V, b: V) -> V {
    let (x, y, sc) = align(d(a), d(b));
    new_dec(checked(x.checked_sub(y)), sc)
}

#[no_mangle]
pub extern "C" fn marmot_dec_mul(a: V, b: V) -> V {
    let (x, y) = (d(a), d(b));
    new_dec(checked(x.units.checked_mul(y.units)), x.scale + y.scale)
}

/// `dec.round(d, places)`: exactly `places` decimal places (0 to 38), a half rounded away from
/// zero (2.345 → 2.35, -2.345 → -2.35); more places than `d` has pads with zeros.
#[no_mangle]
pub extern "C" fn marmot_dec_round(a: V, places: i64) -> V {
    if !(0..=38).contains(&places) {
        panic_msg(&format!("dec.round: places must be 0 to 38 (got {places})"));
    }
    let x = d(a);
    if places >= x.scale {
        return new_dec(checked(x.units.checked_mul(pow10(places - x.scale))), places);
    }
    let div = pow10(x.scale - places);
    let (q, r) = (x.units / div, x.units % div);
    // |r| >= div / 2, without overflow: |r| >= div - |r|
    let up = r.unsigned_abs() >= div.unsigned_abs() - r.unsigned_abs();
    let q = if up { q + x.units.signum() } else { q };
    new_dec(q, places)
}

#[no_mangle]
pub extern "C" fn marmot_dec_cmp(a: V, b: V) -> i64 {
    let (x, y, _) = align(d(a), d(b));
    match x.cmp(&y) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    }
}

#[no_mangle]
pub extern "C" fn marmot_dec_to_string(a: V) -> V {
    new_str(dec_text(a))
}

// ---------- arrays ----------

/// Reads array `p` (several may be read at once, even the same one twice).
fn arr<'a>(p: V) -> &'a ArrObj {
    live(p);
    // SAFETY: p is a live array.
    unsafe { &*(p as *const ArrObj) }
}

/// Updates array `p`, which the caller holds alone (made here, or from `make_mut`).
fn arr_mut<'a>(p: V) -> &'a mut ArrObj {
    live(p);
    // SAFETY: p is a live array with a single holder, and no other view of it is alive.
    unsafe { &mut *(p as *mut ArrObj) }
}

fn new_arr(heap: i64, v: Vec<V>) -> V {
    new_obj(ArrObj { tag: T_ARR, heap, v })
}

#[no_mangle]
pub extern "C" fn marmot_arr_new(heap: i64) -> V {
    new_arr(heap, Vec::new())
}

#[no_mangle]
pub extern "C" fn marmot_arr_len(a: V) -> i64 {
    arr(a).v.len() as i64
}

/// Element `i` (in range), borrowed.
#[no_mangle]
pub extern "C" fn marmot_arr_get(a: V, i: i64) -> V {
    arr(a).v[i as usize]
}

/// Consumes `a`: the same array when it is the only reference (reused), else a copy.
fn unique_arr(a: V) -> V {
    make_mut::<ArrObj>(a)
}

/// Consumes `a` and `x`.
#[no_mangle]
pub extern "C" fn marmot_arr_push(a: V, x: V) -> V {
    let a = unique_arr(a);
    arr_mut(a).v.push(x);
    a
}

/// `xs[i] = x` on a local array (value semantics): consumes `a` and `x`. As in TS, `i` may be
/// the length (the value is added at the end); any other position outside the array stops the
/// program (TS would leave holes, or set a property for a negative `i`).
#[no_mangle]
pub extern "C" fn marmot_arr_assign(a: V, i: i64, x: V) -> V {
    let n = arr(a).v.len() as i64;
    if i == n {
        return marmot_arr_push(a, x);
    }
    if !(0..n).contains(&i) {
        panic_msg(&format!("index {i} out of range in xs[i] = x (length {n}; TS would leave holes)"));
    }
    let heap = arr(a).heap == 1;
    let a = unique_arr(a);
    let old = std::mem::replace(&mut arr_mut(a).v[i as usize], x);
    if heap {
        marmot_drop(old);
    }
    a
}

/// `xs.pop()` / `xs.shift()` on a local array: consumes `a`, gives it without its last (first)
/// element; nothing changes when it is empty.
#[no_mangle]
pub extern "C" fn marmot_arr_pop(a: V, first: i64) -> V {
    if arr(a).v.is_empty() {
        return a;
    }
    let heap = arr(a).heap == 1;
    let a = unique_arr(a);
    let v = &mut arr_mut(a).v;
    let gone = if first == 1 { v.remove(0) } else { v.pop().unwrap_or(0) };
    if heap {
        marmot_drop(gone);
    }
    a
}

/// Consumes `a`; borrows `b`.
#[no_mangle]
pub extern "C" fn marmot_arr_extend(a: V, b: V) -> V {
    let a = unique_arr(a);
    let (heap, items) = (arr(b).heap == 1, arr(b).v.clone());
    arr_mut(a).v.extend(items.into_iter().map(|x| dup_if(heap, x)));
    a
}

/// `xs[i]` / `list.get`: `Option<T>`.
#[no_mangle]
pub extern "C" fn marmot_arr_at(a: V, i: i64) -> V {
    let o = arr(a);
    match o.v.get(i as usize) {
        Some(x) if i >= 0 => some(dup_if(o.heap == 1, *x), o.heap == 1),
        _ => none(),
    }
}

/// `list.set`: consumes `a` and `x`; `none()` when `i` is out of range.
#[no_mangle]
pub extern "C" fn marmot_arr_set(a: V, i: i64, x: V) -> V {
    let n = arr(a).v.len() as i64;
    let heap = arr(a).heap == 1;
    if i < 0 || i >= n {
        if heap {
            marmot_drop(x);
        }
        marmot_drop(a);
        return none();
    }
    let a = unique_arr(a);
    let old = std::mem::replace(&mut arr_mut(a).v[i as usize], x);
    if heap {
        marmot_drop(old);
    }
    some(a, true)
}

/// JS `slice(start, end)` (negative positions count from the end).
#[no_mangle]
pub extern "C" fn marmot_arr_slice(a: V, start: i64, end: i64) -> V {
    let o = arr(a);
    let n = o.v.len() as i64;
    let rel = |x: i64| if x < 0 { (n + x).max(0) } else { x.min(n) };
    let (from, to) = (rel(start), rel(end));
    let v = if from < to {
        o.v[from as usize..to as usize].iter().map(|x| dup_if(o.heap == 1, *x)).collect()
    } else {
        Vec::new()
    };
    new_arr(o.heap, v)
}

/// A copy to sort in place (the compiler's merge sort), elements dup'd.
/// `int[]` as `number[]` (borrows `a`): the same numbers as doubles.
#[no_mangle]
pub extern "C" fn marmot_arr_to_floats(a: V) -> V {
    let v = arr(a).v.iter().map(|x| (*x as f64).to_bits() as V).collect();
    new_arr(0, v)
}

/// Each element as TS's ToString writes it (kind 0 int, 1 number, 2 boolean): `xs.join(",")`.
#[no_mangle]
pub extern "C" fn marmot_arr_to_strings(a: V, kind: i64) -> V {
    let v = arr(a)
        .v
        .iter()
        .map(|x| {
            new_str(match kind {
                0 => int_text(*x),
                1 => js_num(f64::from_bits(*x as u64)),
                _ => (if *x != 0 { "true" } else { "false" }).to_string(),
            })
        })
        .collect();
    new_arr(1, v)
}

#[no_mangle]
pub extern "C" fn marmot_arr_copy(a: V) -> V {
    let o = arr(a);
    new_arr(o.heap, o.v.iter().map(|x| dup_if(o.heap == 1, *x)).collect())
}

/// TS `xs.at(i)`: negative counts from the end.
#[no_mangle]
pub extern "C" fn marmot_arr_at_js(a: V, i: i64) -> V {
    let n = arr(a).v.len() as i64;
    marmot_arr_at(a, if i < 0 { n + i } else { i })
}

/// `indexOf` (`===`: a float NaN is never found) and `lastIndexOf`; `kind` as `includes`.
#[no_mangle]
pub extern "C" fn marmot_arr_index_of(a: V, x: V, kind: i64, last: i64, from: i64) -> i64 {
    let same = |y: &V| match kind {
        1 => fl(*y) == fl(x),
        2 => s(*y) == s(x),
        _ => *y == x,
    };
    let v = &arr(a).v;
    let n = v.len() as i64;
    if last != 0 {
        // lastIndexOf(x, from): from counts back from the end when negative; default n - 1
        let k = if from < 0 { n + from } else { from.min(n - 1) };
        if k < 0 {
            return -1;
        }
        v[..=k as usize].iter().rposition(same).map_or(-1, |i| i as i64)
    } else {
        let k = relative(from, v.len());
        v[k..].iter().position(same).map_or(-1, |i| (i + k) as i64)
    }
}

#[no_mangle]
pub extern "C" fn marmot_arr_reversed(a: V) -> V {
    let o = arr(a);
    new_arr(o.heap, o.v.iter().rev().map(|x| dup_if(o.heap == 1, *x)).collect())
}

/// TS `xs.with(i, x)`: a copy with one element replaced; an index out of range stops.
#[no_mangle]
pub extern "C" fn marmot_arr_with(a: V, i: i64, x: V) -> V {
    let o = arr(a);
    let n = o.v.len() as i64;
    let k = if i < 0 { n + i } else { i };
    if k < 0 || k >= n {
        panic_msg("RangeError: with() index out of range");
    }
    let h = o.heap == 1;
    new_arr(o.heap, o.v.iter().enumerate().map(|(j, y)| dup_if(h, if j as i64 == k { x } else { *y })).collect())
}

/// `toSorted()` of a string array: UTF-16 code unit order, stable.
#[no_mangle]
pub extern "C" fn marmot_arr_sorted_str(a: V) -> V {
    let c = marmot_arr_copy(a);
    arr_mut(c).v.sort_by(|x, y| s(*x).encode_utf16().cmp(s(*y).encode_utf16()));
    c
}

/// `flat()` of an array of arrays (depth 1); `heap` says whether the inner elements are values on the heap.
#[no_mangle]
pub extern "C" fn marmot_arr_flat(a: V, heap: i64) -> V {
    let items = arr(a).v.iter().flat_map(|inner| arr(*inner).v.iter().map(|x| dup_if(heap == 1, *x))).collect();
    new_arr(heap, items)
}

/// `toSpliced(start, deleteCount, ...items)` with the items as an array (borrowed).
#[no_mangle]
pub extern "C" fn marmot_arr_spliced(a: V, start: i64, del: i64, items: V) -> V {
    let o = arr(a);
    let h = o.heap == 1;
    let n = o.v.len();
    let from = relative(start, n);
    let to = from + (del.max(0) as u64).min((n - from) as u64) as usize;
    let out = o.v[..from].iter().chain(arr(items).v.iter()).chain(o.v[to..].iter()).map(|x| dup_if(h, *x)).collect();
    new_arr(o.heap, out)
}

/// Overwrites element `i` without touching reference counts (sorting moves values).
#[no_mangle]
pub extern "C" fn marmot_arr_put(a: V, i: i64, x: V) {
    arr_mut(a).v[i as usize] = x;
}

#[no_mangle]
pub extern "C" fn marmot_arr_join(a: V, sep: V) -> V {
    let items: Vec<&str> = arr(a).v.iter().map(|x| s(*x)).collect();
    new_str(items.join(s(sep)))
}

/// `includes` on primitives: kind 0 raw bits, 1 float, 2 string.
#[no_mangle]
pub extern "C" fn marmot_arr_includes(a: V, x: V, kind: i64, from: i64) -> i64 {
    let v = &arr(a).v;
    i64::from(v[relative(from, v.len())..].iter().any(|y| match kind {
        1 => {
            f64::from_bits(*y as u64) == f64::from_bits(x as u64)
                || (f64::from_bits(*y as u64).is_nan() && f64::from_bits(x as u64).is_nan())
        }
        2 => s(*y) == s(x),
        _ => *y == x,
    }))
}

#[no_mangle]
pub extern "C" fn marmot_range(a: i64, b: i64) -> V {
    // every element is an int TS holds exactly: none past ±2^53 (consecutive integers there
    // are not all doubles)
    if a < b && i128::from(b) - i128::from(a) == 1 {
        marmot_int_exact(a);
    } else if a < b {
        // two neighbours past ±2^53 include an odd number, which no double holds
        marmot_int_exact(a.max(-(1 << 53) - 1));
        marmot_int_exact((b - 1).min((1 << 53) + 1));
    }
    new_arr(0, if a < b { (a..b).collect() } else { Vec::new() })
}

// ---------- maps (insertion order) ----------

/// Reads Map `p` (several may be read at once, even the same one twice).
fn map<'a>(p: V) -> &'a MapObj {
    live(p);
    // SAFETY: p is a live Map.
    unsafe { &*(p as *const MapObj) }
}

/// Updates Map `p`, which the caller holds alone (made here, or from `make_mut`).
fn map_mut<'a>(p: V) -> &'a mut MapObj {
    live(p);
    // SAFETY: p is a live Map with a single holder, and no other view of it is alive.
    unsafe { &mut *(p as *mut MapObj) }
}

#[no_mangle]
pub extern "C" fn marmot_map_new(skeys: i64, heap: i64) -> V {
    new_obj(MapObj {
        tag: T_MAP,
        skeys,
        heap,
        keys: Vec::new(),
        vals: Vec::new(),
        ints: HashMap::new(),
        strs: HashMap::new(),
    })
}

fn map_find(m: &MapObj, k: V) -> Option<usize> {
    if m.skeys == 1 {
        m.strs.get(s(k)).copied()
    } else {
        m.ints.get(&num_key(m, k)).copied()
    }
}

/// A double key as SameValueZero sees it: -0 is +0 (as `Map.prototype.set` stores it) and every
/// NaN is the same key.
fn num_key(m: &MapObj, k: V) -> V {
    if m.skeys != 2 {
        return k;
    }
    let x = f64::from_bits(k as u64);
    if x == 0.0 {
        0
    } else if x.is_nan() {
        f64::NAN.to_bits() as i64
    } else {
        k
    }
}

/// The text of key `k` as a JSON object key.
fn key_text(o: &MapObj, k: V) -> String {
    match o.skeys {
        1 => s(k).to_string(),
        2 => js_num(f64::from_bits(k as u64)),
        _ => k.to_string(),
    }
}

/// Consumes `m`, `k` and `v`.
#[no_mangle]
pub extern "C" fn marmot_map_set(m: V, k: V, v: V) -> V {
    let m = make_mut::<MapObj>(m);
    map_insert(m, k, v);
    m
}

fn map_insert(m: V, k: V, v: V) {
    let o = map_mut(m);
    let k = num_key(o, k);
    match map_find(o, k) {
        Some(i) => {
            if o.skeys == 1 {
                marmot_drop(k);
            }
            let old = std::mem::replace(&mut o.vals[i], v);
            if o.heap == 1 {
                marmot_drop(old);
            }
        }
        None => {
            let i = o.keys.len();
            if o.skeys == 1 {
                o.strs.insert(s(k).to_string(), i);
            } else {
                o.ints.insert(k, i);
            }
            o.keys.push(k);
            o.vals.push(v);
        }
    }
}

/// `m.delete(k)` on a local Map: consumes `m`, borrows `k`. The other keys keep their order.
#[no_mangle]
pub extern "C" fn marmot_map_delete(m: V, k: V) -> V {
    let Some(i) = map_find(map(m), k) else { return m };
    let m = make_mut::<MapObj>(m);
    let o = map_mut(m);
    let (key, val) = (o.keys.remove(i), o.vals.remove(i));
    if o.skeys == 1 {
        o.strs.remove(s(key));
        o.strs.values_mut().filter(|j| **j > i).for_each(|j| *j -= 1);
        marmot_drop(key);
    } else {
        o.ints.remove(&key);
        o.ints.values_mut().filter(|j| **j > i).for_each(|j| *j -= 1);
    }
    if o.heap == 1 {
        marmot_drop(val);
    }
    m
}

#[no_mangle]
pub extern "C" fn marmot_map_get(m: V, k: V) -> V {
    let o = map(m);
    match map_find(o, k) {
        Some(i) => some(dup_if(o.heap == 1, o.vals[i]), o.heap == 1),
        None => none(),
    }
}

#[no_mangle]
pub extern "C" fn marmot_map_has(m: V, k: V) -> i64 {
    i64::from(map_find(map(m), k).is_some())
}

#[no_mangle]
pub extern "C" fn marmot_map_len(m: V) -> i64 {
    map(m).keys.len() as i64
}

/// Key / value `i`, borrowed.
#[no_mangle]
pub extern "C" fn marmot_map_key(m: V, i: i64) -> V {
    map(m).keys[i as usize]
}

#[no_mangle]
pub extern "C" fn marmot_map_val(m: V, i: i64) -> V {
    map(m).vals[i as usize]
}

/// `new Set(xs)`: borrows `xs`; `kind` is the key kind of `marmot_map_new`.
#[no_mangle]
pub extern "C" fn marmot_set_from(xs: V, kind: i64) -> V {
    let m = marmot_map_new(kind, 0);
    for x in &arr(xs).v {
        map_insert(m, dup_if(kind == 1, *x), 0);
    }
    m
}

#[no_mangle]
pub extern "C" fn marmot_map_keys(m: V) -> V {
    let o = map(m);
    new_arr(i64::from(o.skeys == 1), o.keys.iter().map(|k| dup_if(o.skeys == 1, *k)).collect())
}

#[no_mangle]
pub extern "C" fn marmot_map_values(m: V) -> V {
    let o = map(m);
    new_arr(o.heap, o.vals.iter().map(|v| dup_if(o.heap == 1, *v)).collect())
}

// ---------- type descriptions (equals, json.encode) ----------
// i int, b boolean, f float, s string, l<len>:<text> string literal (json.decode only), d decimal, aT array, mKV Map,
// r<n>: then n × <len>:<name>T record (sorted), u<n>: then n variants, R<k>: named type k.
// The whole description is `T` followed by `|T` for each named type.

#[derive(Clone)]
enum D {
    Int,
    Bool,
    Float,
    Str,
    /// A string literal type (only in `json.decode` descriptions).
    Lit(String),
    Dec,
    Arr(Box<D>),
    Map(Box<D>, Box<D>),
    Rec(Vec<(String, D)>, i64),
    Union(Vec<D>),
    Ref(usize),
}

struct Descs {
    main: D,
    defs: Vec<D>,
}

fn parse_num(b: &[u8], i: &mut usize) -> usize {
    let mut n = 0;
    while *i < b.len() && b[*i].is_ascii_digit() {
        n = n * 10 + usize::from(b[*i] - b'0');
        *i += 1;
    }
    *i += 1; // ':'
    n
}

fn parse_d(b: &[u8], i: &mut usize) -> D {
    let c = b[*i];
    *i += 1;
    match c {
        b'i' => D::Int,
        b'b' => D::Bool,
        b'f' => D::Float,
        b's' => D::Str,
        b'd' => D::Dec,
        b'l' => {
            let len = parse_num(b, i);
            let x = String::from_utf8_lossy(&b[*i..*i + len]).into_owned();
            *i += len;
            D::Lit(x)
        }
        b'a' => D::Arr(Box::new(parse_d(b, i))),
        b'm' => {
            let k = parse_d(b, i);
            D::Map(Box::new(k), Box::new(parse_d(b, i)))
        }
        b'r' => {
            let n = parse_num(b, i);
            let mut fs = Vec::new();
            for _ in 0..n {
                let len = parse_num(b, i);
                let name = String::from_utf8_lossy(&b[*i..*i + len]).into_owned();
                *i += len;
                fs.push((name, parse_d(b, i)));
            }
            let names: Vec<&str> = fs.iter().map(|f| f.0.as_str()).collect();
            let sh = shape(&names);
            D::Rec(fs, sh)
        }
        b'u' => {
            let n = parse_num(b, i);
            D::Union((0..n).map(|_| parse_d(b, i)).collect())
        }
        _ => D::Ref(parse_num(b, i)),
    }
}

thread_local! {
    static DESCS: std::cell::RefCell<HashMap<V, std::rc::Rc<Descs>>> = std::cell::RefCell::new(HashMap::new());
}

fn descs(ptr: V, len: i64) -> std::rc::Rc<Descs> {
    DESCS.with(|c| {
        c.borrow_mut()
            .entry(ptr)
            .or_insert_with(|| {
                let b = bytes(ptr, len).as_bytes();
                let mut i = 0;
                let main = parse_d(b, &mut i);
                let mut defs = Vec::new();
                while i < b.len() {
                    i += 1; // '|'
                    defs.push(parse_d(b, &mut i));
                }
                std::rc::Rc::new(Descs { main, defs })
            })
            .clone()
    })
}

fn deref<'a>(t: &'a D, ds: &'a Descs) -> &'a D {
    match t {
        D::Ref(k) => deref(&ds.defs[*k], ds),
        _ => t,
    }
}

/// The variant of a union that a value is.
fn variant<'a>(vs: &'a [D], v: V, ds: &'a Descs) -> &'a D {
    for x in vs {
        match deref(x, ds) {
            D::Rec(_, sh) if tag(v) == T_REC && rec_shape(v) == *sh => return x,
            D::Str | D::Lit(_) if tag(v) == T_STR => return x,
            _ => {}
        }
    }
    panic_msg("value matches no union variant")
}

fn heap(t: &D, ds: &Descs) -> bool {
    !matches!(deref(t, ds), D::Int | D::Bool | D::Float)
}

fn eq(a: V, b: V, t: &D, ds: &Descs) -> bool {
    match deref(t, ds) {
        D::Int | D::Bool => a == b,
        D::Float => f64::from_bits(a as u64) == f64::from_bits(b as u64),
        D::Str | D::Lit(_) => s(a) == s(b),
        D::Dec => marmot_dec_cmp(a, b) == 0,
        D::Arr(e) => {
            let (x, y) = (&arr(a).v, &arr(b).v);
            x.len() == y.len() && x.iter().zip(y.iter()).all(|(p, q)| eq(*p, *q, e, ds))
        }
        D::Map(_, vt) => {
            let (x, y) = (map(a), map(b));
            x.keys.len() == y.keys.len()
                && (0..x.keys.len()).all(|i| match map_find(y, x.keys[i]) {
                    Some(j) => eq(x.vals[i], y.vals[j], vt, ds),
                    None => false,
                })
        }
        D::Rec(fs, _) => fs.iter().enumerate().all(|(i, (_, ft))| eq(field(a, i), field(b, i), ft, ds)),
        D::Union(vs) => {
            if tag(a) != tag(b) || (tag(a) == T_REC && rec_shape(a) != rec_shape(b)) {
                return false;
            }
            eq(a, b, variant(vs, a, ds), ds)
        }
        D::Ref(_) => false,
    }
}

#[no_mangle]
pub extern "C" fn marmot_equals(a: V, b: V, ptr: V, len: i64) -> i64 {
    let ds = descs(ptr, len);
    i64::from(eq(a, b, &ds.main, &ds))
}

// ---------- JSON ----------
// Json = {kind:"null"} | {kind:"bool",value} | {kind:"number",value} | {kind:"string",value}
//      | {items,kind:"array"} | {fields,kind:"object"}

fn j_null() -> V {
    record(&[("kind", lit("null"), true)])
}
fn j_bool(b: bool) -> V {
    record(&[("kind", lit("bool"), true), ("value", i64::from(b), false)])
}
fn j_num(x: f64) -> V {
    record(&[("kind", lit("number"), true), ("value", x.to_bits() as i64, false)])
}
fn j_str(x: V) -> V {
    record(&[("kind", lit("string"), true), ("value", x, true)])
}
fn j_arr(items: Vec<V>) -> V {
    record(&[("items", new_arr(1, items), true), ("kind", lit("array"), true)])
}
/// An object from (key, Json) pairs in JS property order: array-index keys ascending first.
fn j_obj(pairs: Vec<(String, V)>) -> V {
    let m = marmot_map_new(1, 1);
    for (k, v) in js_order(pairs) {
        map_insert(m, new_str(k), v);
    }
    record(&[("fields", m, true), ("kind", lit("object"), true)])
}

fn array_index(k: &str) -> Option<u32> {
    let n: u32 = k.parse().ok()?;
    (n.to_string() == k && n != u32::MAX).then_some(n)
}

/// JS own-property order; a repeated key keeps its first position and its last value.
fn js_order(pairs: Vec<(String, V)>) -> Vec<(String, V)> {
    let mut out: Vec<(String, V)> = Vec::new();
    for (k, v) in pairs {
        if let Some(slot) = out.iter_mut().find(|p| p.0 == k) {
            marmot_drop(std::mem::replace(&mut slot.1, v));
        } else {
            out.push((k, v));
        }
    }
    let (mut idx, rest): (Vec<_>, Vec<_>) = out.into_iter().partition(|p| array_index(&p.0).is_some());
    idx.sort_by_key(|p| array_index(&p.0));
    idx.extend(rest);
    idx
}

fn encode(v: V, t: &D, ds: &Descs) -> V {
    match deref(t, ds) {
        D::Int => j_num(v as f64),
        D::Float => j_num(f64::from_bits(v as u64)),
        D::Bool => j_bool(v != 0),
        D::Str | D::Lit(_) => {
            marmot_dup(v);
            j_str(v)
        }
        D::Dec => j_str(new_str(dec_text(v))),
        D::Arr(e) => j_arr(arr(v).v.iter().map(|x| encode(*x, e, ds)).collect()),
        D::Map(_, vt) => {
            let o = map(v);
            let pairs = (0..o.keys.len()).map(|i| (key_text(o, o.keys[i]), encode(o.vals[i], vt, ds))).collect();
            j_obj(pairs)
        }
        D::Rec(fs, _) => {
            j_obj(fs.iter().enumerate().map(|(i, (n, ft))| (n.clone(), encode(field(v, i), ft, ds))).collect())
        }
        D::Union(vs) => encode(v, variant(vs, v, ds), ds),
        D::Ref(_) => panic_msg("cannot convert to JSON"),
    }
}

#[no_mangle]
pub extern "C" fn marmot_json_encode(v: V, ptr: V, len: i64) -> V {
    let ds = descs(ptr, len);
    encode(v, &ds.main, &ds)
}

fn j_kind(j: V) -> &'static str {
    // `kind` is field 0 except for array/object, whose field 0 is the items array or fields map.
    let k = if tag(field(j, 0)) == T_STR { field(j, 0) } else { field(j, 1) };
    match s(k) {
        "null" => "null",
        "bool" => "bool",
        "number" => "number",
        "string" => "string",
        "array" => "array",
        _ => "object",
    }
}

fn quote_json(x: &str, out: &mut String) {
    // `JSON.stringify` and serde_json escape a string the same way.
    out.push_str(&serde_json::Value::from(x).to_string());
}

fn stringify(j: V, out: &mut String) {
    match j_kind(j) {
        "null" => out.push_str("null"),
        "bool" => out.push_str(if field(j, 1) != 0 { "true" } else { "false" }),
        "number" => {
            let x = f64::from_bits(field(j, 1) as u64);
            out.push_str(&if x.is_finite() { js_num(x) } else { "null".into() });
        }
        "string" => quote_json(s(field(j, 1)), out),
        "array" => {
            out.push('[');
            for (i, x) in arr(field(j, 0)).v.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                stringify(*x, out);
            }
            out.push(']');
        }
        _ => {
            let m = map(field(j, 0));
            let mut idx: Vec<usize> = (0..m.keys.len()).collect();
            let (mut a, b): (Vec<usize>, Vec<usize>) =
                idx.drain(..).partition(|i| array_index(s(m.keys[*i])).is_some());
            a.sort_by_key(|i| array_index(s(m.keys[*i])));
            out.push('{');
            for (n, i) in a.into_iter().chain(b).enumerate() {
                if n > 0 {
                    out.push(',');
                }
                quote_json(s(m.keys[i]), out);
                out.push(':');
                stringify(m.vals[i], out);
            }
            out.push('}');
        }
    }
}

#[no_mangle]
pub extern "C" fn marmot_json_stringify(j: V) -> V {
    let mut out = String::new();
    stringify(j, &mut out);
    new_str(out)
}

/// A Json value from a parsed `serde_json` value (object keys in JS property order).
fn from_serde(v: serde_json::Value) -> V {
    match v {
        serde_json::Value::Null => j_null(),
        serde_json::Value::Bool(b) => j_bool(b),
        serde_json::Value::Number(n) => j_num(n.as_f64().unwrap_or(f64::NAN)),
        serde_json::Value::String(x) => j_str(new_str(x)),
        serde_json::Value::Array(xs) => j_arr(xs.into_iter().map(from_serde).collect()),
        serde_json::Value::Object(o) => j_obj(o.into_iter().map(|(k, v)| (k, from_serde(v))).collect()),
    }
}

/// `JSON.parse`; any failure is the fixed message `invalid JSON`.
#[no_mangle]
pub extern "C" fn marmot_json_parse(a: V) -> V {
    match serde_json::from_str::<serde_json::Value>(s(a)) {
        Ok(v) => ok(from_serde(v), true),
        Err(_) => err(new_str("invalid JSON".into()), true),
    }
}

#[no_mangle]
pub extern "C" fn marmot_json_get(j: V, key: V) -> V {
    if j_kind(j) == "object" {
        marmot_map_get(field(j, 0), key)
    } else {
        none()
    }
}

// ---------- capabilities ----------

/// TS `outsideRoot`: absolute paths, drive letters and `..` segments leave the working folder.
fn outside_root(p: &str) -> bool {
    let b = p.as_bytes();
    p.starts_with('/')
        || p.starts_with('\\')
        || (b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':')
        || p.split(['/', '\\']).any(|seg| seg == "..")
}

fn fs_err(code: &'static str) -> V {
    err(lit(code), true)
}

#[no_mangle]
pub extern "C" fn marmot_fs_read(_fs: V, path: V) -> V {
    let p = s(path);
    if outside_root(p) {
        return fs_err("OUTSIDE_ROOT");
    }
    let full = std::path::Path::new(p);
    if !full.exists() || full.is_dir() {
        return fs_err("NOT_FOUND");
    }
    match std::fs::read_to_string(full) {
        Ok(t) => ok(new_str(t), true),
        Err(_) => fs_err("IO_ERROR"),
    }
}

#[no_mangle]
pub extern "C" fn marmot_fs_write(_fs: V, path: V, text: V) -> V {
    let p = s(path);
    if outside_root(p) {
        return fs_err("OUTSIDE_ROOT");
    }
    let full = std::path::Path::new(p);
    let made = match full.parent() {
        Some(d) if !d.as_os_str().is_empty() => std::fs::create_dir_all(d),
        _ => Ok(()),
    };
    match made.and_then(|_| std::fs::write(full, s(text))) {
        Ok(()) => ok(s(text).chars().count() as i64, false),
        Err(_) => fs_err("IO_ERROR"),
    }
}

fn walk(abs: &std::path::Path, rel: &str, out: &mut Vec<String>) {
    let Ok(rd) = std::fs::read_dir(abs) else { return };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let child = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
        match e.file_type() {
            Ok(t) if t.is_dir() => walk(&e.path(), &child, out),
            Ok(t) if t.is_file() => out.push(child),
            _ => {}
        }
    }
}

#[no_mangle]
pub extern "C" fn marmot_fs_list(_fs: V, dir: V) -> V {
    let p = s(dir);
    if outside_root(p) {
        return fs_err("OUTSIDE_ROOT");
    }
    let full = std::path::Path::new(if p.is_empty() { "." } else { p });
    if !full.exists() {
        return fs_err("NOT_FOUND");
    }
    if !full.is_dir() {
        return fs_err("NOT_A_DIR");
    }
    let mut out = Vec::new();
    walk(full, "", &mut out);
    out.sort();
    ok(str_array(out), true)
}

#[no_mangle]
pub extern "C" fn marmot_clock_now(_c: V) -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

// ---------- C functions (`declare function name(ffi: Ffi, …)`) ----------

/// A NUL-terminated copy of a string for C (cut at an inner NUL); freed by `marmot_ffi_str_free`
/// after the call. Borrows.
#[no_mangle]
pub extern "C" fn marmot_ffi_str_in(v: V) -> i64 {
    let text = s(v);
    let cut = text.split('\0').next().unwrap_or_default();
    std::ffi::CString::new(cut).map_or(0, |c| c.into_raw() as i64)
}

#[no_mangle]
pub extern "C" fn marmot_ffi_str_free(p: i64) {
    if p != 0 {
        // SAFETY: `p` came from `CString::into_raw` in `marmot_ffi_str_in`, freed once.
        drop(unsafe { std::ffi::CString::from_raw(p as *mut std::ffi::c_char) });
    }
}

/// A string from a C function's `const char*` result (copied; the C side keeps its memory;
/// NULL is `""`, bytes that are not UTF-8 become U+FFFD).
#[no_mangle]
pub extern "C" fn marmot_ffi_str_out(p: i64) -> V {
    if p == 0 {
        return new_str(String::new());
    }
    // SAFETY: a C function declared to return `string` returns a NUL-terminated `const char*`.
    let c = unsafe { std::ffi::CStr::from_ptr(p as *const std::ffi::c_char) };
    new_str(c.to_string_lossy().into_owned())
}

/// `log.info(message)` (and `warn`, `error`): one line `level: message` on stderr. Borrows.
fn log_line(level: &str, msg: V) -> i64 {
    let mut err = std::io::stderr().lock();
    let _ = writeln!(err, "{level}: {}", s(msg));
    0
}

#[no_mangle]
pub extern "C" fn marmot_log_info(_l: V, msg: V) -> i64 {
    log_line("info", msg)
}

#[no_mangle]
pub extern "C" fn marmot_log_warn(_l: V, msg: V) -> i64 {
    log_line("warn", msg)
}

#[no_mangle]
pub extern "C" fn marmot_log_error(_l: V, msg: V) -> i64 {
    log_line("error", msg)
}

/// `rand.uuid()`: a random version-4 UUID (`uuid` crate, operating-system randomness).
#[no_mangle]
pub extern "C" fn marmot_rand_uuid(_r: V) -> V {
    new_str(uuid::Uuid::new_v4().to_string())
}

thread_local! {
    /// Keeps version-7 UUIDs of the same millisecond in order (a counter after the time).
    static UUID7: uuid::ContextV7 = const { uuid::ContextV7::new() };
}

/// `rand.uuidV7(clock)`: a version-7 UUID (RFC 9562): the clock's milliseconds first, then a
/// counter and random bits, so later ids sort after earlier ones as text.
#[no_mangle]
pub extern "C" fn marmot_rand_uuid_v7(_r: V, clock: V) -> V {
    let ms = marmot_clock_now(clock).max(0) as u64;
    let id = UUID7.with(|c| {
        let ts = uuid::Timestamp::from_unix(c, ms / 1000, ((ms % 1000) * 1_000_000) as u32);
        uuid::Uuid::new_v7(ts)
    });
    new_str(id.to_string())
}

/// TS `parseArgv`: `--name value` / `--name=value` flags, the rest positional.
#[no_mangle]
pub extern "C" fn marmot_cli(_argc: i64, _argv: i64) -> V {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let args = marmot_arr_new(1);
    let flags = marmot_map_new(1, 1);
    let mut i = 0;
    while i < argv.len() {
        let a = &argv[i];
        if let Some(rest) = a.strip_prefix("--") {
            match rest.split_once('=') {
                Some((k, v)) => map_insert(flags, new_str(k.into()), new_str(v.into())),
                None => {
                    map_insert(flags, new_str(rest.into()), new_str(argv.get(i + 1).cloned().unwrap_or_default()));
                    i += 1;
                }
            }
        } else {
            arr_mut(args).v.push(new_str(a.clone()));
        }
        i += 1;
    }
    record(&[("args", args, true), ("flags", flags, true)])
}

/// Writes an `Exit` record's output, drops it, and returns its code.
#[no_mangle]
pub extern "C" fn marmot_cli_exit(e: V) -> i64 {
    if let Some(code) = uncaught_exit() {
        return code;
    }
    // Exit = { code, stderr, stdout } in field order.
    let code = field(e, 0);
    print!("{}", s(field(e, 2)));
    let _ = std::io::stdout().flush();
    eprint!("{}", s(field(e, 1)));
    marmot_drop(e);
    code
}

// ---------- regular expressions (ECMAScript, `regress`) ----------

thread_local! {
    static REGEXES: std::cell::RefCell<HashMap<V, std::rc::Rc<regress::Regex>>> = std::cell::RefCell::new(HashMap::new());
}

/// The pattern as JS reads it without the `u` flag: a character past U+FFFF is two UTF-16 units,
/// so `😀+` repeats only the second half and `[😀]` holds two units, as in JS. (`regress` joins
/// `\uD83D\uDE00` back into one character, so the halves are kept apart: `(?:\uD83D)\uDE00`
/// outside a class, low half first inside one — a class is a set.)
fn pattern16(p: &str) -> String {
    let mut out = String::with_capacity(p.len());
    let (mut escaped, mut class) = (false, false);
    for c in p.chars() {
        if u32::from(c) > 0xFFFF {
            let mut pair = [0u16; 2];
            c.encode_utf16(&mut pair);
            if escaped {
                // `\😀` (an identity escape of the first half): drop the backslash already written
                out.pop();
            }
            if class {
                out.push_str(&format!("\\u{:04X}\\u{:04X}", pair[1], pair[0]));
            } else {
                out.push_str(&format!("(?:\\u{:04X})\\u{:04X}", pair[0], pair[1]));
            }
            escaped = false;
            continue;
        }
        out.push(c);
        if !escaped && c == '[' {
            class = true;
        } else if !escaped && c == ']' {
            class = false;
        }
        escaped = c == '\\' && !escaped;
    }
    out
}

/// The compiled literal `/pattern/` (cached by the address of its bytes).
fn regex(ptr: V, len: i64) -> std::rc::Rc<regress::Regex> {
    REGEXES.with(|c| {
        c.borrow_mut()
            .entry(ptr)
            .or_insert_with(|| match regress::Regex::new(&pattern16(bytes(ptr, len))) {
                Ok(r) => std::rc::Rc::new(r),
                Err(e) => panic_msg(&format!("invalid regular expression /{}/: {e}", bytes(ptr, len))),
            })
            .clone()
    })
}

/// `/pattern/.test(s)`. Matching runs over UTF-16 units like JS without the `u` flag (marmot
/// regexes have no flags): `.` and classes see each half of a character past U+FFFF.
#[no_mangle]
pub extern "C" fn marmot_re_test(ptr: V, len: i64, a: V) -> i64 {
    let units: Vec<u16> = s(a).encode_utf16().collect();
    i64::from(regex(ptr, len).find_from_ucs2(&units, 0).next().is_some())
}

/// Whether position `i` of `units` falls between the halves of a surrogate pair.
fn mid_pair(units: &[u16], i: usize) -> bool {
    i > 0 && i < units.len() && (0xD800..0xDC00).contains(&units[i - 1]) && (0xDC00..0xE000).contains(&units[i])
}

/// The string of `units[r]`; stops when `r` cuts a character past U+FFFF in two (JS would give
/// a lone surrogate, which a marmot string cannot hold).
fn piece16(units: &[u16], r: std::ops::Range<usize>) -> V {
    if mid_pair(units, r.start) || mid_pair(units, r.end) {
        let at = if mid_pair(units, r.start) { r.start } else { r.end };
        let c = String::from_utf16_lossy(&units[at - 1..at + 1]);
        cut_pair_check(&c, "s.split(/…/)");
    }
    new_str(String::from_utf16(&units[r]).unwrap_or_default())
}

/// `s.split(/pattern/)`: the ECMAScript algorithm over UTF-16 units (an empty match never
/// splits at the start of a piece; captured groups go into the result, a group that took no
/// part as "").
#[no_mangle]
pub extern "C" fn marmot_re_split(a: V, ptr: V, len: i64) -> V {
    let re = regex(ptr, len);
    let units: Vec<u16> = s(a).encode_utf16().collect();
    let mut out: Vec<V> = Vec::new();
    if units.is_empty() {
        if re.find_from_ucs2(&units, 0).next().is_none() {
            out.push(new_str(String::new()));
        }
        return new_arr(1, out);
    }
    let (mut p, mut q) = (0usize, 0usize);
    while q < units.len() {
        let Some(m) = re.find_from_ucs2(&units, q).next() else { break };
        let (start, end) = (m.start(), m.end());
        if start >= units.len() {
            break;
        }
        if end == p {
            q = start + 1;
            continue;
        }
        out.push(piece16(&units, p..start));
        for g in m.groups().skip(1) {
            out.push(g.map(|r| piece16(&units, r)).unwrap_or_else(|| new_str(String::new())));
        }
        p = end;
        q = end;
    }
    out.push(piece16(&units, p..units.len()));
    new_arr(1, out)
}

// ---------- network (`net.get`: ureq + rustls) ----------

#[no_mangle]
pub extern "C" fn marmot_net_get(_net: V, url: V) -> V {
    let u = s(url);
    let lower = u.to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return err(lit("INVALID_URL"), true);
    }
    // The pure-Rust `ring` provider (no C toolchain beyond the one Rust uses); it has no
    // post-quantum key exchange, which is why it is marked deprecated.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(10)))
        .http_status_as_error(false)
        .build();
    let agent = ureq::Agent::new_with_config(config);
    let failed = |e: &ureq::Error| {
        err(
            lit(match e {
                ureq::Error::BadUri(_) => "INVALID_URL",
                ureq::Error::Timeout(_) => "TIMEOUT",
                _ => "NETWORK_ERROR",
            }),
            true,
        )
    };
    match agent.get(u).call() {
        Ok(mut r) => {
            let status = i64::from(r.status().as_u16());
            match r.body_mut().with_config().limit(u64::MAX).read_to_vec() {
                Ok(b) => {
                    let body = new_str(String::from_utf8_lossy(&b).into_owned());
                    ok(record(&[("body", body, true), ("status", status, false)]), true)
                }
                Err(e) => failed(&e),
            }
        }
        Err(e) => failed(&e),
    }
}

// ---------- database (`db: Db`: SQLite through rusqlite, a table per name) ----------

/// One connection for the whole program; a global (not per thread) so that the HTTP server's
/// replacement worker (after a crash) keeps an in-memory database.
static DB: std::sync::Mutex<Option<rusqlite::Connection>> = std::sync::Mutex::new(None);

type DbGuard = std::sync::MutexGuard<'static, Option<rusqlite::Connection>>;

thread_local! {
    /// While an HTTP request or a worker message runs (a unit): `Some`, holding the database
    /// lock from the unit's first `db` call (which also begins a transaction) to its end.
    static UNIT: std::cell::RefCell<Option<Option<DbGuard>>> = const { std::cell::RefCell::new(None) };
}

/// The locked database: the `--db` flag (a file), else in memory; opened on first use.
fn lock_db() -> DbGuard {
    let mut slot = lock(&DB);
    if slot.is_none() {
        let path = flag("db").unwrap_or_else(|| ":memory:".into());
        match rusqlite::Connection::open(&path) {
            Ok(conn) => *slot = Some(conn),
            Err(e) => {
                drop(slot);
                panic_msg(&format!("cannot open database {path}: {e}"))
            }
        }
    }
    slot
}

/// Runs `f` on the database. In a unit the lock is taken once and kept (with `BEGIN`), so the
/// unit's reads and writes are one transaction that no other request or worker interleaves
/// with: a `get` then `update` cannot lose another request's write. Elsewhere each call
/// locks on its own.
fn with_db<R>(f: impl FnOnce(&rusqlite::Connection) -> rusqlite::Result<R>) -> R {
    let in_unit = UNIT.with(|u| u.borrow().is_some());
    let r = if in_unit {
        let holding = UNIT.with(|u| matches!(&*u.borrow(), Some(Some(_))));
        if !holding {
            let g = lock_db();
            let begun = g.as_ref().map(|c| c.execute_batch("BEGIN"));
            UNIT.with(|u| *u.borrow_mut() = Some(Some(g)));
            if let Some(Err(e)) = begun {
                panic_msg(&format!("database error: {e}"));
            }
        }
        UNIT.with(|u| match &*u.borrow() {
            Some(Some(g)) => match g.as_ref() {
                Some(conn) => f(conn),
                None => Err(rusqlite::Error::InvalidQuery),
            },
            _ => Err(rusqlite::Error::InvalidQuery),
        })
    } else {
        let slot = lock_db();
        let r = match slot.as_ref() {
            Some(conn) => f(conn),
            None => Err(rusqlite::Error::InvalidQuery),
        };
        // Released before a possible crash, so that the next request can still use the database.
        drop(slot);
        r
    };
    r.unwrap_or_else(|e| panic_msg(&format!("database error: {e}")))
}

fn unit_begin() {
    UNIT.with(|u| *u.borrow_mut() = Some(None));
}

/// Ends the unit's transaction: `COMMIT` when `keep`, else `ROLLBACK`; releases the lock.
/// The unit goes on (`still`) or ends.
fn unit_release(keep: bool, still: bool) -> Result<(), String> {
    let held = UNIT.with(|u| {
        let mut u = u.borrow_mut();
        let g = u.as_mut().and_then(Option::take);
        if !still {
            *u = None;
        }
        g
    });
    let Some(g) = held else { return Ok(()) };
    let r = match g.as_ref() {
        Some(conn) => conn.execute_batch(if keep { "COMMIT" } else { "ROLLBACK" }).map_err(|e| e.to_string()),
        None => Ok(()),
    };
    if r.is_err() && keep {
        if let Some(conn) = g.as_ref() {
            let _ = conn.execute_batch("ROLLBACK");
        }
    }
    drop(g);
    r.map_err(|e| format!("database error: {e}"))
}

fn unit_end() -> Result<(), String> {
    unit_release(true, false)
}

/// `table(name)`: the name, checked.
#[no_mangle]
pub extern "C" fn marmot_table(name: V) -> V {
    let n = s(name);
    let mut cs = n.chars();
    let first_ok = cs.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_');
    if !first_ok || !cs.all(|c| c.is_ascii_alphanumeric() || c == '_') {
        panic_msg(&format!("bad table name {n}"));
    }
    marmot_dup(name);
    name
}

fn ensure_table(conn: &rusqlite::Connection, t: &str) -> rusqlite::Result<()> {
    conn.execute(&format!("CREATE TABLE IF NOT EXISTS \"{t}\" (id TEXT PRIMARY KEY, data TEXT NOT NULL)"), [])?;
    Ok(())
}

/// A row read back from its JSON text.
fn decode_row(t: &str, data: &str, ds: &Descs) -> V {
    serde_json::from_str::<serde_json::Value>(data)
        .ok()
        .and_then(|v| decode(&v, &ds.main, ds))
        .unwrap_or_else(|| panic_msg(&format!("bad row in table {t}")))
}

/// (id, JSON text) of a row record.
fn encode_row(row: V, ds: &Descs) -> (String, String) {
    let D::Rec(fs, _) = deref(&ds.main, ds) else { panic_msg("a table row must be a record") };
    let id = fs.iter().position(|(n, _)| n == "id").map(|i| s(field(row, i)).to_string()).unwrap_or_default();
    (id, json_text(row, &ds.main, ds))
}

#[no_mangle]
pub extern "C" fn marmot_db_get(_db: V, t: V, id: V, ptr: V, len: i64) -> V {
    let ds = descs(ptr, len);
    let name = s(t);
    let data: Option<String> = with_db(|c| {
        ensure_table(c, name)?;
        let mut st = c.prepare(&format!("SELECT data FROM \"{name}\" WHERE id = ?1"))?;
        let mut rows = st.query([s(id)])?;
        match rows.next()? {
            Some(r) => Ok(Some(r.get(0)?)),
            None => Ok(None),
        }
    });
    match data {
        Some(d) => some(decode_row(name, &d, &ds), heap(&ds.main, &ds)),
        None => none(),
    }
}

#[no_mangle]
pub extern "C" fn marmot_db_all(_db: V, t: V, ptr: V, len: i64) -> V {
    let ds = descs(ptr, len);
    let name = s(t);
    let rows: Vec<String> = with_db(|c| {
        ensure_table(c, name)?;
        let mut st = c.prepare(&format!("SELECT data FROM \"{name}\" ORDER BY id"))?;
        let rows = st.query_map([], |r| r.get::<_, String>(0))?;
        rows.collect()
    });
    let heap = i64::from(heap(&ds.main, &ds));
    new_arr(heap, rows.iter().map(|d| decode_row(name, d, &ds)).collect())
}

#[no_mangle]
pub extern "C" fn marmot_db_insert(_db: V, t: V, row: V, ptr: V, len: i64) -> V {
    let ds = descs(ptr, len);
    let name = s(t);
    let (id, data) = encode_row(row, &ds);
    let added = with_db(|c| {
        ensure_table(c, name)?;
        let n = c.execute(&format!("INSERT OR IGNORE INTO \"{name}\" (id, data) VALUES (?1, ?2)"), [&id, &data])?;
        Ok(n == 1)
    });
    if !added {
        return err(lit("DUPLICATE_ID"), true);
    }
    marmot_dup(row);
    ok(row, true)
}

#[no_mangle]
pub extern "C" fn marmot_db_update(_db: V, t: V, row: V, ptr: V, len: i64) -> V {
    let ds = descs(ptr, len);
    let name = s(t);
    let (id, data) = encode_row(row, &ds);
    let changed = with_db(|c| {
        ensure_table(c, name)?;
        c.execute(&format!("UPDATE \"{name}\" SET data = ?1 WHERE id = ?2"), [&data, &id])
    });
    if changed == 0 {
        return err(lit("NOT_FOUND"), true);
    }
    marmot_dup(row);
    ok(row, true)
}

/// `db.delete(t, id)`: the removed row, or `NOT_FOUND`. The id is a bound parameter.
#[no_mangle]
pub extern "C" fn marmot_db_delete(_db: V, t: V, id: V, ptr: V, len: i64) -> V {
    let ds = descs(ptr, len);
    let name = s(t);
    let data: Option<String> = with_db(|c| {
        ensure_table(c, name)?;
        let old = c
            .query_row(&format!("SELECT data FROM \"{name}\" WHERE id = ?1"), [s(id)], |r| r.get(0))
            .map(Some)
            .or_else(|e| if e == rusqlite::Error::QueryReturnedNoRows { Ok(None) } else { Err(e) })?;
        c.execute(&format!("DELETE FROM \"{name}\" WHERE id = ?1"), [s(id)])?;
        Ok(old)
    });
    match data {
        Some(d) => ok(decode_row(name, &d, &ds), heap(&ds.main, &ds)),
        None => err(lit("NOT_FOUND"), true),
    }
}

/// `db.findBy(t, field, value)`: the rows whose `field` equals `value` (id order). The field path
/// and the value are bound parameters; `kind` says how to bind the value (0 int, 1 float,
/// 2 boolean, 3 string).
#[no_mangle]
pub extern "C" fn marmot_db_find_by(_db: V, t: V, field: V, value: V, kind: i64, ptr: V, len: i64) -> V {
    let ds = descs(ptr, len);
    let name = s(t);
    let path = format!("$.\"{}\"", s(field).replace('"', "\"\""));
    let bound: rusqlite::types::Value = match kind {
        0 => value.into(),
        1 => f64::from_bits(value as u64).into(),
        2 => (value != 0).into(),
        _ => s(value).to_string().into(),
    };
    let rows: Vec<String> = with_db(|c| {
        ensure_table(c, name)?;
        let sql = format!("SELECT data FROM \"{name}\" WHERE json_extract(data, ?1) = ?2 ORDER BY id");
        let mut st = c.prepare(&sql)?;
        let rows = st.query_map(rusqlite::params![path, bound], |r| r.get::<_, String>(0))?;
        rows.collect()
    });
    let heap = i64::from(heap(&ds.main, &ds));
    new_arr(heap, rows.iter().map(|d| decode_row(name, d, &ds)).collect())
}

/// A value of type `t` from JSON written by `encode` (`None` when it does not fit). A union
/// takes its first variant that fits.
fn decode(v: &serde_json::Value, t: &D, ds: &Descs) -> Option<V> {
    decode_in(v, t, ds, false)
}

/// The two variants of an `Option`: `{kind}` and `{kind, value}` (the value's description).
fn option_value<'a>(vs: &'a [D], ds: &'a Descs) -> Option<&'a D> {
    if vs.len() != 2 {
        return None;
    }
    let one = |a: &'a D, b: &'a D| match (deref(a, ds), deref(b, ds)) {
        (D::Rec(a, _), D::Rec(b, _)) if a.len() == 1 && a[0].0 == "kind" && b.len() == 2 => {
            (b[0].0 == "kind" && b[1].0 == "value").then_some(&b[1].1)
        }
        _ => None,
    };
    one(&vs[0], &vs[1]).or_else(|| one(&vs[1], &vs[0]))
}

/// `lenient` (arguments of a function entry, and `json.decode`): a missing record field is
/// `null`, extra fields are ignored, a decimal may be a number, and an `Option` is `null`
/// (none) or the value itself (some) as well as `{kind, value}`.
fn decode_in(v: &serde_json::Value, t: &D, ds: &Descs, lenient: bool) -> Option<V> {
    decode_at(v, t, ds, lenient, &mut "$".to_string()).ok()
}

/// What a JSON value is, for an error message.
fn json_kind(v: &serde_json::Value) -> &'static str {
    match v {
        serde_json::Value::Null => "null",
        serde_json::Value::Bool(_) => "a boolean",
        serde_json::Value::Number(_) => "a number",
        serde_json::Value::String(_) => "a string",
        serde_json::Value::Array(_) => "an array",
        serde_json::Value::Object(_) => "an object",
    }
}

/// `path` + `.name` (or `["name"]` when the name is not an identifier).
fn path_key(path: &str, name: &str) -> String {
    let ident = name.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_' || c == '$')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$');
    if ident {
        format!("{path}.{name}")
    } else {
        format!("{path}[{}]", serde_json::Value::from(name))
    }
}

/// The literal texts of a description made only of string literals.
fn literals<'a>(t: &'a D, ds: &'a Descs, out: &mut Vec<&'a str>) -> bool {
    match deref(t, ds) {
        D::Lit(x) => {
            out.push(x);
            true
        }
        D::Union(vs) => vs.iter().all(|x| literals(x, ds, out)),
        _ => false,
    }
}

/// The literal fields of a record description: `kind: "rect"` → `("kind", "rect")`.
fn lit_fields<'a>(t: &'a D, ds: &'a Descs) -> Vec<(&'a str, &'a str)> {
    match deref(t, ds) {
        D::Rec(fs, _) => fs
            .iter()
            .filter_map(|(n, ft)| match deref(ft, ds) {
                D::Lit(want) => Some((n.as_str(), want.as_str())),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// [`decode_in`] that says where and why a value does not fit: `$.items[2].title: expected a
/// string, got a number`.
fn decode_at(v: &serde_json::Value, t: &D, ds: &Descs, lenient: bool, path: &mut String) -> Result<V, String> {
    let drop_all = |xs: &[V], heap: bool| {
        if heap {
            xs.iter().for_each(|x| marmot_drop(*x));
        }
    };
    let here = path.clone();
    let expected = |what: &str| match v {
        // A wrong string is shown, a wrong kind of value is named.
        serde_json::Value::String(_) if what.starts_with(['"', 'o']) => format!("{here}: expected {what}, got {v}"),
        _ => format!("{here}: expected {what}, got {}", json_kind(v)),
    };
    match deref(t, ds) {
        // an integer TS reads exactly: written as an integer, or (like `3.0`) below 2^53, where
        // reading it as a double cannot have rounded it
        D::Int => match (v.as_i64(), v.as_u64(), v.as_f64()) {
            (Some(n), _, _) if exact_int(n) => Ok(n),
            (Some(_), _, _) | (None, Some(_), _) => Err(format!(
                "{here}: expected an integer TS reads exactly, got {v} (TS rounds it to {})",
                js_num(v.as_f64().unwrap_or(0.0))
            )),
            (None, None, Some(x)) if x.fract() == 0.0 && x.abs() < 9_007_199_254_740_992.0 => Ok(x as i64),
            _ => Err(expected("an integer")),
        },
        D::Float => v.as_f64().map(|x| x.to_bits() as i64).ok_or_else(|| expected("a number")),
        D::Bool => v.as_bool().map(i64::from).ok_or_else(|| expected("a boolean")),
        D::Str => v.as_str().map(|x| new_str(x.to_string())).ok_or_else(|| expected("a string")),
        D::Lit(want) => match v.as_str() {
            Some(x) if x == want => Ok(new_str(x.to_string())),
            _ => Err(expected(&serde_json::Value::from(want.as_str()).to_string())),
        },
        D::Dec => match v {
            serde_json::Value::Number(n) if lenient => parse_dec(&n.to_string()).map(|(u, sc)| new_dec(u, sc)),
            _ => v.as_str().and_then(parse_dec).map(|(u, sc)| new_dec(u, sc)),
        }
        .ok_or_else(|| expected("a decimal")),
        D::Arr(e) => {
            let xs = v.as_array().ok_or_else(|| expected("an array"))?;
            let h = heap(e, ds);
            let mut out = Vec::new();
            for (i, x) in xs.iter().enumerate() {
                match decode_at(x, e, ds, lenient, &mut format!("{path}[{i}]")) {
                    Ok(y) => out.push(y),
                    Err(m) => {
                        drop_all(&out, h);
                        return Err(m);
                    }
                }
            }
            Ok(new_arr(i64::from(h), out))
        }
        D::Map(k, vt) => {
            let o = v.as_object().ok_or_else(|| expected("an object"))?;
            let skeys = !matches!(deref(k, ds), D::Int);
            let m = marmot_map_new(i64::from(skeys), i64::from(heap(vt, ds)));
            for (key, x) in o {
                let at = path_key(path, key);
                let kv = if skeys {
                    decode_at(&serde_json::Value::from(key.as_str()), k, ds, lenient, &mut at.clone())
                        .map_err(|_| format!("{at}: the key is not one of the allowed keys"))
                } else {
                    key.parse::<i64>().map_err(|_| format!("{at}: the key is not an integer"))
                };
                let val = kv.and_then(|kv| match decode_at(x, vt, ds, lenient, &mut at.clone()) {
                    Ok(y) => Ok((kv, y)),
                    Err(m) => {
                        drop_all(&[kv], skeys);
                        Err(m)
                    }
                });
                match val {
                    Ok((kv, y)) => map_insert(m, kv, y),
                    Err(e) => {
                        marmot_drop(m);
                        return Err(e);
                    }
                }
            }
            Ok(m)
        }
        D::Rec(fs, sh) => {
            let o = v.as_object().ok_or_else(|| expected("an object"))?;
            if !lenient {
                if let Some(extra) = o.keys().find(|k| !fs.iter().any(|(n, _)| n == *k)) {
                    return Err(format!("{}: unknown field", path_key(path, extra)));
                }
            }
            let mut vals: Vec<(V, bool)> = Vec::new();
            for (n, ft) in fs {
                let mut at = path_key(path, n);
                let y = match o.get(n) {
                    Some(x) => decode_at(x, ft, ds, lenient, &mut at),
                    None => {
                        let fallback = if lenient {
                            decode_at(&serde_json::Value::Null, ft, ds, lenient, &mut at).ok()
                        } else {
                            None
                        };
                        fallback.ok_or_else(|| format!("{at}: missing field"))
                    }
                };
                match y {
                    Ok(y) => vals.push((y, heap(ft, ds))),
                    Err(m) => {
                        vals.iter().for_each(|(x, h)| drop_all(&[*x], *h));
                        return Err(m);
                    }
                }
            }
            let heap: Vec<bool> = vals.iter().map(|(_, h)| *h).collect();
            let p = alloc_rec(&heap, *sh);
            for (i, (x, _)) in vals.iter().enumerate() {
                set_field(p, i, *x);
            }
            Ok(p)
        }
        D::Union(vs) => {
            if lenient {
                if let Some(e) = option_value(vs, ds) {
                    let tagged = v.as_object().and_then(|o| match (o.get("kind").and_then(|k| k.as_str()), o.len()) {
                        (Some("none"), 1) => Some(None),
                        (Some("some"), 2) => o.get("value").map(Some),
                        _ => None,
                    });
                    let inner = match tagged {
                        Some(inner) => inner,
                        None if v.is_null() => None,
                        None => Some(v),
                    };
                    return match inner {
                        None => Ok(none()),
                        Some(x) => decode_at(x, e, ds, true, path).map(|y| some(y, heap(e, ds))),
                    };
                }
            }
            let mut errs = Vec::new();
            for x in vs {
                match decode_at(v, x, ds, lenient, path) {
                    Ok(y) => return Ok(y),
                    Err(m) => errs.push(m),
                }
            }
            let mut lits = Vec::new();
            if literals(t, ds, &mut lits) {
                let names: Vec<String> = lits.iter().map(|x| serde_json::Value::from(*x).to_string()).collect();
                return Err(expected(&format!("one of {}", names.join(", "))));
            }
            // A record variant whose literal fields (`kind: "rect"`) all agree with the object
            // is the one meant: its error names the problem.
            let tags = |x| lit_fields(x, ds);
            let o = v.as_object();
            let agree: Vec<usize> = (0..vs.len())
                .filter(|&i| {
                    let ts = tags(&vs[i]);
                    !ts.is_empty()
                        && ts.iter().all(|(n, want)| o.and_then(|o| o.get(*n)).and_then(|y| y.as_str()) == Some(*want))
                })
                .collect();
            if let [i] = agree[..] {
                return Err(errs.swap_remove(i));
            }
            // No variant agrees: name the tag field all of them share.
            let first = tags(&vs[0]);
            for (n, _) in &first {
                let mut wants = Vec::new();
                for x in vs {
                    match tags(x).iter().find(|(m, _)| m == n) {
                        Some((_, w)) => wants.push(serde_json::Value::from(*w).to_string()),
                        None => wants.clear(),
                    }
                    if wants.is_empty() {
                        break;
                    }
                }
                if wants.len() == vs.len() {
                    let got = o.and_then(|o| o.get(*n)).map_or("nothing".to_string(), |y| match y {
                        serde_json::Value::String(_) => y.to_string(),
                        _ => json_kind(y).to_string(),
                    });
                    return Err(format!("{}: expected one of {}, got {got}", path_key(path, n), wants.join(", ")));
                }
            }
            Err(format!("{path}: matches none of the allowed forms"))
        }
        D::Ref(_) => Err(format!("{path}: unreadable type")),
    }
}

/// `json.decode(text)`: `ok(value)` when the JSON text fits the description, else `err` naming
/// the place (`$.title: expected a string, got a number`).
#[no_mangle]
pub extern "C" fn marmot_json_decode(text: V, ptr: V, len: i64) -> V {
    let ds = descs(ptr, len);
    match serde_json::from_str::<serde_json::Value>(s(text)) {
        Err(_) => err(new_str("invalid JSON".into()), true),
        Ok(v) => match decode_at(&v, &ds.main, &ds, true, &mut "$".to_string()) {
            Ok(x) => ok(x, heap(&ds.main, &ds)),
            Err(m) => err(new_str(m), true),
        },
    }
}

// ---------- function and test entries ----------

thread_local! {
    static ENTRY_ARGS: std::cell::RefCell<Option<serde_json::Value>> = const { std::cell::RefCell::new(None) };
}

/// The position of the first command-line argument in `names` (one per line), or -1 after
/// printing the usage.
#[no_mangle]
pub extern "C" fn marmot_entry_index(ptr: V, len: i64) -> i64 {
    let names: Vec<&str> = bytes(ptr, len).split('\n').collect();
    let want = std::env::args().nth(1).unwrap_or_default();
    match names.iter().position(|n| *n == want) {
        Some(i) => i as i64,
        None => {
            eprintln!("usage: marmot run <file> <function> '<json args>'   (functions: {})", names.join(", "));
            -1
        }
    }
}

/// The argument named `name` of a function entry, from the JSON object in the second
/// command-line argument; stops the program (code 2) when it does not fit the description.
#[no_mangle]
pub extern "C" fn marmot_entry_arg(name: V, name_len: i64, ptr: V, len: i64) -> V {
    let name = bytes(name, name_len);
    let x = ENTRY_ARGS.with(|c| {
        let mut c = c.borrow_mut();
        if c.is_none() {
            let text = std::env::args().nth(2).unwrap_or_else(|| "{}".to_string());
            match serde_json::from_str::<serde_json::Value>(&text) {
                Ok(v) => *c = Some(if v.is_object() { v } else { serde_json::json!({}) }),
                Err(_) => {
                    eprintln!("arguments must be a JSON object, e.g. '{{\"text\":\"a b\",\"limit\":2}}'");
                    std::process::exit(2);
                }
            }
        }
        c.as_ref().and_then(|v| v.get(name)).cloned().unwrap_or(serde_json::Value::Null)
    });
    let ds = descs(ptr, len);
    match decode_in(&x, &ds.main, &ds, true) {
        Some(v) => v,
        None => {
            eprintln!("argument `{name}` does not match its type: {x}");
            std::process::exit(2);
        }
    }
}

/// JSON text of a value of type `t`, as `json.stringify(json.encode(v))` writes it except that
/// an `int` keeps all its digits (a `Json` number is a `float`).
fn json_text(v: V, t: &D, ds: &Descs) -> String {
    let mut out = String::new();
    write_json(v, t, ds, &mut out);
    out
}

fn write_json(v: V, t: &D, ds: &Descs, out: &mut String) {
    // an object's (key, JSON text) pairs in JS property order: array-index keys first
    let object = |pairs: Vec<(String, String)>, out: &mut String| {
        let (mut idx, rest): (Vec<_>, Vec<_>) = pairs.into_iter().partition(|p| array_index(&p.0).is_some());
        idx.sort_by_key(|p| array_index(&p.0));
        out.push('{');
        for (n, (k, text)) in idx.into_iter().chain(rest).enumerate() {
            if n > 0 {
                out.push(',');
            }
            quote_json(&k, out);
            out.push(':');
            out.push_str(&text);
        }
        out.push('}');
    };
    match deref(t, ds) {
        D::Int => out.push_str(&int_text(v)),
        D::Float => {
            let x = f64::from_bits(v as u64);
            out.push_str(&if x.is_finite() { js_num(x) } else { "null".into() });
        }
        D::Bool => out.push_str(if v != 0 { "true" } else { "false" }),
        D::Str | D::Lit(_) => quote_json(s(v), out),
        D::Dec => quote_json(&dec_text(v), out),
        D::Arr(e) => {
            out.push('[');
            for (i, x) in arr(v).v.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_json(*x, e, ds, out);
            }
            out.push(']');
        }
        D::Map(_, vt) => {
            let o = map(v);
            let pairs = (0..o.keys.len()).map(|i| (key_text(o, o.keys[i]), json_text(o.vals[i], vt, ds))).collect();
            object(pairs, out);
        }
        D::Rec(fs, _) => {
            let pairs = fs.iter().enumerate().map(|(i, (n, ft))| (n.clone(), json_text(field(v, i), ft, ds))).collect();
            object(pairs, out);
        }
        D::Union(vs) => write_json(v, variant(vs, v, ds), ds, out),
        D::Ref(_) => panic_msg("cannot convert to JSON"),
    }
}

/// Prints a function entry's result as `{"ok":true,"value":...}`, or for a `Result` error
/// `{"ok":false,"code":...}` (the error itself when it is a string, else its `code` field, else
/// its JSON). Consumes `v`; returns the exit code.
#[no_mangle]
pub extern "C" fn marmot_entry_result(v: V, ptr: V, len: i64, is_result: i64) -> i64 {
    if let Some(code) = uncaught_exit() {
        return code;
    }
    let ds = descs(ptr, len);
    let mut code = 0;
    let line = match deref(&ds.main, &ds) {
        D::Union(vs) if is_result != 0 => {
            let D::Rec(fs, _) = deref(variant(vs, v, &ds), &ds) else { panic_msg("not a Result") };
            if fs[0].0 == "kind" {
                format!("{{\"ok\":true,\"value\":{}}}", json_text(field(v, 1), &fs[1].1, &ds))
            } else {
                code = 1;
                let e = encode(field(v, 0), &fs[0].1, &ds);
                let text = match j_kind(e) {
                    "string" => s(field(e, 1)).to_string(),
                    "object" => {
                        let m = map(field(e, 0));
                        let c = (0..m.keys.len()).find(|i| s(m.keys[*i]) == "code").map(|i| m.vals[i]);
                        match c {
                            Some(c) if j_kind(c) == "string" => s(field(c, 1)).to_string(),
                            _ => {
                                let mut o = String::new();
                                stringify(e, &mut o);
                                o
                            }
                        }
                    }
                    _ => {
                        let mut o = String::new();
                        stringify(e, &mut o);
                        o
                    }
                };
                marmot_drop(e);
                let mut q = String::new();
                quote_json(&text, &mut q);
                format!("{{\"ok\":false,\"code\":{q}}}")
            }
        }
        _ => format!("{{\"ok\":true,\"value\":{}}}", json_text(v, &ds.main, &ds)),
    };
    if heap(&ds.main, &ds) {
        marmot_drop(v);
    }
    println!("{line}");
    code
}

/// `assertEqual(actual, expected)` at `at` (`module:line:col`): a `Check`. Borrows its values.
#[no_mangle]
pub extern "C" fn marmot_assert_equal(a: V, b: V, ptr: V, len: i64, at: V) -> V {
    let ds = descs(ptr, len);
    let message = if eq(a, b, &ds.main, &ds) {
        String::new()
    } else {
        format!("assertEqual: expected {}, got {}", json_text(b, &ds.main, &ds), json_text(a, &ds.main, &ds))
    };
    check(message.is_empty(), message, at)
}

/// `assertTrue(cond)` at `at`.
#[no_mangle]
pub extern "C" fn marmot_assert_true(c: i64, at: V) -> V {
    let message = if c != 0 { String::new() } else { "assertTrue: the condition is false".to_string() };
    check(c != 0, message, at)
}

fn check(ok: bool, message: String, at: V) -> V {
    marmot_dup(at);
    // Check = { at, message, ok } in field order.
    record(&[("at", at, true), ("message", new_str(message), true), ("ok", i64::from(ok), false)])
}

/// Prints a test's outcome for `marmot test` (`PASS\tname` or `FAIL\tname` and an
/// `AT\tmodule:line:col\tmessage` line per failed check). Consumes the checks; returns the exit code.
#[no_mangle]
pub extern "C" fn marmot_test_report(checks: V) -> i64 {
    let name = std::env::args().nth(1).unwrap_or_default();
    let one_line = |x: &str| x.replace('\\', "\\\\").replace('\t', "\\t").replace('\n', "\\n");
    if let Some(t) = take_uncaught() {
        println!("FAIL\t{name}");
        println!("AT\t-\t{}", one_line(&format!("uncaught exception: {t}")));
        return 1;
    }
    let bad: Vec<V> = arr(checks).v.iter().copied().filter(|c| field(*c, 2) == 0).collect();
    let code = if bad.is_empty() {
        println!("PASS\t{name}");
        0
    } else {
        println!("FAIL\t{name}");
        for c in bad {
            println!("AT\t{}\t{}", s(field(c, 0)), one_line(s(field(c, 1))));
        }
        1
    };
    marmot_drop(checks);
    code
}

// ---------- exceptions ----------

thread_local! {
    /// The exception being thrown on this thread (0: none): compiled code checks after each
    /// call that can throw and leaves its frames itself, freeing what they own.
    static EXC: std::cell::Cell<V> = const { std::cell::Cell::new(0) };
    /// Its `name: message`, for the report when nothing catches it.
    static EXC_TEXT: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

/// `throw v` (owned; `name` and `message` are its fields, borrowed).
#[no_mangle]
pub extern "C" fn marmot_throw(v: V, name: V, message: V) {
    let (n, m) = (s(name), s(message));
    // Error.prototype.toString
    let text = if n.is_empty() {
        m.to_string()
    } else if m.is_empty() {
        n.to_string()
    } else {
        format!("{n}: {m}")
    };
    EXC_TEXT.with(|t| *t.borrow_mut() = text);
    EXC.with(|c| c.set(v));
}

#[no_mangle]
pub extern "C" fn marmot_exc_pending() -> i64 {
    EXC.with(|c| i64::from(c.get() != 0))
}

/// The exception, for `catch` (owned).
#[no_mangle]
pub extern "C" fn marmot_exc_take() -> V {
    EXC.with(|c| c.replace(0))
}

/// The text of an exception that left the entry function (freed here), if one did.
fn take_uncaught() -> Option<String> {
    let v = marmot_exc_take();
    if v == 0 {
        return None;
    }
    marmot_drop(v);
    Some(EXC_TEXT.with(|t| std::mem::take(&mut *t.borrow_mut())))
}

/// An exception left the entry function: reported on stderr, and the exit code is 1 (Node's).
fn uncaught_exit() -> Option<i64> {
    let t = take_uncaught()?;
    let _ = std::io::stdout().flush();
    eprintln!("marmot: uncaught exception: {t}");
    Some(1)
}

// ---------- printing and entry ----------

#[no_mangle]
pub extern "C" fn marmot_print_int(v: i64) {
    println!("{v}");
}

#[no_mangle]
pub extern "C" fn marmot_print_bool(v: i64) {
    println!("{}", v != 0);
}

/// Stack of the thread that runs `main`, and of server and worker threads. Only reserved: the
/// memory is used as the stack grows.
const MAIN_STACK: usize = 256 << 20;
const THREAD_STACK: usize = 64 << 20;

/// On Windows a stack overflow (recursion deeper than the stack) stops the program with a
/// message and exit code 101, like the runtime's other stops, instead of a silent crash. The
/// handler writes and exits without allocating: the overflow may have happened anywhere, even
/// inside the allocator, so it does not try to end only the one request or worker. Elsewhere
/// the OS stops the program (a signal).
#[cfg(not(test))]
fn catch_stack_overflow() {
    #[cfg(windows)]
    {
        #[repr(C)]
        struct Record {
            code: u32,
        }
        #[repr(C)]
        struct Pointers {
            record: *const Record,
            context: *mut std::ffi::c_void,
        }
        type Handle = *mut std::ffi::c_void;
        #[link(name = "kernel32")]
        extern "system" {
            fn AddVectoredExceptionHandler(
                first: u32,
                handler: unsafe extern "system" fn(*mut Pointers) -> i32,
            ) -> *mut std::ffi::c_void;
            fn GetStdHandle(which: u32) -> Handle;
            fn WriteFile(file: Handle, buf: *const u8, len: u32, written: *mut u32, overlapped: Handle) -> i32;
            fn GetCurrentProcess() -> Handle;
            fn TerminateProcess(process: Handle, code: u32) -> i32;
        }
        const STACK_OVERFLOW: u32 = 0xC000_00FD;
        const STD_ERROR: u32 = -12i32 as u32;
        unsafe extern "system" fn on_exception(p: *mut Pointers) -> i32 {
            // SAFETY: Windows passes valid exception pointers to a vectored handler.
            if unsafe { (*(*p).record).code } == STACK_OVERFLOW {
                let msg = b"marmot: stack overflow (recursion too deep)\n";
                let mut written = 0;
                // SAFETY: plain kernel32 calls with a static buffer; nothing runs after them.
                unsafe {
                    WriteFile(
                        GetStdHandle(STD_ERROR),
                        msg.as_ptr(),
                        msg.len() as u32,
                        &mut written,
                        std::ptr::null_mut(),
                    );
                    TerminateProcess(GetCurrentProcess(), 101);
                }
            }
            0 // EXCEPTION_CONTINUE_SEARCH
        }
        // SAFETY: registers a handler that lives as long as the program.
        unsafe { AddVectoredExceptionHandler(1, on_exception) };
    }
}

/// Room for the stack overflow handler once a thread's stack is used up (Windows).
fn stack_guarantee() {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        extern "system" {
            fn SetThreadStackGuarantee(size: *mut u32) -> i32;
        }
        let mut size: u32 = 64 << 10;
        // SAFETY: sets this thread's own guarantee; `size` is a valid out-parameter.
        unsafe { SetThreadStackGuarantee(&mut size) };
    }
}

/// The program's start, called by the C runtime.
#[cfg(not(test))]
#[no_mangle]
pub extern "C" fn main(_argc: i32, _argv: *const *const u8) -> i32 {
    run();
    0
}

#[cfg(not(test))]
fn run() {
    RC_CHECK.store(std::env::var_os("MARMOT_RC_CHECK").is_some(), Ordering::Relaxed);
    catch_stack_overflow();
    // the program runs on a thread with a big stack: recursion is allowed (when it shrinks an
    // argument), so it can go deep on big inputs
    let main = std::thread::Builder::new().name("marmot-main".into()).stack_size(MAIN_STACK).spawn(|| {
        stack_guarantee();
        // SAFETY: `marmot_main` is the compiled program's entry, defined in the linked object.
        unsafe { marmot_main(0, 0) }
    });
    let code = match main.map(|t| t.join()) {
        Ok(Ok(code)) => code,
        Ok(Err(_)) => std::process::exit(101),
        Err(e) => panic_msg(&format!("cannot start the program's thread: {e}")),
    };
    stop_workers();
    let _ = std::io::stdout().flush();
    if std::env::var_os("MARMOT_LEAK_CHECK").is_some() {
        eprintln!("marmot: live objects: {}", LIVE.load(Ordering::Relaxed));
        eprintln!("marmot: reused: {}", REUSED.load(Ordering::Relaxed));
    }
    std::process::exit(code.clamp(0, 255) as i32);
}

// ---------- HTTP server (`export function handle(req: HttpRequest, …): HttpResponse`) ----------

/// The value of `--name value` / `--name=value` on the command line.
fn flag(name: &str) -> Option<String> {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < argv.len() {
        if let Some(rest) = argv[i].strip_prefix("--") {
            match rest.split_once('=') {
                Some((k, v)) if k == name => return Some(v.to_string()),
                Some(_) => {}
                None if rest == name => return argv.get(i + 1).cloned(),
                None => i += 1,
            }
        }
        i += 1;
    }
    None
}

/// Sends `body` with exactly `headers` (`Content-Length` is added by `tiny_http`).
fn respond(rq: tiny_http::Request, status: i64, headers: Vec<tiny_http::Header>, body: String) {
    let len = body.len();
    let res = tiny_http::Response::new(
        tiny_http::StatusCode(status as u16),
        headers,
        std::io::Cursor::new(body.into_bytes()),
        Some(len),
        None,
    );
    let _ = rq.respond(res);
}

/// A JSON error body for a response the server makes itself (bad request, crash).
fn respond_error(rq: tiny_http::Request, status: i64, message: &str) {
    let ct = tiny_http::Header::from_bytes(&b"content-type"[..], &b"application/json"[..]).expect("static header");
    respond(rq, status, vec![ct], serde_json::json!({ "error": message }).to_string());
}

/// An `HttpResponse` record (fields in name order: body, headers, status). Consumes `body`.
fn http_response(status: i64, content_type: Option<&str>, body: V) -> V {
    let headers = marmot_map_new(1, 1);
    if let Some(ct) = content_type {
        map_insert(headers, new_str("content-type".into()), new_str(ct.into()));
    }
    record(&[("body", body, true), ("headers", headers, true), ("status", status, false)])
}

/// `http.json(status, value)`: the value as JSON text, `content-type: application/json`.
#[no_mangle]
pub extern "C" fn marmot_http_json(status: i64, value: V) -> V {
    let mut text = String::new();
    stringify(value, &mut text);
    http_response(status, Some("application/json"), new_str(text))
}

/// `http.text(status, text)`: `content-type: text/plain; charset=utf-8`.
#[no_mangle]
pub extern "C" fn marmot_http_text(status: i64, text: V) -> V {
    marmot_dup(text);
    http_response(status, Some("text/plain; charset=utf-8"), text)
}

/// `http.empty(status)`: no body, no headers (`204 No Content`).
#[no_mangle]
pub extern "C" fn marmot_http_empty(status: i64) -> V {
    http_response(status, None, new_str(String::new()))
}

/// The `tiny_http` form of an `HttpResponse`, or why it cannot be sent.
fn response_parts(res: V) -> Result<(i64, Vec<tiny_http::Header>, String), String> {
    let status = field(res, 2);
    if !(100..=599).contains(&status) {
        return Err(format!("handle returned status {status} (must be 100..599)"));
    }
    let mut headers = Vec::new();
    let m = map(field(res, 1));
    for (k, v) in m.keys.iter().zip(&m.vals) {
        // A name is a token and a value has no line break (no header injection).
        let name_ok =
            !s(*k).is_empty() && s(*k).bytes().all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b));
        if !name_ok || s(*v).contains(['\r', '\n']) {
            return Err(format!("handle returned a bad header {:?}", s(*k)));
        }
        let h = tiny_http::Header::from_bytes(s(*k).as_bytes(), s(*v).as_bytes())
            .map_err(|_| format!("handle returned a bad header {:?}", s(*k)))?;
        headers.push(h);
    }
    Ok((status, headers, s(field(res, 0)).to_string()))
}

/// A request as plain Rust data, for the worker thread that runs `handle`.
struct Job {
    method: String,
    path: String,
    query: Vec<(String, String)>,
    headers: std::collections::BTreeMap<String, String>,
    body: String,
}

/// What the worker answers: the response, or the crash message.
type Reply = Result<Result<(i64, Vec<tiny_http::Header>, String), String>, String>;

thread_local! {
    /// Set on the server's worker thread while `handle` runs: where a crash is reported.
    static CRASH: std::cell::RefCell<Option<std::sync::mpsc::Sender<Reply>>> = const { std::cell::RefCell::new(None) };
}

/// On the server's worker thread inside `handle`: reports the crash to the server and stops
/// this thread for good (compiled code has no unwinding, so the thread cannot go on; its
/// values stay allocated). Elsewhere returns and the program stops as usual.
fn handler_crashed(msg: &str) {
    // a crashed request or message changes nothing in the database
    let _ = unit_release(false, false);
    if let Some(tx) = CRASH.with(|c| c.borrow_mut().take()) {
        let _ = tx.send(Err(msg.to_string()));
        end_thread();
    }
    if let Some(tx) = WORKER_CRASH.with(|c| c.borrow_mut().take()) {
        let _ = tx.send(Err(msg.to_string()));
        end_thread();
    }
}

/// Ends this (crashed) thread without going back through its frames. On Windows the thread
/// exits (`ExitThread`: its stack and OS thread are given back; the values its frames held stay
/// allocated, a few per crash). A parked thread instead would keep a whole thread per crash, so
/// requests that crash on purpose could pile up threads until the server cannot start one.
/// Elsewhere a forced exit (`pthread_exit`) unwinds, which compiled frames do not support:
/// the thread parks for good.
fn end_thread() -> ! {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        extern "system" {
            fn ExitThread(code: u32) -> !;
        }
        // SAFETY: nothing on this thread runs again. The frames skipped (compiled code, the
        // request loop, the thread's start) own only heap values and channel ends, which leak;
        // no other thread points into this stack. Thread-local destructors run as the thread
        // exits.
        unsafe { ExitThread(0) }
    }
    #[cfg(not(windows))]
    loop {
        std::thread::park();
    }
}

/// A Rust panic inside the runtime while compiled code runs on a server or worker thread is a
/// crash of that request or worker (the thread cannot unwind through compiled code).
fn install_crash_hook() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let default_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let msg = info
                .payload()
                .downcast_ref::<&str>()
                .map(|m| m.to_string())
                .or_else(|| info.payload().downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "runtime panic".into());
            handler_crashed(&msg);
            default_hook(info);
        }));
    });
}

/// A thread that runs `handle` for each job it receives, one at a time.
fn spawn_worker(handle: extern "C" fn(V) -> V) -> std::sync::mpsc::Sender<(Job, std::sync::mpsc::Sender<Reply>)> {
    let (tx, rx) = std::sync::mpsc::channel::<(Job, std::sync::mpsc::Sender<Reply>)>();
    let spawned = std::thread::Builder::new().name("marmot-handle".into()).stack_size(THREAD_STACK).spawn(move || {
        stack_guarantee();
        for (job, reply) in rx {
            CRASH.with(|c| *c.borrow_mut() = Some(reply.clone()));
            let before = here_live();
            let what = format!("{} {}", job.method, job.path);
            let query = marmot_map_new(1, 1);
            for (k, v) in job.query {
                map_insert(query, new_str(k), new_str(v));
            }
            let headers = marmot_map_new(1, 1);
            for (k, v) in job.headers {
                map_insert(headers, new_str(k), new_str(v));
            }
            let req = record(&[
                ("body", new_str(job.body), true),
                ("headers", headers, true),
                ("method", new_str(job.method), true),
                ("path", new_str(job.path), true),
                ("query", query, true),
            ]);
            unit_begin();
            let res = handle(req);
            // an exception that left `handle`: 500, and nothing changes in the database
            let thrown = take_uncaught();
            let parts = match &thrown {
                Some(t) => Err(format!("uncaught exception: {t}")),
                None => {
                    let p = response_parts(res);
                    marmot_drop(res);
                    p
                }
            };
            leak_check(before, &what);
            let parts = match thrown {
                Some(_) => {
                    let _ = unit_release(false, false);
                    parts
                }
                None => match unit_end() {
                    Ok(()) => parts,
                    Err(m) => Err(m),
                },
            };
            CRASH.with(|c| *c.borrow_mut() = None);
            let _ = reply.send(Ok(parts));
        }
    });
    if let Err(e) = spawned {
        panic_msg(&format!("cannot start the request thread: {e}"));
    }
    tx
}

/// Serves HTTP on `--port` (default 8080, 0 = any free port) of `--host` (default 127.0.0.1),
/// several requests at once (`--threads n`, default the CPU count within 2..16), each request
/// thread taking one at a time: each becomes an `HttpRequest` record for `handler` (the compiled
/// `handle`, which consumes it), whose `HttpResponse` is sent as it is. `handle` runs on a
/// worker thread: when it crashes (overflow, division by zero, …) the request gets 500, the
/// message goes to stderr, and a new worker takes the next request. Prints
/// `listening on http://host:port` first. Returns only when the server cannot start (code 2).
#[no_mangle]
pub extern "C" fn marmot_serve(handler: i64) -> i64 {
    let host = flag("host").unwrap_or_else(|| "127.0.0.1".into());
    let port = flag("port").unwrap_or_else(|| "8080".into());
    let server = match tiny_http::Server::http(format!("{host}:{port}")) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("marmot: cannot listen on {host}:{port}: {e}");
            return 2;
        }
    };
    let bound = server.server_addr().to_ip().map_or(port, |a| a.port().to_string());
    println!("listening on http://{host}:{bound}");
    let _ = std::io::stdout().flush();
    // SAFETY: `handler` is the address of the compiled `fn(HttpRequest) -> HttpResponse` wrapper.
    let handle: extern "C" fn(V) -> V = unsafe { std::mem::transmute::<i64, extern "C" fn(V) -> V>(handler) };
    install_crash_hook();
    // Several requests at once: each request thread has its own `handle` thread (own heap).
    let threads = flag("threads")
        .and_then(|t| t.parse::<usize>().ok())
        .filter(|n| (1..=256).contains(n))
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(2, 16));
    let server = std::sync::Arc::new(server);
    for _ in 1..threads {
        let s = server.clone();
        let spawned =
            std::thread::Builder::new().name("marmot-request".into()).spawn(move || take_requests(&s, handle));
        if let Err(e) = spawned {
            panic_msg(&format!("cannot start a request thread: {e}"));
        }
    }
    take_requests(&server, handle);
    0
}

/// Takes requests from `server` one at a time and answers each with `handle` (run on this
/// thread's own `handle` thread, which is replaced when it crashes).
fn take_requests(server: &tiny_http::Server, handle: extern "C" fn(V) -> V) {
    let mut worker = spawn_worker(handle);
    for mut rq in server.incoming_requests() {
        let mut body = String::new();
        if std::io::Read::read_to_string(rq.as_reader(), &mut body).is_err() {
            respond_error(rq, 400, "body is not UTF-8");
            continue;
        }
        let url = rq.url().to_string();
        let (path, q) = url.split_once('?').unwrap_or((&url, ""));
        // Header names in lower case; a repeated header joined with ", ".
        let mut headers = std::collections::BTreeMap::<String, String>::new();
        for h in rq.headers() {
            let k = h.field.as_str().as_str().to_ascii_lowercase();
            let v = h.value.as_str();
            headers.entry(k).and_modify(|x| *x = format!("{x}, {v}")).or_insert_with(|| v.to_string());
        }
        let job = Job {
            method: rq.method().as_str().to_string(),
            path: path.to_string(),
            query: form_urlencoded::parse(q.as_bytes()).map(|(k, v)| (k.into_owned(), v.into_owned())).collect(),
            headers,
            body,
        };
        let what = format!("{} {}", job.method, job.path);
        let (tx, rx) = std::sync::mpsc::channel();
        let reply = match worker.send((job, tx)) {
            Ok(()) => rx.recv().unwrap_or_else(|_| Err("the request thread stopped".into())),
            Err(_) => Err("the request thread stopped".into()),
        };
        match reply {
            Ok(Ok((status, headers, body))) => respond(rq, status, headers, body),
            Ok(Err(m)) => {
                eprintln!("marmot: {m}");
                respond_error(rq, 500, "internal error");
            }
            Err(m) => {
                eprintln!("marmot: {what} crashed: {m}");
                respond_error(rq, 500, "internal error");
                worker = spawn_worker(handle);
            }
        }
    }
}

/// `http.match(req, method, pattern)`: the `:name` segments of `pattern` (percent-decoded) as a
/// record `{ name: string, … }` when the method and every other segment match, else `none`.
/// Borrows its arguments.
#[no_mangle]
pub extern "C" fn marmot_http_match(req: V, method: V, pattern: V) -> V {
    // HttpRequest = { body, headers, method, path, query } in field order.
    if s(field(req, 2)) != s(method) {
        return none();
    }
    let got: Vec<&str> = s(field(req, 3)).split('/').collect();
    let want: Vec<&str> = s(pattern).split('/').collect();
    if got.len() != want.len() {
        return none();
    }
    let mut params: Vec<(&str, String)> = Vec::new();
    for (w, g) in want.iter().zip(&got) {
        if let Some(name) = w.strip_prefix(':') {
            match percent_encoding::percent_decode_str(g).decode_utf8() {
                Ok(v) if !g.is_empty() => params.push((name, v.into_owned())),
                _ => return none(),
            }
        } else if w != g {
            return none();
        }
    }
    params.sort_by(|a, b| a.0.cmp(b.0));
    let fields: Vec<(&str, V, bool)> = params.into_iter().map(|(n, v)| (n, new_str(v), true)).collect();
    some(record(&fields), true)
}

// ---------- workers (`workers.start`, `workers.postMessage`, `workers.receive`) ----------
// A worker is an OS thread running one compiled function per message, with its own heap: a
// message is copied out of the sender's heap into plain Rust data (`Plain`, like the web's
// structured clone), sent over a channel, and built again on the other side. Nothing is
// shared, so `Rc` values never cross threads.

/// A value copied out of a thread's heap.
enum Plain {
    Raw(i64),
    Str(String),
    Dec(i128, i64),
    Arr(i64, Vec<Plain>),
    Map {
        skeys: i64,
        heap: i64,
        keys: Vec<Plain>,
        vals: Vec<Plain>,
        ints: HashMap<i64, usize>,
        strs: HashMap<String, usize>,
    },
    /// Shape and (is-heap, field) pairs.
    Rec(i64, Vec<(bool, Plain)>),
}

/// Copies `v` (a heap value when `heap`) out of this thread's heap; borrows `v`.
fn to_plain(v: V, heap: bool) -> Plain {
    if !heap {
        return Plain::Raw(v);
    }
    match tag(v) {
        T_STR => Plain::Str(s(v).to_string()),
        T_DEC => Plain::Dec(d(v).units, d(v).scale),
        T_ARR => {
            // SAFETY: the tag says `v` is an array.
            let a = unsafe { &*(v as *const ArrObj) };
            Plain::Arr(a.heap, a.v.iter().map(|x| to_plain(*x, a.heap == 1)).collect())
        }
        T_MAP => {
            // SAFETY: the tag says `v` is a Map.
            let m = unsafe { &*(v as *const MapObj) };
            Plain::Map {
                skeys: m.skeys,
                heap: m.heap,
                keys: m.keys.iter().map(|k| to_plain(*k, m.skeys == 1)).collect(),
                vals: m.vals.iter().map(|x| to_plain(*x, m.heap == 1)).collect(),
                ints: m.ints.clone(),
                strs: m.strs.clone(),
            }
        }
        _ => {
            let fields = (0..rec_len(v))
                .map(|i| {
                    let h = heap_field(v, i);
                    (h, to_plain(field(v, i), h))
                })
                .collect();
            Plain::Rec(rec_shape(v), fields)
        }
    }
}

/// Builds a copied value in this thread's heap (a new reference).
fn from_plain(p: Plain) -> V {
    match p {
        Plain::Raw(x) => x,
        Plain::Str(x) => new_str(x),
        Plain::Dec(units, scale) => new_obj(DecObj { tag: T_DEC, units, scale }),
        Plain::Arr(heap, v) => new_obj(ArrObj { tag: T_ARR, heap, v: v.into_iter().map(from_plain).collect() }),
        Plain::Map { skeys, heap, keys, vals, ints, strs } => new_obj(MapObj {
            tag: T_MAP,
            skeys,
            heap,
            keys: keys.into_iter().map(from_plain).collect(),
            vals: vals.into_iter().map(from_plain).collect(),
            ints,
            strs,
        }),
        Plain::Rec(shape, fields) => {
            let heap: Vec<bool> = fields.iter().map(|(h, _)| *h).collect();
            let p = alloc_rec(&heap, shape);
            for (i, (_, f)) in fields.into_iter().enumerate() {
                set_field(p, i, from_plain(f));
            }
            p
        }
    }
}

/// An answer, or why the worker crashed.
type Answer = Result<Plain, String>;

struct WorkerSlot {
    /// Messages to the worker; `None` once the program is ending.
    tx: Option<std::sync::mpsc::Sender<Plain>>,
    rx: std::sync::mpsc::Receiver<Answer>,
    /// Messages posted whose answer has not been received.
    pending: i64,
    /// Set when the worker crashed (its thread is stopped for good).
    dead: Option<String>,
    thread: Option<std::thread::JoinHandle<()>>,
}

type Slot = std::sync::Arc<std::sync::Mutex<WorkerSlot>>;

static WORKERS: std::sync::Mutex<Vec<Slot>> = std::sync::Mutex::new(Vec::new());

thread_local! {
    /// On a worker thread: where a crash is reported.
    static WORKER_CRASH: std::cell::RefCell<Option<std::sync::mpsc::Sender<Answer>>> = const { std::cell::RefCell::new(None) };
}

fn lock<T>(m: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn worker_slot(w: i64) -> Slot {
    match lock(&WORKERS).get(w as usize) {
        Some(s) => s.clone(),
        None => panic_msg("no such worker (compiler bug)"),
    }
}

/// `workers.start(handler)`: a new thread that answers each message with `entry(message)`
/// (the compiled wrapper that calls the handler and consumes the message). Returns the
/// worker's number.
#[no_mangle]
pub extern "C" fn marmot_worker_start(entry: i64, out_heap: i64) -> i64 {
    // SAFETY: `entry` is the address of a compiled `fn(V) -> V` wrapper.
    let f: extern "C" fn(V) -> V = unsafe { std::mem::transmute::<i64, extern "C" fn(V) -> V>(entry) };
    install_crash_hook();
    let (tx, inbox) = std::sync::mpsc::channel::<Plain>();
    let (atx, rx) = std::sync::mpsc::channel::<Answer>();
    let spawned = std::thread::Builder::new().name("marmot-worker".into()).stack_size(THREAD_STACK).spawn(move || {
        stack_guarantee();
        WORKER_CRASH.with(|c| *c.borrow_mut() = Some(atx.clone()));
        for msg in inbox {
            let before = here_live();
            unit_begin();
            let answer = f(from_plain(msg));
            if let Some(t) = take_uncaught() {
                let _ = unit_release(false, false);
                let _ = atx.send(Err(format!("uncaught exception: {t}")));
                break;
            }
            let p = to_plain(answer, out_heap == 1);
            if out_heap == 1 {
                marmot_drop(answer);
            }
            leak_check(before, "a worker message");
            let sent = match unit_end() {
                Ok(()) => atx.send(Ok(p)),
                Err(m) => {
                    let _ = atx.send(Err(m));
                    break;
                }
            };
            if sent.is_err() {
                break;
            }
        }
        WORKER_CRASH.with(|c| *c.borrow_mut() = None);
    });
    let thread = match spawned {
        Ok(t) => t,
        Err(e) => panic_msg(&format!("cannot start a worker thread: {e}")),
    };
    let slot = WorkerSlot { tx: Some(tx), rx, pending: 0, dead: None, thread: Some(thread) };
    let mut all = lock(&WORKERS);
    all.push(std::sync::Arc::new(std::sync::Mutex::new(slot)));
    (all.len() - 1) as i64
}

/// `workers.postMessage(w, msg)`: copies `msg` to the worker (borrows it) and returns at once.
#[no_mangle]
pub extern "C" fn marmot_worker_post(w: i64, msg: V, heap: i64) -> i64 {
    let slot = worker_slot(w);
    let mut sl = lock(&slot);
    sl.pending += 1;
    if sl.dead.is_none() {
        let sent = sl.tx.as_ref().is_some_and(|tx| tx.send(to_plain(msg, heap == 1)).is_ok());
        if !sent {
            sl.dead = Some("the worker stopped".into());
        }
    }
    0
}

/// `workers.receive(w)`: the answer to the oldest message not yet received (waits for it), or
/// `err` when no message is waiting or the worker crashed. It never waits forever: every
/// message gets exactly one answer, and a handler always ends.
#[no_mangle]
pub extern "C" fn marmot_worker_receive(w: i64, heap: i64) -> V {
    let slot = worker_slot(w);
    let mut sl = lock(&slot);
    if sl.pending == 0 {
        return err(new_str("no message is waiting for an answer (postMessage first)".into()), true);
    }
    sl.pending -= 1;
    if let Some(m) = &sl.dead {
        return err(new_str(format!("worker crashed: {m}")), true);
    }
    // Waiting must not hold the database: the worker may need it. What this unit did so far
    // is committed; its next `db` call begins a new transaction.
    if let Err(m) = unit_release(true, true) {
        drop(sl);
        panic_msg(&m);
    }
    match sl.rx.recv() {
        Ok(Ok(p)) => ok(from_plain(p), heap == 1),
        Ok(Err(m)) => {
            sl.dead = Some(m.clone());
            err(new_str(format!("worker crashed: {m}")), true)
        }
        Err(_) => {
            sl.dead = Some("the worker stopped".into());
            err(new_str("worker crashed: the worker stopped".into()), true)
        }
    }
}

/// At the end of the program: closes every worker's inbox and waits for the live ones to
/// finish the messages they hold (their values are freed before the leak check).
fn stop_workers() {
    let mut done = 0;
    loop {
        // workers still running may start more while we wait: take them in batches
        let batch: Vec<Slot> = lock(&WORKERS)[done..].to_vec();
        if batch.is_empty() {
            return;
        }
        done += batch.len();
        for slot in batch {
            let thread = {
                let mut sl = lock(&slot);
                sl.tx = None;
                if sl.dead.is_some() {
                    None
                } else {
                    sl.thread.take()
                }
            };
            if let Some(t) = thread {
                let _ = t.join();
            }
        }
    }
}

// ---------- tests (also run under Miri: `cargo +nightly miri test -p marmot-rt`) ----------

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    thread_local! {
        /// Check mode for this test's thread only (tests run in parallel).
        pub(super) static RC_CHECK_HERE: Cell<bool> = const { Cell::new(false) };
    }

    /// Runs `f` and checks that every value it made on this thread was freed.
    fn balanced(check: bool, f: impl FnOnce()) {
        RC_CHECK_HERE.with(|c| c.set(check));
        let before = here_live();
        f();
        assert_eq!(here_live(), before, "values left alive");
    }

    /// Both ways: as shipped (freed memory goes back) and in check mode (poisoned).
    fn both(f: impl Fn()) {
        balanced(false, &f);
        balanced(true, &f);
    }

    fn str_v(x: &str) -> V {
        new_str(x.to_string())
    }

    fn text(v: V) -> String {
        s(v).to_string()
    }

    /// A type description the runtime caches by address (so it must stay put).
    fn desc(d: &'static str) -> (V, i64) {
        (d.as_ptr() as V, d.len() as i64)
    }

    #[test]
    fn strings_dup_and_drop() {
        both(|| {
            let a = str_v("héllo");
            marmot_dup(a);
            assert_eq!(strong(a), 2);
            marmot_drop(a);
            let b = marmot_str_concat(a, a);
            assert_eq!(text(b), "héllohéllo");
            marmot_drop(a);
            marmot_drop(b);
        });
    }

    #[test]
    fn literals_are_never_freed() {
        both(|| {
            let l = lit("kind");
            for _ in 0..3 {
                marmot_dup(l);
                marmot_drop(l);
                marmot_drop(l);
            }
            assert_eq!(text(l), "kind");
        });
    }

    #[test]
    fn array_push_updates_in_place_or_copies() {
        both(|| {
            let a = marmot_arr_new(1);
            let a = marmot_arr_push(a, str_v("x"));
            marmot_dup(a); // a second holder: the next push must copy
            let b = marmot_arr_push(a, str_v("y"));
            assert_ne!(a, b);
            assert_eq!((marmot_arr_len(a), marmot_arr_len(b)), (1, 2));
            // the copy holds its own reference to the shared element
            assert_eq!(strong(marmot_arr_get(a, 0)), 2);
            let c = marmot_arr_push(b, str_v("z"));
            assert_eq!(b, c, "the only holder updates in place");
            marmot_drop(a);
            assert_eq!(text(marmot_arr_get(c, 0)), "x");
            marmot_drop(c);
        });
    }

    #[test]
    fn array_set_drops_what_it_replaces() {
        both(|| {
            let a = marmot_arr_push(marmot_arr_new(1), str_v("old"));
            let r = marmot_arr_set(a, 0, str_v("new"));
            let a2 = field(r, 1);
            assert_eq!(text(marmot_arr_get(a2, 0)), "new");
            marmot_drop(r);
            // out of range: both arguments are consumed, the answer is none
            let b = marmot_arr_push(marmot_arr_new(1), str_v("b"));
            let r = marmot_arr_set(b, 5, str_v("lost"));
            assert_eq!(text(field(r, 0)), "none");
            marmot_drop(r);
        });
    }

    #[test]
    fn array_slices_extend_and_splice() {
        both(|| {
            let mut a = marmot_arr_new(1);
            for x in ["a", "b", "c", "d"] {
                a = marmot_arr_push(a, str_v(x));
            }
            let sl = marmot_arr_slice(a, 1, -1);
            let rev = marmot_arr_reversed(a);
            let z = str_v("z");
            let with = marmot_arr_with(a, 0, z); // borrows `z`
            let empty = marmot_arr_new(1);
            let sp = marmot_arr_spliced(a, 1, 2, empty);
            marmot_drop(empty);
            marmot_dup(sl);
            let ext = marmot_arr_extend(sl, rev);
            assert_eq!(marmot_arr_len(ext), 6);
            let sep = str_v(",");
            let j = marmot_arr_join(ext, sep);
            assert_eq!(text(j), "b,c,d,c,b,a");
            assert_eq!(text(marmot_arr_get(with, 0)), "z");
            assert_eq!(marmot_arr_len(sp), 2);
            for v in [a, sl, rev, z, with, sp, ext, sep, j] {
                marmot_drop(v);
            }
        });
    }

    #[test]
    fn maps_overwrite_and_copy_on_write() {
        both(|| {
            let m = marmot_map_new(1, 1);
            let m = marmot_map_set(m, str_v("k"), str_v("v1"));
            let m = marmot_map_set(m, str_v("k"), str_v("v2")); // drops the new key and "v1"
            assert_eq!(marmot_map_len(m), 1);
            marmot_dup(m);
            let n = marmot_map_set(m, str_v("j"), str_v("w"));
            assert_ne!(m, n);
            assert_eq!((marmot_map_len(m), marmot_map_len(n)), (1, 2));
            let k = str_v("k");
            let got = marmot_map_get(n, k);
            assert_eq!(text(field(got, 1)), "v2");
            let keys = marmot_map_keys(n);
            let vals = marmot_map_values(n);
            assert_eq!(marmot_arr_len(keys) + marmot_arr_len(vals), 4);
            for v in [m, n, k, got, keys, vals] {
                marmot_drop(v);
            }
            // int keys, int values: nothing to free inside
            let m = marmot_map_set(marmot_map_new(0, 0), 7, 70);
            let m = marmot_map_set(m, 7, 71);
            assert_eq!(marmot_map_has(m, 7), 1);
            marmot_drop(m);
        });
    }

    #[test]
    fn records_free_their_heap_fields() {
        both(|| {
            let child = str_v("inner");
            let arr = marmot_arr_push(marmot_arr_new(1), child);
            // { a: int, b: string[], c: string }: fields 1 and 2 are heap values
            let r = marmot_alloc(3, 0b110, shape(&["a", "b", "c"]));
            set_field(r, 0, 42);
            set_field(r, 1, arr);
            set_field(r, 2, str_v("c"));
            marmot_dup(r);
            assert_eq!(marmot_unique(r), 0);
            marmot_drop(r);
            assert_eq!(marmot_unique(r), 1);
            let o = some(r, true);
            marmot_drop(o);
        });
    }

    #[test]
    fn decimals() {
        both(|| {
            let a = marmot_dec_parse(str_v_static("1.25"));
            let b = marmot_dec_from_int(3);
            let c = marmot_dec_mul(field(a, 1), b);
            let t = marmot_dec_to_string(c);
            assert_eq!(text(t), "3.75");
            for v in [a, b, c, t] {
                marmot_drop(v);
            }
        });
    }

    /// A string the test keeps for the whole run (immortal, like a literal).
    fn str_v_static(x: &'static str) -> V {
        lit(x)
    }

    /// A nested value of type `{ m: Map<string, string[]>, n: int, s: string }`.
    const NESTED: &str = "r3:1:mmsas1:ni1:ss";

    fn nested() -> V {
        let list = marmot_arr_push(marmot_arr_push(marmot_arr_new(1), str_v("a")), str_v("b"));
        let m = marmot_map_set(marmot_map_new(1, 1), str_v("key"), list);
        let r = marmot_alloc(3, 0b101, shape(&["m", "n", "s"]));
        set_field(r, 0, m);
        set_field(r, 1, -5);
        set_field(r, 2, str_v("✓ text"));
        r
    }

    #[test]
    fn worker_copies_are_deep_and_freed() {
        both(|| {
            let (ptr, len) = desc(NESTED);
            let v = nested();
            let copy = from_plain(to_plain(v, true));
            assert_eq!(marmot_equals(v, copy, ptr, len), 1);
            // nothing is shared between the two
            assert_eq!(strong(field(v, 0)), 1);
            assert_eq!(strong(field(copy, 0)), 1);
            marmot_drop(v);
            let j = marmot_json_encode(copy, ptr, len);
            let t = marmot_json_stringify(j);
            assert_eq!(text(t), r#"{"m":{"key":["a","b"]},"n":-5,"s":"✓ text"}"#);
            marmot_drop(copy);
            marmot_drop(j);
            let back = marmot_json_decode(t, ptr, len);
            assert_eq!(text(field(back, 0)), "ok");
            marmot_drop(t);
            marmot_drop(back);
        });
    }

    #[test]
    fn a_value_equals_itself() {
        // `equals(x, x)`: both sides are the same object (two views of it at once)
        both(|| {
            let (ptr, len) = desc(NESTED);
            let v = nested();
            assert_eq!(marmot_equals(v, v, ptr, len), 1);
            let m = field(v, 0);
            let (mp, ml) = desc("msas");
            assert_eq!(marmot_equals(m, m, mp, ml), 1);
            let xs = marmot_arr_push(marmot_arr_new(1), str_v("a"));
            let (ap, al) = desc("as");
            assert_eq!(marmot_equals(xs, xs, ap, al), 1);
            // `[...xs, ...xs]` when `xs` is the only reference: extended with itself
            marmot_dup(xs);
            let ys = marmot_arr_extend(xs, xs);
            assert_eq!(marmot_arr_len(ys), 2);
            marmot_drop(xs);
            let one = marmot_arr_push(marmot_arr_new(1), str_v("b"));
            let two = marmot_arr_extend(one, one);
            let j = marmot_arr_join(two, lit(","));
            assert_eq!(text(j), "b,b");
            for x in [v, ys, two, j] {
                marmot_drop(x);
            }
        });
    }

    #[test]
    fn json_decode_errors_free_what_was_built() {
        both(|| {
            let (ptr, len) = desc(NESTED);
            for bad in [
                r#"{"m":{"key":["a",1]},"n":1,"s":"x"}"#,
                r#"{"m":{"key":["a"]},"n":1.5,"s":"x"}"#,
                r#"{"m":{"key":["a"]},"n":1}"#,
                r#"{"m":{"k1":["a"],"k2":"no"},"n":1,"s":"x"}"#,
                "not json",
            ] {
                let t = str_v(bad);
                let r = marmot_json_decode(t, ptr, len);
                assert_eq!(text(field(r, 1)), "err", "{bad}");
                marmot_drop(t);
                marmot_drop(r);
            }
        });
    }

    // Check mode itself: each misuse must stop the program (exit code 102). Stopping ends the
    // process, so each case runs in a child process: this test program again, given the name.

    fn stops(name: &str, f: impl FnOnce()) {
        if std::env::var("MARMOT_RT_CHILD").as_deref() == Ok(name) {
            RC_CHECK_HERE.with(|c| c.set(true));
            f();
            std::process::exit(0);
        }
        let exe = std::env::current_exe().expect("test program");
        let out = std::process::Command::new(exe)
            .args([name, "--exact", "--test-threads=1", "--nocapture"])
            .env("MARMOT_RT_CHILD", name)
            .output()
            .expect("runs");
        let err = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(102), "{err}");
        assert!(err.contains("marmot: memory error: a value was used after it was freed"), "{err}");
    }

    #[test]
    #[cfg_attr(miri, ignore = "starts a process")]
    fn check_mode_catches_a_double_free() {
        stops("tests::check_mode_catches_a_double_free", || {
            let a = str_v("x");
            marmot_drop(a);
            marmot_drop(a);
        });
    }

    #[test]
    #[cfg_attr(miri, ignore = "starts a process")]
    fn check_mode_catches_a_dup_after_free() {
        stops("tests::check_mode_catches_a_dup_after_free", || {
            let a = marmot_arr_new(0);
            marmot_drop(a);
            marmot_dup(a);
        });
    }

    #[test]
    #[cfg_attr(miri, ignore = "starts a process")]
    fn check_mode_catches_a_read_after_free() {
        stops("tests::check_mode_catches_a_read_after_free", || {
            let m = marmot_map_new(1, 0);
            marmot_drop(m);
            marmot_map_len(m);
        });
    }

    #[test]
    #[cfg_attr(miri, ignore = "starts a process")]
    fn check_mode_catches_a_freed_field() {
        stops("tests::check_mode_catches_a_freed_field", || {
            // a record freed while someone still reads a heap field through it
            let r = marmot_alloc(1, 1, shape(&["s"]));
            set_field(r, 0, str_v("x"));
            let stale = r;
            marmot_drop(r);
            marmot_str_len(field(stale, 0));
        });
    }

    #[test]
    #[cfg_attr(miri, ignore = "starts a process")]
    fn check_mode_catches_a_child_freed_twice() {
        stops("tests::check_mode_catches_a_child_freed_twice", || {
            // the record dropped its field, then the field is dropped again
            let x = str_v("x");
            let r = marmot_alloc(1, 1, shape(&["s"]));
            set_field(r, 0, x);
            marmot_drop(r);
            marmot_drop(x);
        });
    }
}
