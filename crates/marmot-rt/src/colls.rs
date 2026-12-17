use super::*;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BinaryHeap, VecDeque};

// ---------- `VecDeque<T>`, `BinaryHeap<T>`, `BTreeMap<K, V>` (marmot extras) ----------
//
// All three are one runtime object, `CollObj`: words `[tag, kind, …]` and one of the Rust
// standard collections. They are values like arrays: a change on a local variable
// (`d.pushBack(x)` …) updates the object in place when the variable holds the only reference
// and copies it first when not (`make_mut`). Elements are raw words as everywhere in the
// runtime; `heap_v` (and `string_keys`) say which of them are references to drop.

const DEQUE: i64 = 0;
const HEAP: i64 = 1;
const SORTED: i64 = 2;

/// A key of a `BTreeMap`: its raw word and how to order it. Ints in numeric order, doubles by
/// `total_cmp` after folding -0 into +0 and every NaN into one (so SameValueZero, as a `Map`
/// key, and NaN sorts last), strings in UTF-16 code unit order as JS's `<` does.
#[derive(Clone, Copy)]
pub(crate) struct SKey {
    word: V,
    kind: i64,
}

fn utf16_cmp(a: &str, b: &str) -> Ordering {
    // the common prefix is the same in both encodings: compare from the first byte that differs
    let n = a.bytes().zip(b.bytes()).take_while(|(x, y)| x == y).count();
    let mut n = n;
    while n > 0 && !(a.is_char_boundary(n) && b.is_char_boundary(n)) {
        n -= 1;
    }
    a[n..].encode_utf16().cmp(b[n..].encode_utf16())
}

