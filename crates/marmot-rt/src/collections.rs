use super::*;

// ---------- arrays ----------

/// Reads array `p` (several may be read at once, even the same one twice).
pub(crate) fn arr<'a>(p: V) -> &'a ArrObj {
    unpack(p);
    // SAFETY: p is a live array.
    unsafe { &*(p as *const ArrObj) }
}

/// A packed array (booleans one byte each) becomes the word form every runtime function reads.
pub(crate) fn unpack(p: V) {
    live(p);
    // SAFETY: p is a live array; no reference into it is alive while it changes form (every
    // accessor unpacks before it hands one out).
    unsafe {
        let o = &mut *(p as *mut ArrObj);
        if o.heap == PACKED {
            let bytes = std::mem::take(&mut o.v).into_bytes();
            o.v = bytes.iter().map(|b| V::from(*b)).collect::<Vec<V>>().into();
            o.heap = 0;
        } else if o.heap & 0xff == INLINE {
            // every element becomes a record of its own
            let stride = stride_of(o);
            let mut recs: Vec<V> = Vec::with_capacity(o.v.len);
            for k in 0..o.v.len {
                let r = marmot_alloc(stride as i64, 0, o.shape);
                for f in 0..stride {
                    // SAFETY: element `k` holds `stride` initialized words.
                    set_field(r, f, *o.v.ptr.add(k * stride + f));
                }
                recs.push(r);
            }
            inline_free(o);
            o.v = recs.into();
            o.heap = 1;
        }
    }
}

/// Updates array `p`, which the caller holds alone (made here, or from `make_mut`).
pub(crate) fn arr_mut<'a>(p: V) -> &'a mut ArrObj {
    unpack(p);
    // SAFETY: p is a live array with a single holder, and no other view of it is alive.
    unsafe { &mut *(p as *mut ArrObj) }
}

pub(crate) fn new_arr(heap: i64, v: Vec<V>) -> V {
    new_obj(ArrObj { tag: T_ARR, heap, v: v.into(), shape: 0 })
}

#[no_mangle]
pub extern "C" fn marmot_arr_new(heap: i64) -> V {
    if heap == PACKED {
        return new_obj(ArrObj { tag: T_ARR, heap, v: RVec::from_bytes(Vec::new()), shape: 0 });
    }
    new_arr(heap, Vec::new())
}

/// Adds an element to inline array `a` (consumed): the words at `fields`, one per field of the
/// records the array holds.
#[no_mangle]
pub extern "C" fn marmot_arr_push_fields(a: V, fields: *const V) -> V {
    let a = unique_arr(a);
    live(a);
    // SAFETY: `a` is held alone (`unique_arr`) and is inline (the compiler made it so); `fields`
    // points at its `stride` words.
    inline_push(unsafe { &mut *(a as *mut ArrObj) }, fields);
    a
}

/// Turns an inline array of records into an array of record values (a no-op for any other).
#[no_mangle]
pub extern "C" fn marmot_arr_unpack(p: V) {
    unpack(p);
}

/// A new empty array of records of `stride` number/boolean fields with shape hash `shape`,
/// stored inline (`INLINE`).
#[no_mangle]
pub extern "C" fn marmot_arr_new_inline(stride: i64, shape: i64) -> V {
    let empty = RVec { ptr: std::ptr::NonNull::<V>::dangling().as_ptr(), len: 0, cap: 0 };
    new_obj(ArrObj { tag: T_ARR, heap: INLINE | (stride << 8), v: empty, shape })
}

/// The words per element of inline array `o`.
fn stride_of(o: &ArrObj) -> usize {
    (o.heap >> 8) as usize
}

fn inline_layout(stride: usize, cap: usize) -> std::alloc::Layout {
    std::alloc::Layout::array::<V>(stride * cap).unwrap_or_else(|_| panic_msg("out of memory"))
}

/// Frees the buffer of inline array `o` (its elements hold no references) and leaves it empty.
pub(crate) fn inline_free(o: &mut ArrObj) {
    let (stride, cap) = (stride_of(o), o.v.cap);
    if cap != 0 {
        // SAFETY: the buffer was allocated by `inline_push` with this layout.
        unsafe { std::alloc::dealloc(o.v.ptr as *mut u8, inline_layout(stride, cap)) };
    }
    // the generic `RVec` drop must not free it again
    std::mem::forget(std::mem::take(&mut o.v));
}

