use super::*;

// ---------- values that cross threads (`postMessage`) ----------
//
// Reference counts stay plain (not atomic): an `Rc` value is only ever touched by one thread at
// a time. A message is turned into a value graph that nothing on the sending thread can reach
// ("exported"), handed over through a channel, and from then on belongs to the receiving thread.
//
// - A value the message holds alone (reference count 1, the sender gave its reference: the last
//   use of a variable, a value made for the message) moves as it is: no copy, only a walk that
//   exports its parts in place (Perceus knows the last use, so `w.postMessage(rows)` after the
//   last read of `rows` costs no copy).
// - A value someone else still holds (another variable, the caller …) is copied, deeply, as the
//   web's structured clone does: the copy is new, so it is held alone.
// - Immortal values (string literals, the missing value of an `Option`) are never changed or
//   freed: the pointer itself crosses.
//
// Transfer (`postMessage(msg, [t.buffer])`, TS's transfer list) moves the elements of a typed
// array: the receiver's typed array takes the sender's buffer, and the sender's typed array is
// left detached (length 0), as in TS. The elements move without a copy when nothing but the
// variable being transferred and the message hold the typed array. Otherwise (a name the
// checker allowed to share it is still alive somewhere) the receiver gets a copy and only the
// variable is rebound to a detached array (`marmot_ta_detach`): the other holders keep their
// elements, so no length the checker proved for them can change under them.

/// A value graph that belongs to no thread while it travels. `count` is its number of objects
/// (for the per-thread live count of `MARMOT_LEAK_CHECK`); dropped unread, it is freed.
pub(crate) struct Sendable {
    v: V,
    heap: bool,
    count: i64,
}

// SAFETY: nothing on any thread can reach the graph of an `Sendable` (it was exported: moved
// with its only reference, or copied), so whichever thread holds it may use it.
unsafe impl Send for Sendable {}

impl Sendable {
    /// The value, now belonging to this thread (a reference the caller owns).
    pub(crate) fn take(self) -> V {
        let me = ManuallyDrop::new(self);
        here_shift(me.count);
        me.v
    }
}

impl Drop for Sendable {
    fn drop(&mut self) {
        if self.heap {
            here_shift(self.count);
            marmot_drop(self.v);
        }
    }
}

