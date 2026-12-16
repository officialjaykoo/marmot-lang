use super::*;

// ---------- workers (`workers.start`, `workers.postMessage`, `workers.receive`) ----------
// A worker is an OS thread running one compiled function per message, with its own heap: a
// message is copied out of the sender's heap into plain Rust data (`Plain`, like the web's
// structured clone), sent over a channel, and built again on the other side. Nothing is
// shared, so `Rc` values never cross threads.

/// A value copied out of a thread's heap.
pub(crate) enum Plain {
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
pub(crate) fn to_plain(v: V, heap: bool) -> Plain {
    if !heap {
        return Plain::Raw(v);
    }
    if v == none_addr() {
        // the nullable `Option`'s missing value is one record for the whole process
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
            let m = map(v);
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
pub(crate) fn from_plain(p: Plain) -> V {
    match p {
        Plain::Raw(x) => x,
        Plain::Str(x) => new_str(x),
        Plain::Dec(units, scale) => new_obj(DecObj { tag: T_DEC, units, scale }),
        Plain::Arr(heap, v) => {
            new_obj(ArrObj { tag: T_ARR, heap, v: v.into_iter().map(from_plain).collect::<Vec<V>>().into() })
        }
        Plain::Map { skeys, heap, keys, vals, ints, strs } => new_obj(MapObj {
            tag: T_MAP,
            skeys,
            heap,
            keys: keys.into_iter().map(from_plain).collect(),
            vals: vals.into_iter().map(from_plain).collect(),
            ints,
            strs,
            tombs: Vec::new(),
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
pub(crate) type Answer = Result<Plain, String>;

pub(crate) struct WorkerSlot {
    /// Messages to the worker; `None` once the program is ending.
    pub(crate) tx: Option<std::sync::mpsc::Sender<Plain>>,
    pub(crate) rx: std::sync::mpsc::Receiver<Answer>,
    /// Messages posted whose answer has not been received.
    pub(crate) pending: i64,
    /// Set when the worker crashed (its thread is stopped for good).
    pub(crate) dead: Option<String>,
    pub(crate) thread: Option<std::thread::JoinHandle<()>>,
}

pub(crate) type Slot = std::sync::Arc<std::sync::Mutex<WorkerSlot>>;

pub(crate) static WORKERS: std::sync::Mutex<Vec<Slot>> = std::sync::Mutex::new(Vec::new());

thread_local! {
    /// On a worker thread: where a crash is reported.
    pub(crate) static WORKER_CRASH: std::cell::RefCell<Option<std::sync::mpsc::Sender<Answer>>> = const { std::cell::RefCell::new(None) };
}

pub(crate) fn lock<T>(m: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn worker_slot(w: i64) -> Slot {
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
        frames::mark_stack_top();
        WORKER_CRASH.with(|c| *c.borrow_mut() = Some(atx.clone()));
        for msg in inbox {
            let before = here_live();
            unit_begin();
            let answer = f(from_plain(msg));
            if let Some(t) = take_uncaught() {
                let _ = unit_release(false, false);
                eprint!("marmot: uncaught exception: {t}\n{}", frames::thrown_trace());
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
pub(crate) fn stop_workers() {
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