impl Ord for SKey {
    fn cmp(&self, o: &Self) -> Ordering {
        match self.kind {
            1 => utf16_cmp(s(self.word), s(o.word)),
            2 => f64::from_bits(self.word as u64).total_cmp(&f64::from_bits(o.word as u64)),
            _ => self.word.cmp(&o.word),
        }
    }
}
impl PartialOrd for SKey {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl PartialEq for SKey {
    fn eq(&self, o: &Self) -> bool {
        self.cmp(o) == Ordering::Equal
    }
}
impl Eq for SKey {}

/// An entry of a `BinaryHeap`: the largest key first; among equal keys the one pushed first
/// (so a pop order never depends on the heap's inner layout). The key is kept as the integer
/// that orders like `f64::total_cmp`, so a comparison is two integer compares.
struct HeapItem {
    ord: i64,
    seq: u64,
    val: V,
}

/// Flips the low bits of a negative word (its own inverse): the bits of a double become the
/// integer that orders like `f64::total_cmp`, and back.
fn flip(b: i64) -> i64 {
    b ^ (((b >> 63) as u64) >> 1) as i64
}

fn total_key(key: f64) -> i64 {
    flip(key.to_bits() as i64)
}

fn key_of_total(ord: i64) -> f64 {
    f64::from_bits(flip(ord) as u64)
}

impl Ord for HeapItem {
    fn cmp(&self, o: &Self) -> Ordering {
        self.ord.cmp(&o.ord).then(o.seq.cmp(&self.seq))
    }
}
impl PartialOrd for HeapItem {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl PartialEq for HeapItem {
    fn eq(&self, o: &Self) -> bool {
        self.cmp(o) == Ordering::Equal
    }
}
impl Eq for HeapItem {}

enum Data {
    Deque(VecDeque<V>),
    Heap(BinaryHeap<HeapItem>, u64),
    Sorted(BTreeMap<SKey, V>),
}

#[repr(C)]
pub(crate) struct CollObj {
    tag: i64,
    kind: i64,
    /// Values (deque elements, heap items, map values) are references to drop.
    heap_v: bool,
    /// Keys are strings (maps only).
    string_keys: bool,
    key_kind: i64,
    data: Data,
}

impl CollObj {
    fn drop_all(&mut self) {
        let (hv, sk) = (self.heap_v, self.string_keys);
        let d = |x: V, h: bool| {
            if h {
                marmot_drop(x);
            }
        };
        match std::mem::replace(&mut self.data, Data::Deque(VecDeque::new())) {
            Data::Deque(q) => q.into_iter().for_each(|x| d(x, hv)),
            Data::Heap(h, _) => h.into_iter().for_each(|i| d(i.val, hv)),
            Data::Sorted(m) => m.into_iter().for_each(|(k, v)| {
                d(k.word, sk);
                d(v, hv);
            }),
        }
    }
    /// Check mode: nothing left and the tag says freed.
    pub(crate) fn poison(&mut self) {
        self.drop_all();
        self.tag = POISON;
    }
}

impl CollObj {
    /// A copy that shares nothing (the elements are dup'ed). The live count is the caller's.
    fn copy(&self) -> CollObj {
        let (hv, sk) = (self.heap_v, self.string_keys);
        let data = match &self.data {
            Data::Deque(q) => Data::Deque(q.iter().map(|x| dup_if(hv, *x)).collect()),
            Data::Heap(h, n) => {
                Data::Heap(h.iter().map(|i| HeapItem { ord: i.ord, seq: i.seq, val: dup_if(hv, i.val) }).collect(), *n)
            }
            Data::Sorted(m) => {
                Data::Sorted(m.iter().map(|(k, v)| (SKey { word: dup_if(sk, k.word), ..*k }, dup_if(hv, *v))).collect())
            }
        };
        CollObj { tag: T_COLL, kind: self.kind, heap_v: hv, string_keys: sk, key_kind: self.key_kind, data }
    }
}

impl Clone for CollObj {
    fn clone(&self) -> Self {
        live_add(1);
        self.copy()
    }
}

impl Drop for CollObj {
    fn drop(&mut self) {
        live_add(-1);
        self.drop_all();
    }
}

fn coll<'a>(p: V) -> &'a CollObj {
    live(p);
    // SAFETY: p is a live collection.
    unsafe { &*(p as *const CollObj) }
}

/// The collection to update; `p` is the only holder (from `make_mut`).
fn coll_mut<'a>(p: V) -> &'a mut CollObj {
    live(p);
    // SAFETY: p is a live collection with a single holder.
    unsafe { &mut *(p as *mut CollObj) }
}

fn deque(c: &CollObj) -> &VecDeque<V> {
    match &c.data {
        Data::Deque(q) => q,
        _ => panic_msg("not a VecDeque"),
    }
}
fn deque_mut(c: &mut CollObj) -> &mut VecDeque<V> {
    match &mut c.data {
        Data::Deque(q) => q,
        _ => panic_msg("not a VecDeque"),
    }
}
fn sorted(c: &CollObj) -> &BTreeMap<SKey, V> {
    match &c.data {
        Data::Sorted(m) => m,
        _ => panic_msg("not a BTreeMap"),
    }
}
fn sorted_mut(c: &mut CollObj) -> &mut BTreeMap<SKey, V> {
    match &mut c.data {
        Data::Sorted(m) => m,
        _ => panic_msg("not a BTreeMap"),
    }
}

/// `new VecDeque<T>()` (kind 0), `new BinaryHeap<T>()` (1), `new BTreeMap<K, V>()` (2).
/// `key_kind`: 0 int, 1 string, 2 number (maps only); `heap_v`: the values are references.
#[no_mangle]
pub extern "C" fn marmot_coll_new(kind: i64, key_kind: i64, heap_v: i64) -> V {
    let data = match kind {
        DEQUE => Data::Deque(VecDeque::new()),
        HEAP => Data::Heap(BinaryHeap::new(), 0),
        _ => Data::Sorted(BTreeMap::new()),
    };
    new_obj(CollObj {
        tag: T_COLL,
        kind,
        heap_v: heap_v != 0,
        string_keys: kind == SORTED && key_kind == 1,
        key_kind,
        data,
    })
}

/// The number of elements (borrowed).
#[no_mangle]
pub extern "C" fn marmot_coll_len(c: V) -> i64 {
    match &coll(c).data {
        Data::Deque(q) => q.len() as i64,
        Data::Heap(h, _) => h.len() as i64,
        Data::Sorted(m) => m.len() as i64,
    }
}

/// `c.clone()`: a copy that shares nothing (borrowed).
#[no_mangle]
pub extern "C" fn marmot_coll_clone(c: V) -> V {
    new_obj(coll(c).copy())
}

/// `c.clear()` on a local: the same kind, empty (consumes `c`).
#[no_mangle]
pub extern "C" fn marmot_coll_clear(c: V) -> V {
    let o = coll(c);
    let fresh = marmot_coll_new(o.kind, o.key_kind, i64::from(o.heap_v));
    marmot_drop(c);
    fresh
}

fn some_of(heap: bool, v: V) -> V {
    some(v, heap)
}

// ---------- VecDeque ----------

/// `d.pushBack(x)` / `d.pushFront(x)` (front: 1): consumes `c` and `x`.
#[no_mangle]
pub extern "C" fn marmot_deque_push(c: V, x: V, front: i64) -> V {
    let c = make_mut::<CollObj>(c);
    let q = deque_mut(coll_mut(c));
    if front != 0 {
        q.push_front(x);
    } else {
        q.push_back(x);
    }
    c
}

/// `d.popBack()` / `d.popFront()` (front: 1) as a statement: consumes `c`, drops the element.
#[no_mangle]
pub extern "C" fn marmot_deque_pop(c: V, front: i64) -> V {
    if deque(coll(c)).is_empty() {
        return c;
    }
    let c = make_mut::<CollObj>(c);
    let o = coll_mut(c);
    let hv = o.heap_v;
    let q = deque_mut(o);
    let x = if front != 0 { q.pop_front() } else { q.pop_back() };
    if let (Some(x), true) = (x, hv) {
        marmot_drop(x);
    }
    c
}

/// `d.front()` (`last` 0), `d.back()` (`last` 1): an `Option` (borrowed `c`).
#[no_mangle]
pub extern "C" fn marmot_deque_end(c: V, last: i64) -> V {
    let o = coll(c);
    let q = deque(o);
    match if last != 0 { q.back() } else { q.front() } {
        Some(x) => some_of(o.heap_v, dup_if(o.heap_v, *x)),
        None => none_of(o.heap_v),
    }
}

/// `d.front() ?? x`, `d.back() ?? x` (`last` 1) of scalar elements: no `Option` is made.
#[no_mangle]
pub extern "C" fn marmot_deque_end_or(c: V, last: i64, default: V) -> V {
    let q = deque(coll(c));
    match if last != 0 { q.back() } else { q.front() } {
        Some(x) => *x,
        None => default,
    }
}

/// `d.get(i) ?? x` of scalar elements.
#[no_mangle]
pub extern "C" fn marmot_deque_get_or(c: V, i: i64, default: V) -> V {
    usize::try_from(i).ok().and_then(|i| deque(coll(c)).get(i)).copied().unwrap_or(default)
}

/// `m.get(k) ?? x` of scalar values.
#[no_mangle]
pub extern "C" fn marmot_sorted_get_or(c: V, k: V, default: V) -> V {
    let o = coll(c);
    sorted(o).get(&key_of(o, k)).copied().unwrap_or(default)
}

/// `d.get(i)`: an `Option` (a position outside is `undefined`).
#[no_mangle]
pub extern "C" fn marmot_deque_get(c: V, i: i64) -> V {
    let o = coll(c);
    match usize::try_from(i).ok().and_then(|i| deque(o).get(i)) {
        Some(x) => some_of(o.heap_v, dup_if(o.heap_v, *x)),
        None => none_of(o.heap_v),
    }
}

/// `d.toVec()`: the elements front to back as an array.
#[no_mangle]
pub extern "C" fn marmot_deque_to_vec(c: V) -> V {
    let o = coll(c);
    let hv = o.heap_v;
    new_arr(i64::from(hv), deque(o).iter().map(|x| dup_if(hv, *x)).collect())
}

// ---------- BinaryHeap ----------

/// `h.push(key, item)`: consumes `c` and `item`; `key` is the bits of a `number`.
#[no_mangle]
pub extern "C" fn marmot_heap_push(c: V, key: V, item: V) -> V {
    let c = make_mut::<CollObj>(c);
    if let Data::Heap(h, n) = &mut coll_mut(c).data {
        h.push(HeapItem { ord: total_key(f64::from_bits(key as u64)), seq: *n, val: item });
        *n += 1;
    }
    c
}

/// `h.pop()` as a statement: consumes `c` and drops the item with the largest key.
#[no_mangle]
pub extern "C" fn marmot_heap_pop(c: V) -> V {
    if marmot_coll_len(c) == 0 {
        return c;
    }
    let c = make_mut::<CollObj>(c);
    let o = coll_mut(c);
    let hv = o.heap_v;
    if let Data::Heap(h, _) = &mut o.data {
        if let (Some(i), true) = (h.pop(), hv) {
            marmot_drop(i.val);
        }
    }
    c
}

/// `h.peek()`: `[key, item]` of the largest key, or `undefined` (borrowed `c`).
#[no_mangle]
pub extern "C" fn marmot_heap_peek(c: V) -> V {
    let o = coll(c);
    let Data::Heap(h, _) = &o.data else { panic_msg("not a BinaryHeap") };
    match h.peek() {
        Some(i) => some(
            record(&[("0", key_of_total(i.ord).to_bits() as V, false), ("1", dup_if(o.heap_v, i.val), o.heap_v)]),
            true,
        ),
        None => none_h(),
    }
}

/// `for (const [key, item] of h)`: `[key, item][]` in the order `pop` would give them (largest key
/// first, equal keys in push order), borrowed `c`. Rust's `iter()` order depends on the heap's
/// layout; this one does not.
#[no_mangle]
pub extern "C" fn marmot_heap_items(c: V) -> V {
    let o = coll(c);
    let Data::Heap(h, _) = &o.data else { panic_msg("not a BinaryHeap") };
    let mut items: Vec<&HeapItem> = h.iter().collect();
    items.sort_unstable_by(|a, b| b.cmp(a));
    let hv = o.heap_v;
    new_arr(
        1,
        items
            .into_iter()
            .map(|i| record(&[("0", key_of_total(i.ord).to_bits() as V, false), ("1", dup_if(hv, i.val), hv)]))
            .collect(),
    )
}

// ---------- BTreeMap ----------

fn key_of(o: &CollObj, k: V) -> SKey {
    let word = if o.key_kind == 2 {
        // SameValueZero: -0 is +0, every NaN is one key
        let x = f64::from_bits(k as u64);
        if x == 0.0 {
            0
        } else if x.is_nan() {
            f64::NAN.to_bits() as i64
        } else {
            k
        }
    } else {
        k
    };
    SKey { word, kind: o.key_kind }
}

/// `m.set(k, v)`: consumes `c`, `k` and `v`.
#[no_mangle]
pub extern "C" fn marmot_sorted_set(c: V, k: V, v: V) -> V {
    let c = make_mut::<CollObj>(c);
    let o = coll_mut(c);
    let (hv, sk) = (o.heap_v, o.string_keys);
    let key = key_of(o, k);
    if let Some(old) = sorted_mut(o).insert(key, v) {
        if hv {
            marmot_drop(old);
        }
        // the map keeps the first key's reference
        if sk {
            marmot_drop(k);
        }
    }
    c
}

/// `m.delete(k)`: consumes `c`, borrows `k`.
#[no_mangle]
pub extern "C" fn marmot_sorted_delete(c: V, k: V) -> V {
    let key = key_of(coll(c), k);
    if !sorted(coll(c)).contains_key(&key) {
        return c;
    }
    let c = make_mut::<CollObj>(c);
    let o = coll_mut(c);
    let (hv, sk) = (o.heap_v, o.string_keys);
    if let Some((kk, v)) = sorted_mut(o).remove_entry(&key) {
        if sk {
            marmot_drop(kk.word);
        }
        if hv {
            marmot_drop(v);
        }
    }
    c
}

/// `m.get(k)`: an `Option` (borrowed).
#[no_mangle]
pub extern "C" fn marmot_sorted_get(c: V, k: V) -> V {
    let o = coll(c);
    match sorted(o).get(&key_of(o, k)) {
        Some(v) => some_of(o.heap_v, dup_if(o.heap_v, *v)),
        None => none_of(o.heap_v),
    }
}

#[no_mangle]
pub extern "C" fn marmot_sorted_has(c: V, k: V) -> i64 {
    let o = coll(c);
    i64::from(sorted(o).contains_key(&key_of(o, k)))
}

/// `[key, value]` as the tuple record the compiler knows (`{ "0": K, "1": V }`).
fn entry(o: &CollObj, k: &SKey, v: V) -> V {
    record(&[("0", dup_if(o.string_keys, k.word), o.string_keys), ("1", dup_if(o.heap_v, v), o.heap_v)])
}

/// `m.firstEntry()` (`last` 0) / `m.lastEntry()` (`last` 1): `[key, value]` or `undefined`.
#[no_mangle]
pub extern "C" fn marmot_sorted_end(c: V, last: i64) -> V {
    let o = coll(c);
    let m = sorted(o);
    match if last != 0 { m.last_key_value() } else { m.first_key_value() } {
        Some((k, v)) => some(entry(o, k, *v), true),
        None => none_h(),
    }
}

/// `m.popFirst()` / `m.popLast()` as a statement: consumes `c`, drops the entry.
#[no_mangle]
pub extern "C" fn marmot_sorted_pop(c: V, last: i64) -> V {
    if marmot_coll_len(c) == 0 {
        return c;
    }
    let c = make_mut::<CollObj>(c);
    let o = coll_mut(c);
    let (hv, sk) = (o.heap_v, o.string_keys);
    let m = sorted_mut(o);
    if let Some((k, v)) = if last != 0 { m.pop_last() } else { m.pop_first() } {
        if sk {
            marmot_drop(k.word);
        }
        if hv {
            marmot_drop(v);
        }
    }
    c
}

/// `m.keys()`, `m.values()`: arrays in key order (borrowed).
#[no_mangle]
pub extern "C" fn marmot_sorted_keys(c: V) -> V {
    let o = coll(c);
    new_arr(i64::from(o.string_keys), sorted(o).keys().map(|k| dup_if(o.string_keys, k.word)).collect())
}

#[no_mangle]
pub extern "C" fn marmot_sorted_values(c: V) -> V {
    let o = coll(c);
    new_arr(i64::from(o.heap_v), sorted(o).values().map(|v| dup_if(o.heap_v, *v)).collect())
}

/// `m.entries()`: `[key, value][]` in key order.
#[no_mangle]
pub extern "C" fn marmot_sorted_entries(c: V) -> V {
    let o = coll(c);
    new_arr(1, sorted(o).iter().map(|(k, v)| entry(o, k, *v)).collect())
}

/// `m.range(lo, hi)`: the entries with `lo <= key < hi` in key order (borrowed).
#[no_mangle]
pub extern "C" fn marmot_sorted_range(c: V, lo: V, hi: V) -> V {
    let o = coll(c);
    let (a, b) = (key_of(o, lo), key_of(o, hi));
    if a >= b {
        return new_arr(1, Vec::new());
    }
    new_arr(1, sorted(o).range(a..b).map(|(k, v)| entry(o, k, *v)).collect())
}

#[cfg(test)]
pub(crate) fn total_key_for_test(k: f64) -> i64 {
    total_key(k)
}

#[cfg(test)]
pub(crate) fn key_back_for_test(o: i64) -> f64 {
    key_of_total(o)
}
