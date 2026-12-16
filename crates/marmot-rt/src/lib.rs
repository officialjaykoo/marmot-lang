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

/// Hash map with foldhash (a fast hasher; per-process random seed) instead of SipHash.
pub(crate) type HashMap<K, V> = std::collections::HashMap<K, V, foldhash::fast::RandomState>;
use std::io::Write;
use std::mem::ManuallyDrop;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};

type V = i64;

/// mimalloc (MIT, `mimalloc` crate) is the allocator of every program: records, strings and
/// arrays are many small `Rc` blocks, which it serves from thread-local pages much faster than
/// the system allocator (the Windows heap above all). Each thread already has its own values,
/// which is the case mimalloc is built for. Not under `cargo test` / Miri, which cannot run C.
#[cfg(not(any(test, miri)))]
#[global_allocator]
static ALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;

const T_REC: i64 = 0;
const T_STR: i64 = 1;
const T_ARR: i64 = 2;
const T_MAP: i64 = 3;
const T_DEC: i64 = 4;
/// A typed array (`Int32Array` …), see `typed.rs`.
const T_TA: i64 = 5;
/// A bit set (`BitSet`), see `bits.rs`.
const T_BIT: i64 = 6;
/// A `VecDeque`, `BinaryHeap` or `BTreeMap`, see `colls.rs`.
const T_COLL: i64 = 7;
const REC_HEADER: usize = 3;
/// Tag bit of an immortal value (string literals): `dup` and `drop` leave it alone.
const IMMORTAL: i64 = 1 << 62;
/// `float` values that convert to `int` exactly: [-2^63, 2^63).
const INT_LIMIT: f64 = 9_223_372_036_854_775_808.0;
/// First word of a value freed in check mode (`MARMOT_RC_CHECK=1`); no live value has this tag.
const POISON: i64 = 0xad;
/// A value that is always freed: the heap fields of a freed record point here.
static POISONED: i64 = POISON;

static LIVE: AtomicI64 = AtomicI64::new(0);
static REUSED: AtomicI64 = AtomicI64::new(0);
/// Updates in place that compiled code makes itself (array writes and appends): it adds 1 with
/// a plain load and store (a statistic for `MARMOT_LEAK_CHECK`; exact on one thread).
#[no_mangle]
pub static marmot_reused_inline: AtomicI64 = AtomicI64::new(0);
/// 1 when `MARMOT_LEAK_CHECK` is set: only then does compiled code count those updates (a counter
/// every write adds to would make all of them wait for the one before).
#[no_mangle]
pub static marmot_count_reuse: AtomicI64 = AtomicI64::new(0);
thread_local! {
    /// Values made minus values freed on this thread (each thread has its own heap): a request
    /// or a worker message must leave it as it found it.
    static HERE_LIVE: std::cell::Cell<i64> = const { std::cell::Cell::new(0) };
}

fn live_add(n: i64) {
    // counted only when `MARMOT_LEAK_CHECK` is set (and in the runtime's own tests): an atomic
    // add and a thread-local access on every allocation and free are not free
    if cfg!(test) || marmot_count_reuse.load(Ordering::Relaxed) != 0 {
        LIVE.fetch_add(n, Ordering::Relaxed);
        HERE_LIVE.with(|c| c.set(c.get() + n));
    }
}

/// `n` values a crashed thread left allocated for good (its frames cannot be unwound): they
/// leave the live count, so the leak check reports only real leaks.
fn live_abandon(n: i64) {
    if cfg!(test) || marmot_count_reuse.load(Ordering::Relaxed) != 0 {
        LIVE.fetch_sub(n, Ordering::Relaxed);
    }
}

