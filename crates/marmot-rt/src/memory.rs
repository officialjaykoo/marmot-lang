use super::*;

// ---------- memory ----------

/// Stops when `p` was freed (check mode keeps freed memory, so reading its first word is safe).
pub(crate) fn live(p: V) {
    // SAFETY: every heap value starts with its tag word.
    if unsafe { *(p as *const i64) } == POISON {
        memory_error("a value was used after it was freed");
    }
}

/// A memory error found by check mode is a compiler or runtime bug: the whole program stops
/// (exit code 102), even inside a request or a worker.
pub(crate) fn memory_error(what: &str) -> ! {
    let _ = std::io::stdout().flush();
    eprintln!("marmot: memory error: {what} (compiler or runtime bug)");
    std::process::exit(102);
}

pub(crate) fn tag(p: V) -> i64 {
    live(p);
    // SAFETY: every heap value starts with its tag word.
    unsafe { *(p as *const i64) & 0xff }
}

pub(crate) fn new_obj<T>(o: T) -> V {
    live_add(1);
    Rc::into_raw(Rc::new(o)) as V
}

/// Mask words after the fields: none up to 64 fields (the mask is in the header).
pub(crate) fn wide_mask_words(n: usize) -> usize {
    if n <= 64 {
        0
    } else {
        n.div_ceil(64)
    }
}

/// A record's `Rc<[i64]>` pointer (its length follows from the first word).
pub(crate) fn rec_ptr(p: V) -> *const [i64] {
    let n = rec_len(p);
    std::ptr::slice_from_raw_parts(p as *const i64, REC_HEADER + n + wide_mask_words(n))
}

/// Whether field `i` of the record words `w` (header first) holds a heap value.
pub(crate) fn heap_bit(w: &[i64], i: usize) -> bool {
    let n = (w[0] >> 8) as usize;
    let word = if n <= 64 { w[1] } else { w[REC_HEADER + n + i / 64] };
    (word >> (i % 64)) & 1 == 1
}

pub(crate) fn heap_field(p: V, i: usize) -> bool {
    // SAFETY: p is a live record; `rec_ptr` covers its header, fields and mask words.
    heap_bit(unsafe { &*rec_ptr(p) }, i)
}

/// A record of `heap.len()` fields (all 0) with the heap-field mask set; the caller stores them.
pub(crate) fn alloc_rec(heap: &[bool], shape: i64) -> V {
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
    let len = REC_HEADER + n as usize + wide_mask_words(n as usize);
    // one allocation: `repeat_n` has an exact length, so `Rc<[i64]>` is built in place
    let mut rc: Rc<[i64]> = std::iter::repeat_n(0i64, len).collect();
    let words = Rc::get_mut(&mut rc).unwrap_or_else(|| memory_error("a new record is shared"));
    words[0] = T_REC | (n << 8);
    words[1] = mask;
    words[2] = shape;
    live_add(1);
    Rc::into_raw(rc) as *const i64 as V
}

pub(crate) fn field(p: V, i: usize) -> V {
    live(p);
    // SAFETY: callers index within the record.
    unsafe { *(p as *const i64).add(REC_HEADER + i) }
}

pub(crate) fn set_field(p: V, i: usize, v: V) {
    // SAFETY: callers index within a record they alone hold (just made).
    unsafe { *(p as *mut i64).add(REC_HEADER + i) = v }
}

pub(crate) fn rec_len(p: V) -> usize {
    // SAFETY: p is a record.
    (unsafe { *(p as *const i64) } >> 8) as usize
}

pub(crate) fn rec_shape(p: V) -> i64 {
    // SAFETY: p is a record.
    unsafe { *(p as *const i64).add(2) }
}

/// The number of references to heap value `p`.
pub(crate) fn strong(p: V) -> usize {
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
            T_TA => count(p as *const TaObj),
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
            T_TA => Rc::increment_strong_count(p as *const TaObj),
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
            T_TA => Rc::decrement_strong_count(p as *const TaObj),
            _ => Rc::decrement_strong_count(p as *const DecObj),
        }
    }
}

pub(crate) fn rc_check() -> bool {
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
        let mut work = std::mem::take(&mut arr_mut(c).v).into_vec();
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
        arr_mut(c).v = if done.is_some() { work } else { orig }.into();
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
    return rt_tests::tests::RC_CHECK_HERE.with(std::cell::Cell::get);
    #[cfg(not(test))]
    RC_CHECK.load(Ordering::Relaxed)
}

/// Check mode's last `drop`: releases what `p` holds and marks it freed, but keeps its memory
/// (one reference is never given back) so that a later use reads the mark instead of memory
/// someone else now owns.
pub(crate) fn poison(p: V) {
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
                (o.ints, o.strs) = (HashMap::default(), HashMap::default());
                o.tag = POISON;
            }),
            T_TA => contents(p as *const TaObj, |o| o.poison()),
            _ => contents(p as *const DecObj, |o| o.tag = POISON),
        }
    }
}

/// Consumes `p` (an `Rc<T>` pointer) and returns the value to update in place: the same one
/// when it was the only reference (counted as reused), else a copy (`Rc::make_mut`).
pub(crate) fn make_mut<T: Clone>(p: V) -> V {
    // SAFETY: `p` comes from `Rc::into_raw` of an `Rc<T>`, and the caller gives up its reference.
    let mut rc = unsafe { Rc::from_raw(p as *const T) };
    if Rc::strong_count(&rc) == 1 {
        REUSED.fetch_add(1, Ordering::Relaxed);
    }
    Rc::make_mut(&mut rc);
    Rc::into_raw(rc) as V
}

pub(crate) fn dup_if(heap: bool, v: V) -> V {
    if heap {
        marmot_dup(v);
    }
    v
}
