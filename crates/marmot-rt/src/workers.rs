use super::*;

// ---------- workers (`new Worker`, `postMessage`, `receive`, `terminate`, `self.close`) ----------
//
// A worker is an OS thread with its own heap that calls the compiled `onmessage` of its module
// once per message, in order (HTML's dedicated worker with its message queue, without timers or
// promises). Values cross threads only as exported graphs (`transfer.rs`), so reference counts
// stay plain. Channels are `crossbeam-channel` (a round trip is several times faster than
// `std::sync::mpsc`, which parks the receiving thread at once; measured in `tests/perf/README.md`).
//
// There is no event loop in the parent: it takes the worker's events with `w.receive()`, which
// never waits forever. A worker runs only while it handles a message the parent posted, so when
// every posted message has been handled (each ends with a `Done` event) and its events are read,
// nothing more can come until the parent posts again: `receive` returns `undefined` at once.

/// What a worker sends its parent, in order.
pub(crate) enum Event {
    /// `self.postMessage(data)`.
    Data(Sendable),
    /// One posted message has been handled.
    Done,
    /// The worker stopped with an error (an uncaught exception or a crash): it ends.
    Error(ErrorInfo),
    /// `self.close()`: the worker ends after the message it is handling.
    Closed,
}

/// The fields of the `ErrorEvent` the parent receives.
pub(crate) struct ErrorInfo {
    message: String,
    filename: String,
    lineno: i64,
    colno: i64,
}

impl ErrorInfo {
    /// `message`, at the innermost compiled frame of `trace` (`    at f (file:line:col)` lines).
    pub(crate) fn new(message: String, trace: &str) -> ErrorInfo {
        let at = trace.lines().find_map(|l| {
            let inner = l.trim().strip_prefix("at ")?.rsplit_once(" (")?.1.strip_suffix(')')?;
            let (rest, col) = inner.rsplit_once(':')?;
            let (file, line) = rest.rsplit_once(':')?;
            Some((file.to_string(), line.parse().ok()?, col.parse().ok()?))
        });
        let (filename, lineno, colno) = at.unwrap_or_default();
        ErrorInfo { message, filename, lineno, colno }
    }
}

pub(crate) struct WorkerSlot {
    /// Messages to the worker; `None` once it is terminated or the program ends.
    inbox: Option<crossbeam_channel::Sender<Sendable>>,
    events: crossbeam_channel::Receiver<Event>,
    /// Messages posted and not yet handled.
    pending: i64,
    /// No event can come any more (error, close or terminate seen): `receive` gives `undefined`
    /// and `postMessage` drops its message, as TS does for a closed worker.
    ended: bool,
    /// Set by `terminate`: queued messages are dropped, not handled.
    stop: std::sync::Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    /// The thread ended through a crash (it never returns: not joined).
    crashed: std::sync::Arc<AtomicBool>,
}

pub(crate) type Slot = std::sync::Arc<std::sync::Mutex<WorkerSlot>>;

pub(crate) static WORKERS: std::sync::Mutex<Vec<Slot>> = std::sync::Mutex::new(Vec::new());

/// On a worker thread: where its events go and what `self.close()` asked.
pub(crate) struct Here {
    pub(crate) events: crossbeam_channel::Sender<Event>,
    closing: bool,
    crashed: std::sync::Arc<AtomicBool>,
    /// This thread's live count when the current message began.
    before: i64,
}