/// Moves `n` values to this thread's live count (a message graph arriving, `n` > 0, or leaving).
fn here_shift(n: i64) {
    if cfg!(test) || marmot_count_reuse.load(Ordering::Relaxed) != 0 {
        HERE_LIVE.with(|c| c.set(c.get() + n));
    }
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
    /// The length in UTF-16 units once known (0: not counted yet; an empty string is 0 anyway).
    /// Compiled code reads this word for `s.length` and calls the runtime only when it is 0.
    /// The text is ASCII exactly when this equals the byte length. Reset when the builder
    /// changes the text, kept up to date when an append extends it.
    len16: std::cell::Cell<usize>,
    s: Text,
    /// The index of a non-ASCII string, made when a position is first needed (null: none; ASCII
    /// text never gets one, its positions are byte offsets). An owned `Box<StrIndex>`, freed when
    /// the string is, replaced or cleared when the builder changes the text.
    index: std::cell::Cell<*mut StrIndex>,
}

/// Tag bit of a string that is a view into another string (zero-copy substring, `strings.rs`
/// "String views"): `s` is a `Text` that borrows the root's bytes (capacity 0, never
/// freed or grown) and `index` holds the parent string (a `V`), which the view keeps alive.
const VIEW: i64 = 1 << 60;
/// Tag bit of a view whose `StrIndex` lives in the side table (`strings.rs`).
const VIEW_INDEXED: i64 = 1 << 59;

/// The text of a string: the three words of a `String` (pointer, length, capacity), owning its
/// bytes when the capacity is not 0. A capacity of 0 owns nothing (the empty string, or the bytes
/// of a view, which borrow their root's), so dropping it frees nothing.
struct Text {
    ptr: *mut u8,
    len: usize,
    cap: usize,
}

impl Text {
    fn new(s: String) -> Text {
        let mut s = ManuallyDrop::new(s);
        Text { ptr: s.as_mut_ptr(), len: s.len(), cap: s.capacity() }
    }

    /// The `len` bytes at `ptr` (UTF-8, owned by someone else who outlives the text).
    ///
    /// # Safety
    /// The bytes must stay valid and unchanged for as long as the text lives.
    unsafe fn borrowed(ptr: *const u8, len: usize) -> Text {
        Text { ptr: ptr as *mut u8, len, cap: 0 }
    }

    /// Appends to an owned text (never a view's: the caller checks).
    fn push_str(&mut self, add: &str) {
        debug_assert!(self.cap != 0 || self.len == 0, "append to a borrowed text");
        // SAFETY: the three words came from a `String` (`new`) and nothing else owns them.
        let mut s = unsafe { String::from_raw_parts(self.ptr, self.len, self.cap) };
        s.push_str(add);
        // SAFETY: the old words were handed to `s` above (it may have moved the buffer), so the old
        // value must not be dropped: write the new one over it.
        unsafe { std::ptr::write(self, Text::new(s)) };
    }
}

impl std::ops::Deref for Text {
    type Target = str;
    fn deref(&self) -> &str {
        // SAFETY: `ptr` points to `len` bytes of valid UTF-8 (an empty `String`'s dangling pointer
        // for length 0).
        unsafe { std::str::from_utf8_unchecked(std::slice::from_raw_parts(self.ptr, self.len)) }
    }
}

impl std::fmt::Write for Text {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        self.push_str(s);
        Ok(())
    }
}

impl Drop for Text {
    fn drop(&mut self) {
        if self.cap != 0 {
            // SAFETY: an owned text holds the words of a `String` (`new`).
            drop(unsafe { String::from_raw_parts(self.ptr, self.len, self.cap) });
        }
    }
}

/// What a non-ASCII string keeps for UTF-16 positions, each part made when first used.
struct StrIndex {
    /// Its UTF-16 units.
    units: std::cell::OnceCell<Box<[u16]>>,
    /// Checkpoints between UTF-16 positions and byte offsets of a long string (`strings.rs`,
    /// `Marks`): `(unit position, byte offset)` of a character start about every 64 units.
    marks: std::cell::OnceCell<Vec<(usize, usize)>>,
    /// The last converted `(unit position, byte offset)`: a scan that moves forward (a loop of
    /// `indexOf(x, from)` calls) starts there instead of at a checkpoint.
    hint: std::cell::Cell<(usize, usize)>,
}

impl StrObj {
    fn new(tag: i64, s: String) -> StrObj {
        StrObj { tag, len16: Default::default(), s: Text::new(s), index: std::cell::Cell::new(std::ptr::null_mut()) }
    }