pub(crate) fn inline_clone(o: &ArrObj) -> RVec {
    let stride = stride_of(o);
    if o.v.len == 0 {
        return RVec { ptr: std::ptr::NonNull::<V>::dangling().as_ptr(), len: 0, cap: 0 };
    }
    let words = o.v.len * stride;
    // SAFETY: a new buffer for `len` elements; the old one holds `words` initialized words.
    unsafe {
        let p = std::alloc::alloc(inline_layout(stride, o.v.len)) as *mut V;
        if p.is_null() {
            panic_msg("out of memory");
        }
        std::ptr::copy_nonoverlapping(o.v.ptr, p, words);
        RVec { ptr: p, len: o.v.len, cap: o.v.len }
    }
}

/// Adds one element (the `stride` field words at `fields`) to inline array `o`, held alone.
fn inline_push(o: &mut ArrObj, fields: *const V) {
    let stride = stride_of(o);
    if o.v.len == o.v.cap {
        let new_cap = (o.v.cap * 2).max(4);
        // SAFETY: grows (or makes) the buffer with the layout it was made with.
        unsafe {
            let p = if o.v.cap == 0 {
                std::alloc::alloc(inline_layout(stride, new_cap))
            } else {
                std::alloc::realloc(
                    o.v.ptr as *mut u8,
                    inline_layout(stride, o.v.cap),
                    inline_layout(stride, new_cap).size(),
                )
            } as *mut V;
            if p.is_null() {
                panic_msg("out of memory");
            }
            o.v.ptr = p;
            o.v.cap = new_cap;
        }
    }
    // SAFETY: there is room for one more element, and `fields` holds `stride` words.
    unsafe { std::ptr::copy_nonoverlapping(fields, o.v.ptr.add(o.v.len * stride), stride) };
    o.v.len += 1;
}

#[no_mangle]
pub extern "C" fn marmot_arr_len(a: V) -> i64 {
    live(a);
    // SAFETY: a is a live array; the length word is the same in both forms.
    unsafe { (*(a as *const ArrObj)).v.len as i64 }
}

/// Element `i` (in range), borrowed.
#[no_mangle]
pub extern "C" fn marmot_arr_get(a: V, i: i64) -> V {
    arr(a).v[i as usize]
}

/// `xs[i]` read as a row (`grid[r][c]`, `grid[r].length`), borrowed. TS reads a property of
/// `undefined` when `i` is not a position and throws a TypeError; the program stops here.
#[no_mangle]
pub extern "C" fn marmot_arr_row(a: V, i: i64) -> V {
    let o = arr(a);
    match o.v.get(i as usize) {
        Some(x) if i >= 0 => *x,
        _ => panic_msg(&format!(
            "TypeError: Cannot read properties of undefined: row {i} of an array of length {} (xs[i][j] needs 0 <= i < length; use xs[i] ?? d first)",
            o.v.len()
        )),
    }
}

/// Consumes `a`: the same array when it is the only reference (reused), else a copy.
pub(crate) fn unique_arr(a: V) -> V {
    make_mut::<ArrObj>(a)
}

/// Consumes `a` and `x`.
#[no_mangle]
pub extern "C" fn marmot_arr_push(a: V, x: V) -> V {
    let a = unique_arr(a);
    live(a);
    // SAFETY: `a` is held alone (`unique_arr`).
    let o = unsafe { &mut *(a as *mut ArrObj) };
    if o.heap == PACKED {
        let mut bytes = std::mem::take(&mut o.v).into_bytes();
        bytes.push(u8::from(x != 0));
        o.v = RVec::from_bytes(bytes);
        return a;
    }
    if o.heap & 0xff == INLINE {
        if rec_len(x) == stride_of(o) && rec_shape(x) == o.shape {
            // `x` is a record of numbers: its fields are copied into the array, the record freed
            // SAFETY: `x` has `stride` fields, checked just above.
            inline_push(o, unsafe { (x as *const V).add(REC_HEADER) });
            marmot_drop(x);
            return a;
        }
        // a record of another shape (the checker keeps this from happening): record values
        unpack(a);
        // SAFETY: `a` is held alone, and `unpack` has finished with it.
        let o = unsafe { &mut *(a as *mut ArrObj) };
        o.v.push(x);
        return a;
    }
    o.v.push(x);
    a
}