thread_local! {
    /// Typed arrays named in the transfer list of the `postMessage` being compiled code's next
    /// call (`marmot_transfer_mark`, then `marmot_worker_post`): (array, whether the variable
    /// that names it holds its own reference).
    static MARKED: std::cell::RefCell<Vec<(V, bool)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// `postMessage(msg, [t.buffer, …])`: marks typed array `t` (borrowed) for the transfer;
/// `owns` is 1 when the variable naming it holds a reference of its own.
#[no_mangle]
pub extern "C" fn marmot_transfer_mark(t: V, owns: i64) {
    MARKED.with(|m| m.borrow_mut().push((t, owns == 1)));
}

/// After a transfer: the variable that named typed array `t` (owned) now holds a detached one.
/// When the transfer moved the elements, `t` is that detached array; otherwise the others that
/// hold `t` keep it and the variable gets a new detached array of the same kind.
#[no_mangle]
pub extern "C" fn marmot_ta_detach(t: V) -> V {
    if ta(t).detached() {
        return t;
    }
    let kind = ta(t).kind();
    marmot_drop(t);
    new_ta(TaObj::detached_of(kind))
}

fn data_clone_error(msg: &str) -> ! {
    panic_msg(&format!("DataCloneError: {msg}"))
}

struct Transfer {
    /// The marked typed arrays, in list order.
    list: Vec<(V, bool)>,
    /// References to each marked array held only by the message (through parts it holds alone).
    occ: Vec<usize>,
    /// The array that replaces each marked one in the message, once made.
    made: Vec<Option<V>>,
    /// Whether the elements move (else they are copied).
    steal: Vec<bool>,
}

impl Transfer {
    fn find(&self, v: V) -> Option<usize> {
        self.list.iter().position(|(t, _)| *t == v)
    }
}

/// Exports `v` (owned by the caller, a heap value when `heap`) for another thread, with the
/// typed arrays marked by `marmot_transfer_mark` transferred.
pub(crate) fn export_message(v: V, heap: bool) -> Sendable {
    let list = MARKED.with(|m| std::mem::take(&mut *m.borrow_mut()));
    if !heap {
        if !list.is_empty() {
            let mut tr = transfer_of(list);
            finish_transfer(&mut tr);
        }
        return Sendable { v, heap, count: 0 };
    }
    let mut count = 0;
    let out = if list.is_empty() {
        export(v, true, &mut None, &mut count)
    } else {
        let mut tr = transfer_of(list);
        count_marked(v, true, &mut tr);
        for i in 0..tr.list.len() {
            let (t, owns) = tr.list[i];
            tr.steal[i] = strong(t) == tr.occ[i] + usize::from(owns);
        }
        let mut tr = Some(tr);
        let out = export(v, true, &mut tr, &mut count);
        if let Some(mut tr) = tr {
            finish_transfer(&mut tr);
        }
        out
    };
    here_shift(-count);
    Sendable { v: out, heap, count }
}

fn transfer_of(list: Vec<(V, bool)>) -> Transfer {
    for (i, (t, _)) in list.iter().enumerate() {
        if ta(*t).detached() {
            data_clone_error(&format!("ArrayBuffer at index {i} is already detached"));
        }
        if list[..i].iter().any(|(u, _)| u == t) {
            data_clone_error(&format!("ArrayBuffer at index {i} is a duplicate of an earlier ArrayBuffer"));
        }
    }
    let n = list.len();
    Transfer { list, occ: vec![0; n], made: vec![None; n], steal: vec![false; n] }
}

/// Marked arrays the message did not hold: their elements go (when nothing else holds them).
fn finish_transfer(tr: &mut Transfer) {
    for i in 0..tr.list.len() {
        if tr.made[i].is_none() && tr.steal[i] {
            let t = tr.list[i].0;
            // SAFETY: only the variable that is rebound right after this call holds `t`.
            let gone = unsafe { &mut *(t as *mut TaObj) }.take_buffer();
            drop(gone);
        }
    }
}

/// Counts the references to marked arrays that only the message holds (`alone`: the message
/// holds `v`'s reference by itself).
fn count_marked(v: V, alone: bool, tr: &mut Transfer) {
    if is_immortal(v) {
        return;
    }
    let inner = alone && strong(v) == 1;
    match tag(v) {
        T_TA => {
            if let Some(i) = tr.find(v) {
                if alone {
                    tr.occ[i] += 1;
                }
            }
        }
        T_ARR => {
            let a = raw_arr(v);
            if a.heap == 1 {
                for x in a.v.iter() {
                    count_marked(*x, inner, tr);
                }
            }
        }
        T_MAP => {
            let m = map(v);
            if m.heap == 1 {
                for x in &m.vals {
                    count_marked(*x, inner, tr);
                }
            }
        }
        T_REC => {
            for i in 0..rec_len(v) {
                if heap_field(v, i) {
                    count_marked(field(v, i), inner, tr);
                }
            }
        }
        _ => {}
    }
}

fn raw_arr<'a>(p: V) -> &'a ArrObj {
    // SAFETY: p is a live array; read without changing its form.
    unsafe { &*(p as *const ArrObj) }
}

/// Exports heap value `v`: `owned` when the caller gives its reference (else it is borrowed and
/// stays the caller's). Returns a reference to a graph nothing else reaches; `count` adds the
/// objects it is made of.
fn export(v: V, owned: bool, tr: &mut Option<Transfer>, count: &mut i64) -> V {
    if is_immortal(v) {
        return v;
    }
    let t = tag(v);
    if t == T_TA {
        if let Some(i) = tr.as_ref().and_then(|tr| tr.find(v)) {
            let tr = tr.as_mut().unwrap_or_else(|| unreachable!());
            let out = match tr.made[i] {
                Some(m) => {
                    marmot_dup(m);
                    m
                }
                None => {
                    let m = if tr.steal[i] {
                        // SAFETY: the variable being rebound and the message are the only holders.
                        new_obj_counted(unsafe { &mut *(v as *mut TaObj) }.take_buffer())
                    } else {
                        new_ta(ta(v).copy())
                    };
                    *count += 1;
                    tr.made[i] = Some(m);
                    m
                }
            };
            if owned {
                marmot_drop(v);
            }
            return out;
        }
        if ta(v).detached() {
            data_clone_error("An ArrayBuffer is detached and could not be cloned.");
        }
    }
    let alone = owned && strong(v) == 1;
    *count += 1;
    if alone {
        // moves as it is; its parts are its own to export
        match t {
            T_ARR => {
                // SAFETY: held alone (reference count 1, given by the caller).
                let a = unsafe { &mut *(v as *mut ArrObj) };
                if a.heap == 1 {
                    for x in a.v.iter_mut() {
                        *x = export(*x, true, tr, count);
                    }
                }
            }
            T_MAP => {
                let _ = map(v); // settles deleted slots
                                // SAFETY: held alone.
                let m = unsafe { &mut *(v as *mut MapObj) };
                if m.heap == 1 {
                    for x in m.vals.iter_mut() {
                        *x = export(*x, true, tr, count);
                    }
                }
                if m.skeys == 1 {
                    for k in m.keys.iter_mut() {
                        *k = export(*k, true, tr, count);
                    }
                }
            }
            T_REC => {
                for i in 0..rec_len(v) {
                    if heap_field(v, i) {
                        let x = export(field(v, i), true, tr, count);
                        set_field(v, i, x);
                    }
                }
            }
            T_STR if str_is_view(v) => {
                // a view borrows its root's bytes: the root stays here, the text is copied
                let c = new_str(s(v).to_string());
                marmot_drop(v);
                return c;
            }
            _ => {}
        }
        return v;
    }
    let c = match t {
        T_STR => new_str(s(v).to_string()),
        T_DEC => new_obj(DecObj { tag: T_DEC, units: d(v).units, scale: d(v).scale }),
        T_TA => new_ta(ta(v).copy()),
        T_ARR => {
            let a = raw_arr(v);
            if a.heap == 1 {
                let items: Vec<V> = a.v.iter().map(|x| export(*x, false, tr, count)).collect();
                new_arr(1, items)
            } else {
                new_obj_counted(a.clone())
            }
        }
        T_MAP => {
            let m = map(v);
            let keys = m.keys.iter().map(|k| if m.skeys == 1 { export(*k, false, tr, count) } else { *k }).collect();
            let vals = m.vals.iter().map(|x| if m.heap == 1 { export(*x, false, tr, count) } else { *x }).collect();
            new_obj(MapObj {
                tag: T_MAP,
                skeys: m.skeys,
                heap: m.heap,
                keys,
                vals,
                ints: m.ints.clone(),
                strs: m.strs.clone(),
                tombs: Vec::new(),
            })
        }
        T_REC => {
            let n = rec_len(v);
            let heap: Vec<bool> = (0..n).map(|i| heap_field(v, i)).collect();
            let r = alloc_rec(&heap, rec_shape(v));
            for (i, h) in heap.iter().enumerate() {
                let x = field(v, i);
                set_field(r, i, if *h { export(x, false, tr, count) } else { x });
            }
            r
        }
        _ => panic_msg("a value that is not data was sent to a worker (compiler bug)"),
    };
    if owned {
        marmot_drop(v);
    }
    c
}

/// `Rc` of an object already counted as live (made by a `Clone` or `take_buffer`).
fn new_obj_counted<T>(o: T) -> V {
    Rc::into_raw(Rc::new(o)) as V
}

fn str_is_view(v: V) -> bool {
    // SAFETY: v is a live string.
    unsafe { &*(v as *const StrObj) }.is_view()
}