    fn is_view(&self) -> bool {
        self.tag & VIEW != 0
    }

    /// Forgets everything derived from the text (it changed). Owned strings only.
    fn reset_caches(&self) {
        self.len16.set(0);
        let p = self.index.replace(std::ptr::null_mut());
        if !p.is_null() {
            // SAFETY: `p` came from `Box::into_raw` in `index` and is owned by this string.
            drop(unsafe { Box::from_raw(p) });
        }
    }
}

/// Words `[tag, heap, ptr, len, cap]`: compiled code reads the last three (see `RVec`).
#[repr(C)]
struct ArrObj {
    tag: i64,
    /// 1 when elements are heap values; `PACKED` (2) when they are booleans stored one byte each
    /// (made by an array literal of booleans; compiled code reads both forms; any other use
    /// from the runtime turns the array into the word form first, `collections::unpack`).
    heap: i64,
    v: RVec,
    /// The shape hash of the records of an `INLINE` array (0 otherwise).
    shape: i64,
}

/// `ArrObj::heap` of an array of booleans stored one byte each.
const PACKED: i64 = 2;

/// `ArrObj::heap & 0xff` of an array of records that hold only numbers and booleans, stored
/// inline (Go's `[]struct`): the fields of element `i` are the `stride` words (`heap >> 8`) at
/// `ptr + i * stride * 8`, in the order of a record's fields; `len` and `cap` count elements.
/// Compiled code reads fields straight from there (`for...of`, `xs[i].f`); every other use
/// turns the array into an array of record values first (`collections::unpack`), as for `PACKED`.
const INLINE: i64 = 3;

/// The elements of an array: a `Vec<V>` with a fixed C layout `[ptr, len, cap]`, so that
/// compiled code reads and writes elements and the length without calling the runtime
/// (`ArrObj` words 2–4; see the compiler's `native/func/arrays.rs`). Converted to a `Vec` for
/// every change of length.
#[repr(C)]
pub(crate) struct RVec {
    ptr: *mut V,
    len: usize,
    cap: usize,
}

impl RVec {
    pub(crate) fn from_vec(v: Vec<V>) -> Self {
        let mut v = ManuallyDrop::new(v);
        RVec { ptr: v.as_mut_ptr(), len: v.len(), cap: v.capacity() }
    }

    pub(crate) fn into_vec(self) -> Vec<V> {
        let me = ManuallyDrop::new(self);
        // SAFETY: the three words come from a `Vec<V>` (`from_vec`) and nothing else owns them.
        unsafe { Vec::from_raw_parts(me.ptr, me.len, me.cap) }
    }

    pub(crate) fn from_bytes(v: Vec<u8>) -> Self {
        let mut v = ManuallyDrop::new(v);
        RVec { ptr: v.as_mut_ptr() as *mut V, len: v.len(), cap: v.capacity() }
    }

    /// The bytes of a packed array (`PACKED`).
    pub(crate) fn into_bytes(self) -> Vec<u8> {
        let me = ManuallyDrop::new(self);
        // SAFETY: the three words come from a `Vec<u8>` (`from_bytes`) and nothing else owns them.
        unsafe { Vec::from_raw_parts(me.ptr as *mut u8, me.len, me.cap) }
    }

    pub(crate) fn bytes(&self) -> &[u8] {
        // SAFETY: `ptr` points to `len` initialized bytes of a packed array.
        unsafe { std::slice::from_raw_parts(self.ptr as *const u8, self.len) }
    }

    /// Changes the elements as a `Vec` (its length may change).
    pub(crate) fn with<R>(&mut self, f: impl FnOnce(&mut Vec<V>) -> R) -> R {
        let mut v = std::mem::take(self).into_vec();
        let r = f(&mut v);
        *self = RVec::from_vec(v);
        r
    }

    pub(crate) fn push(&mut self, x: V) {
        self.with(|v| v.push(x));
    }

    pub(crate) fn pop(&mut self) -> Option<V> {
        self.with(Vec::pop)
    }