/// `#arr.pushN(a, x, n)`: `n` copies of the scalar `x` added at the end (the loop
/// `for (...) xs.push(x)` of `fill.rs`); one resize, a `memset` for booleans. Consumes `a`.
#[no_mangle]
pub extern "C" fn marmot_arr_push_n(a: V, x: V, n: i64) -> V {
    let a = unique_arr(a);
    if n <= 0 {
        return a;
    }
    live(a);
    // SAFETY: `a` is a live array.
    if unsafe { (*(a as *const ArrObj)).heap } != PACKED {
        unpack(a);
    }
    // SAFETY: `a` is held alone (`unique_arr`); booleans stored one byte each stay packed.
    let o = unsafe { &mut *(a as *mut ArrObj) };
    if o.heap == PACKED {
        let mut bytes = std::mem::take(&mut o.v).into_bytes();
        if x == 0 && bytes.is_empty() {
            // zeroed memory straight from the allocator (pages the program never reads are not touched)
            bytes = vec![0u8; n as usize];
        } else {
            bytes.resize(bytes.len() + n as usize, u8::from(x != 0));
        }
        o.v = RVec::from_bytes(bytes);
        return a;
    }
    if x == 0 && o.v.len == 0 {
        o.v = vec![0 as V; n as usize].into();
        return a;
    }
    o.v.with(|v| v.resize(v.len() + n as usize, x));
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
        _ => none_of(o.heap == 1),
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
        return none_h();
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

/// `xs.toSorted((a, b) => a - b)` (`desc` 0) or `(a, b) => b - a` (`desc` 1) on numbers, without
/// calling the compare function: with no NaN that difference orders by value (equal values
/// keep their places), so a native sort gives what V8's TimSort gives. A NaN anywhere makes
/// the difference an inconsistent order: then the TimSort path runs with `cmp` as always.
#[no_mangle]
pub extern "C" fn marmot_arr_sort_num(a: V, cmp: V, desc: i64) -> V {
    const NEG_ZERO: i64 = i64::MIN;
    let odd = arr(a).v.iter().any(|&b| f64::from_bits(b as u64).is_nan() || b == NEG_ZERO);
    if odd {
        return marmot_arr_sort_fn(a, cmp);
    }
    let c = marmot_arr_copy(a);
    // the bits of a double, turned into an integer that orders like the double (an involution)
    let key = |b: i64| if b < 0 { b ^ i64::MAX } else { b };
    let w = &mut arr_mut(c).v;
    w.iter_mut().for_each(|b| *b = key(*b));
    if desc == 0 {
        w.sort_unstable();
    } else {
        w.sort_unstable_by(|x, y| y.cmp(x));
    }
    w.iter_mut().for_each(|b| *b = key(*b));
    c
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
        panic_msg(&format!("RangeError: Invalid index : {i} (with() on an array of length {n})"));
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

/// `list.sortByKey(xs, key)`: a sorted copy of `a` ordered by `keys[i]` (the key of `a[i]`, computed
/// once by the caller; both borrowed). Stable: equal keys keep their order. `kind` 0: integer keys;
/// 1: doubles (`total_cmp`); 2: string keys in UTF-16 unit order (the order of `toSorted()` and `<`).
#[no_mangle]
pub extern "C" fn marmot_arr_sort_by_key(a: V, keys: V, kind: i64) -> V {
    let (o, k) = (arr(a), arr(keys));
    let mut order: Vec<usize> = (0..o.v.len()).collect();
    if kind == 2 {
        order.sort_by(|&x, &y| s(k.v[x]).encode_utf16().cmp(s(k.v[y]).encode_utf16()));
    } else if kind == 1 {
        // doubles in the total order: -0 before +0, NaN last
        order.sort_by(|&x, &y| fl(k.v[x]).total_cmp(&fl(k.v[y])));
    } else {
        order.sort_by_key(|&i| k.v[i]);
    }
    let h = o.heap == 1;
    new_arr(o.heap, order.into_iter().map(|i| dup_if(h, o.v[i])).collect())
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

/// Reads Map `p` by position (`keys[i]`, `vals[i]`, in insertion order): first removes the slots of
/// deleted entries. Several may be read at once, even the same one twice.
pub(crate) fn map<'a>(p: V) -> &'a MapObj {
    live(p);
    // SAFETY: p is a live Map; settling only moves entries (nothing else reads it just now).
    let o = unsafe { &mut *(p as *mut MapObj) };
    if !o.tombs.is_empty() {
        settle(o);
    }
    o
}

/// Reads Map `p` by key only (`map_find`, the number of entries): deleted entries may still
/// have their slots, which a lookup never reaches.
pub(crate) fn map_raw<'a>(p: V) -> &'a MapObj {
    live(p);
    // SAFETY: p is a live Map.
    unsafe { &*(p as *const MapObj) }
}

/// Removes the slots of deleted entries and renumbers the positions of the others.
fn settle(o: &mut MapObj) {
    let mut dead = vec![false; o.keys.len()];
    for i in std::mem::take(&mut o.tombs) {
        dead[i] = true;
    }
    let (keys, vals) = (std::mem::take(&mut o.keys), std::mem::take(&mut o.vals));
    for (i, (k, v)) in keys.into_iter().zip(vals).enumerate() {
        if dead[i] {
            if o.skeys == 1 {
                marmot_drop(k);
            }
            if o.heap == 1 {
                marmot_drop(v);
            }
            continue;
        }
        let at = o.keys.len();
        match o.skeys {
            1 => o.strs.insert(s(k).to_string(), at),
            _ => o.ints.insert(k, at),
        };
        o.keys.push(k);
        o.vals.push(v);
    }
}

/// Updates Map `p`, which the caller holds alone (made here, or from `make_mut`).
pub(crate) fn map_mut<'a>(p: V) -> &'a mut MapObj {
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
        ints: HashMap::default(),
        strs: HashMap::default(),
        tombs: Vec::new(),
    })
}

pub(crate) fn map_find(m: &MapObj, k: V) -> Option<usize> {
    if m.skeys == 1 {
        m.strs.get(s(k)).copied()
    } else {
        m.ints.get(&num_key(m, k)).copied()
    }
}

/// A double key as SameValueZero sees it: -0 is +0 (as `Map.prototype.set` stores it) and every
/// NaN is the same key.
pub(crate) fn num_key(m: &MapObj, k: V) -> V {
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
pub(crate) fn key_text(o: &MapObj, k: V) -> String {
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

pub(crate) fn map_insert(m: V, k: V, v: V) {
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
    let Some(i) = map_find(map_raw(m), k) else { return m };
    let m = make_mut::<MapObj>(m);
    let o = map_mut(m);
    // the entry leaves the position table now; its slot (and the references in it) go when
    // the slots are next read by position, or here when half of them are dead
    if o.skeys == 1 {
        o.strs.remove(s(o.keys[i]));
    } else {
        o.ints.remove(&o.keys[i]);
    }
    o.tombs.push(i);
    if o.tombs.len() > 16 && o.tombs.len() * 2 > o.keys.len() {
        settle(o);
    }
    m
}

#[no_mangle]
pub extern "C" fn marmot_map_get(m: V, k: V) -> V {
    let o = map_raw(m);
    match map_find(o, k) {
        Some(i) => some(dup_if(o.heap == 1, o.vals[i]), o.heap == 1),
        None => none_of(o.heap == 1),
    }
}

/// `m.get(k) ?? d` for a Map whose values are not heap values: `d` when `k` is missing.
#[no_mangle]
pub extern "C" fn marmot_map_get_or(m: V, k: V, d: V) -> V {
    let o = map_raw(m);
    map_find(o, k).map_or(d, |i| o.vals[i])
}

#[no_mangle]
pub extern "C" fn marmot_map_has(m: V, k: V) -> i64 {
    i64::from(map_find(map_raw(m), k).is_some())
}

#[no_mangle]
pub extern "C" fn marmot_map_len(m: V) -> i64 {
    let o = map_raw(m);
    (o.keys.len() - o.tombs.len()) as i64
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