thread_local! {
    pub(crate) static WORKER_HERE: std::cell::RefCell<Option<Here>> = const { std::cell::RefCell::new(None) };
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

/// On a worker thread whose compiled code crashed: the parent gets the error (the thread then
/// stops for good, `threads.rs`). False elsewhere.
pub(crate) fn worker_crashed(msg: &str) -> bool {
    let Some(here) = WORKER_HERE.with(|h| h.borrow_mut().take()) else { return false };
    here.crashed.store(true, Ordering::Relaxed);
    // what the crashed message held stays allocated (its frames cannot be unwound): not a leak
    // the check should report
    live_abandon(here_live() - here.before);
    let _ = here.events.send(Event::Error(ErrorInfo::new(msg.to_string(), &frames::trace_here())));
    true
}

/// How long a receiver spins before it sleeps: a message that comes within it (a round trip
/// of small messages) is taken without the OS waking a thread (`tests/perf/README.md`, wkping).
const SPIN: std::time::Duration = std::time::Duration::from_micros(50);

/// `rx.recv()` that first spins for `SPIN` (yielding the CPU after the first spins, so a
/// machine with more threads than cores still runs the sender).
fn recv_soon<T>(rx: &crossbeam_channel::Receiver<T>) -> Result<T, crossbeam_channel::RecvError> {
    let start = std::time::Instant::now();
    let mut spins = 0u32;
    loop {
        match rx.try_recv() {
            Ok(v) => return Ok(v),
            Err(crossbeam_channel::TryRecvError::Disconnected) => return Err(crossbeam_channel::RecvError),
            Err(crossbeam_channel::TryRecvError::Empty) => {}
        }
        spins += 1;
        if spins < 256 {
            std::hint::spin_loop();
        } else if start.elapsed() < SPIN {
            std::thread::yield_now();
        } else {
            return rx.recv();
        }
    }
}

/// `new Worker(url, { type: "module" }, …)`: a thread that calls `entry` (the compiled wrapper
/// of the module's `onmessage`, taking the `MessageEvent` record) once per message. `in_heap`:
/// the message type is a heap value. Returns the worker's number.
#[no_mangle]
pub extern "C" fn marmot_worker_start(entry: i64, in_heap: i64) -> i64 {
    // SAFETY: `entry` is the address of a compiled `fn(V) -> V` wrapper.
    let f: extern "C" fn(V) -> V = unsafe { std::mem::transmute::<i64, extern "C" fn(V) -> V>(entry) };
    install_crash_hook();
    let (tx, inbox) = crossbeam_channel::unbounded::<Sendable>();
    let (etx, events) = crossbeam_channel::unbounded::<Event>();
    let stop = std::sync::Arc::new(AtomicBool::new(false));
    let crashed = std::sync::Arc::new(AtomicBool::new(false));
    let (stop2, crashed2) = (stop.clone(), crashed.clone());
    let spawned = std::thread::Builder::new().name("marmot-worker".into()).stack_size(THREAD_STACK).spawn(move || {
        stack_guarantee();
        frames::mark_stack_top();
        WORKER_HERE.with(|h| {
            *h.borrow_mut() = Some(Here { events: etx.clone(), closing: false, crashed: crashed2, before: 0 })
        });
        while let Ok(msg) = recv_soon(&inbox) {
            if stop2.load(Ordering::Relaxed) {
                break;
            }
            let before = here_live();
            WORKER_HERE.with(|h| {
                if let Some(h) = h.borrow_mut().as_mut() {
                    h.before = before;
                }
            });
            unit_begin();
            thread_local! {
                static MESSAGE: V = lit("message");
            }
            let ev = record(&[("data", msg.take(), in_heap == 1), ("type", MESSAGE.with(|m| *m), true)]);
            f(ev);
            if let Some(t) = take_uncaught() {
                let _ = unit_release(false, false);
                let trace = frames::thrown_trace();
                eprint!("marmot: uncaught exception: {t}\n{trace}");
                let _ = etx.send(Event::Error(ErrorInfo::new(format!("Uncaught {t}"), &trace)));
                break;
            }
            leak_check(before, "a worker message");
            if let Err(m) = unit_end() {
                let _ = etx.send(Event::Error(ErrorInfo::new(m, "")));
                break;
            }
            if etx.send(Event::Done).is_err() {
                break;
            }
            if WORKER_HERE.with(|h| h.borrow().as_ref().is_some_and(|h| h.closing)) {
                let _ = etx.send(Event::Closed);
                break;
            }
        }
        WORKER_HERE.with(|h| *h.borrow_mut() = None);
    });
    let thread = match spawned {
        Ok(t) => t,
        Err(e) => panic_msg(&format!("cannot start a worker thread: {e}")),
    };
    let slot = WorkerSlot { inbox: Some(tx), events, pending: 0, ended: false, stop, thread: Some(thread), crashed };
    let mut all = lock(&WORKERS);
    all.push(std::sync::Arc::new(std::sync::Mutex::new(slot)));
    (all.len() - 1) as i64
}

/// `w.postMessage(msg)` / `w.postMessage(msg, [t.buffer, …])`: sends `msg` (owned) to worker
/// `w` and returns at once. A worker that has ended drops it (its transfer still detaches).
#[no_mangle]
pub extern "C" fn marmot_worker_post(w: i64, msg: V, heap: i64) -> V {
    let out = export_message(msg, heap == 1);
    let slot = worker_slot(w);
    let mut sl = lock(&slot);
    if !sl.ended {
        if sl.inbox.as_ref().is_some_and(|tx| tx.send(out).is_ok()) {
            sl.pending += 1;
        } else {
            sl.ended = true;
        }
    }
    none()
}

/// `self.postMessage(msg, …)` inside a worker: an event for the parent (owned `msg`).
#[no_mangle]
pub extern "C" fn marmot_worker_reply(msg: V, heap: i64) -> V {
    let out = export_message(msg, heap == 1);
    WORKER_HERE.with(|h| {
        if let Some(h) = h.borrow().as_ref() {
            let _ = h.events.send(Event::Data(out));
        }
    });
    none()
}

/// `self.close()`: the worker ends once the message it is handling is done; the messages still
/// queued are dropped (HTML's closing flag).
#[no_mangle]
pub extern "C" fn marmot_worker_close() -> V {
    WORKER_HERE.with(|h| {
        if let Some(h) = h.borrow_mut().as_mut() {
            h.closing = true;
        }
    });
    none()
}

/// `w.terminate()`: the worker takes no more messages; the queued ones are dropped and its
/// events are gone. The message it may be handling runs to its end (compiled code cannot be
/// interrupted) but nothing it sends arrives.
#[no_mangle]
pub extern "C" fn marmot_worker_terminate(w: i64) -> V {
    let slot = worker_slot(w);
    let mut sl = lock(&slot);
    sl.stop.store(true, Ordering::Relaxed);
    sl.inbox = None;
    sl.ended = true;
    sl.pending = 0;
    none()
}

/// `w.receive()`: the worker's next event, `MessageEvent<Out> | ErrorEvent | undefined`. Waits
/// while a posted message is still being handled; `undefined` once every posted message has
/// been handled and its events read (or the worker ended), so it never waits forever.
/// `heap`: the reply type is a heap value.
#[no_mangle]
pub extern "C" fn marmot_worker_receive(w: i64, heap: i64) -> V {
    let slot = worker_slot(w);
    let mut sl = lock(&slot);
    loop {
        if sl.ended || sl.pending == 0 {
            return none_h();
        }
        // Waiting must not hold the database: the worker may need it. What this unit did so
        // far is committed; its next `db` call begins a new transaction.
        if let Err(m) = unit_release(true, true) {
            drop(sl);
            panic_msg(&m);
        }
        match recv_soon(&sl.events) {
            Ok(Event::Data(o)) => {
                thread_local! {
                    static MESSAGE: V = lit("message");
                }
                let ev = record(&[("data", o.take(), heap == 1), ("type", MESSAGE.with(|m| *m), true)]);
                return some(ev, true);
            }
            Ok(Event::Done) => sl.pending -= 1,
            Ok(Event::Closed) => sl.ended = true,
            Ok(Event::Error(e)) => {
                sl.ended = true;
                return some(error_event(e), true);
            }
            Err(_) => {
                // the thread is gone without a word (it cannot be: every end sends one)
                sl.ended = true;
                return some(error_event(ErrorInfo::new("the worker stopped".into(), "")), true);
            }
        }
    }
}

/// `{ colno, filename, lineno, message, type: "error" }` (TS's `ErrorEvent`).
fn error_event(e: ErrorInfo) -> V {
    record(&[
        ("colno", e.colno, false),
        ("filename", new_str(e.filename), true),
        ("lineno", e.lineno, false),
        ("message", new_str(e.message), true),
        ("type", lit("error"), true),
    ])
}

/// At the end of the program: closes every worker's inbox and waits for the live ones to
/// finish the messages they hold, then frees the events nobody read (before the leak check).
pub(crate) fn stop_workers() {
    let mut done = 0;
    loop {
        // workers still running may start more while we wait: take them in batches
        let batch: Vec<Slot> = lock(&WORKERS)[done..].to_vec();
        if batch.is_empty() {
            break;
        }
        done += batch.len();
        for slot in batch {
            let thread = {
                let mut sl = lock(&slot);
                sl.inbox = None;
                if sl.crashed.load(Ordering::Relaxed) {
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
    let all = std::mem::take(&mut *lock(&WORKERS));
    for slot in all {
        let sl = lock(&slot);
        while sl.events.try_recv().is_ok() {}
    }
}