    pub(crate) fn remove(&mut self, i: usize) -> V {
        self.with(|v| v.remove(i))
    }

    pub(crate) fn extend(&mut self, xs: impl IntoIterator<Item = V>) {
        self.with(|v| v.extend(xs));
    }
}

impl Default for RVec {
    fn default() -> Self {
        RVec::from_vec(Vec::new())
    }
}

impl Drop for RVec {
    fn drop(&mut self) {
        drop(std::mem::take(self).into_vec());
    }
}

impl Clone for RVec {
    fn clone(&self) -> Self {
        RVec::from_vec(self.to_vec())
    }
}

impl From<Vec<V>> for RVec {
    fn from(v: Vec<V>) -> Self {
        RVec::from_vec(v)
    }
}

impl std::ops::Deref for RVec {
    type Target = [V];
    fn deref(&self) -> &[V] {
        // SAFETY: `ptr` points to `len` initialized elements (or is the dangling pointer of an
        // empty `Vec`, valid for a slice of length 0).
        unsafe { std::slice::from_raw_parts(self.ptr, self.len) }
    }
}

impl std::ops::DerefMut for RVec {
    fn deref_mut(&mut self) -> &mut [V] {
        // SAFETY: as `deref`, and `&mut self` is the only access.
        unsafe { std::slice::from_raw_parts_mut(self.ptr, self.len) }
    }
}

impl IntoIterator for RVec {
    type Item = V;
    type IntoIter = std::vec::IntoIter<V>;
    fn into_iter(self) -> Self::IntoIter {
        self.into_vec().into_iter()
    }
}

impl<'a> IntoIterator for &'a RVec {
    type Item = &'a V;
    type IntoIter = std::slice::Iter<'a, V>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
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
    /// Slots of `keys` / `vals` whose entry was deleted (`m.delete(k)`): they leave the position
    /// tables at once but the slots go at the next positional read (`collections::map`), so a
    /// delete costs O(1) and order stays insertion order.
    tombs: Vec<usize>,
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
        StrObj::new(T_STR, self.s.to_string())
    }
}

impl Clone for ArrObj {
    fn clone(&self) -> Self {
        live_add(1);
        if self.heap == PACKED {
            return ArrObj { tag: T_ARR, heap: PACKED, v: RVec::from_bytes(self.v.bytes().to_vec()), shape: 0 };
        }
        if self.heap & 0xff == INLINE {
            return ArrObj { tag: T_ARR, heap: self.heap, v: inline_clone(self), shape: self.shape };
        }
        let v: Vec<V> = self.v.iter().map(|x| dup_if(self.heap == 1, *x)).collect();
        ArrObj { tag: T_ARR, heap: self.heap, v: v.into(), shape: 0 }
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
            tombs: self.tombs.clone(),
        }
    }
}

impl Drop for StrObj {
    fn drop(&mut self) {
        live_add(-1);
        if self.is_view() {
            self.release_view();
        } else {
            self.reset_caches();
        }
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
        if self.heap == PACKED {
            drop(std::mem::take(&mut self.v).into_bytes());
        } else if self.heap & 0xff == INLINE {
            inline_free(self);
        } else if self.heap == 1 {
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

mod arrayops;
mod bits;
mod capabilities;
mod collections;
mod colls;
mod decimal;
mod decode;
mod entry;
mod ext;
mod frames;
mod fsops;
mod hooks;
mod io;
mod json;
mod jsondecode;
mod jsonlines;
mod jsonout;
mod lines;
mod memory;
mod number;
mod records;
mod regex;
#[cfg(test)]
mod rt_tests;
mod setops;
mod stringify;
mod strings;
mod text;
mod threads;
mod transfer;
mod typed;
mod workers;

use bits::*;
use collections::*;
use colls::*;
use decimal::*;
use decode::*;
use entry::*;
#[allow(unused_imports)] // `ext_init` is called by `run`, which tests do not build
use ext::*;
use hooks::*;
use json::*;
use jsondecode::*;
use lines::*;
use memory::*;
use number::*;
use records::*;
use strings::*;
use threads::*;
use transfer::*;
use typed::*;
use workers::*;
