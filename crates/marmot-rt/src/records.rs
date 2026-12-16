use super::*;

// ---------- panics ----------

/// Stops the program (exit code 101): `marmot: msg`, then the call chain (`frames.rs`). On a
/// server or worker thread only that request or worker stops.
#[inline(never)]
pub(crate) fn panic_msg(msg: &str) -> ! {
    let _ = std::io::stdout().flush();
    eprint!("marmot: {msg}\n{}", frames::trace_here());
    handler_crashed(msg);
    std::process::exit(101);
}

/// A stop compiled into a program: `code` says which, `a` and `b` are the operands.
#[no_mangle]
pub extern "C" fn marmot_panic(code: i64, a: i64, b: i64) -> ! {
    const OVER: &str = "does not fit in a 64-bit int";
    panic_msg(&match code {
        1 => format!("int overflow: {a} + {b} {OVER}"),
        7 => format!("int overflow: {a} - {b} {OVER}"),
        8 => format!("int overflow: {a} * {b} {OVER}"),
        9 => format!("int overflow: -({a}) {OVER}"),
        10 => format!("int overflow: intDiv({a}, {b}) {OVER}"),
        2 => format!("division by zero: intDiv({a}, {b})"),
        3 => format!("remainder by zero: {a} % {b}"),
        4 => "no switch case matched and there is no default (the checker should have shown the cases cover every value: compiler bug)".to_string(),
        _ => "out of memory".to_string(),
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
        panic_msg(&format!(
            "int result {n} is not exact as a TS number (beyond 2^53 a double rounds it; TS would print a different value)"
        ));
    }
}

// ---------- records built by the runtime (Option, Result, Json) ----------

/// FNV-1a of the sorted field names joined by NUL; must match the compiler.
pub(crate) fn shape(names: &[&str]) -> i64 {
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

/// A record from (name, value, is-heap) in sorted name order. Up to 64 fields (every runtime
/// record) are built with no allocation besides the record itself: the shape hash and the heap
/// mask come from one pass over the fields.
pub(crate) fn record(fields: &[(&str, V, bool)]) -> V {
    let n = fields.len();
    if n > 64 {
        let names: Vec<&str> = fields.iter().map(|f| f.0).collect();
        let heap: Vec<bool> = fields.iter().map(|f| f.2).collect();
        let p = alloc_rec(&heap, shape(&names));
        for (i, f) in fields.iter().enumerate() {
            set_field(p, i, f.1);
        }
        return p;
    }
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mask = 0i64;
    for (i, f) in fields.iter().enumerate() {
        if i > 0 {
            h = h.wrapping_mul(0x100_0000_01b3);
        }
        for b in f.0.bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x100_0000_01b3);
        }
        mask |= i64::from(f.2) << i;
    }
    let p = marmot_alloc(n as i64, mask, (h & 0x7fff_ffff_ffff_ffff) as i64);
    for (i, f) in fields.iter().enumerate() {
        set_field(p, i, f.1);
    }
    p
}

thread_local! {
    pub(crate) static LITS: std::cell::RefCell<HashMap<&'static str, V>> = std::cell::RefCell::new(HashMap::default());
}

/// An immortal string for a runtime literal.
pub(crate) fn lit(s: &'static str) -> V {
    LITS.with(|m| *m.borrow_mut().entry(s).or_insert_with(|| immortal(s.to_string())))
}

/// A string that is never freed (literals): `dup` and `drop` skip it, one extra reference
/// keeps it from being updated in place, and it is not counted as live.
pub(crate) fn immortal(s: String) -> V {
    let p = Rc::into_raw(Rc::new(StrObj::new(T_STR | IMMORTAL, s))) as V;
    // SAFETY: just made from `Rc::into_raw`.
    unsafe { Rc::increment_strong_count(p as *const StrObj) };
    p
}

pub(crate) fn is_immortal(p: V) -> bool {
    live(p);
    // SAFETY: every heap value starts with its tag word.
    unsafe { *(p as *const i64) & IMMORTAL != 0 }
}

/// `some(v)` of an `Option` whose value is a heap value is the value itself when the program
/// was compiled with the nullable layout (`marmot_set_nullable_opt`): the missing case is the
/// one `MARMOT_NONE_REC` record. Otherwise (and for a value that is not a heap value) it is the
/// record `{ kind: "some", value }`.
pub(crate) fn some(v: V, heap: bool) -> V {
    if heap && nullable() {
        v
    } else {
        some_rec(v, heap)
    }
}

/// Always the record `{ kind: "some", value }`.
pub(crate) fn some_rec(v: V, heap: bool) -> V {
    thread_local! {
        static SOME: V = lit("some");
    }
    record(&[("kind", SOME.with(|x| *x), true), ("value", v, heap)])
}

static NULLABLE_OPT: AtomicBool = AtomicBool::new(false);

pub(crate) fn nullable() -> bool {
    NULLABLE_OPT.load(Ordering::Relaxed)
}

/// Called first by a program built with the nullable `Option` layout (08 chapter 5).
#[no_mangle]
pub extern "C" fn marmot_set_nullable_opt() {
    NULLABLE_OPT.store(true, Ordering::Relaxed);
}

/// The missing value of a nullable-layout `Option`: one immortal empty record for the whole
/// process, laid out as an `Rc<[i64]>` (strong count, weak count, then the three header words)
/// so every reference-counting path can look at it; `dup` and `drop` skip it. Compiled code
/// compares with its address (`marmot_none_rec` + 16 bytes).
#[repr(C)]
pub struct NoneRec {
    strong: i64,
    weak: i64,
    value: [i64; 3],
}

#[no_mangle]
pub static marmot_none_rec: NoneRec = NoneRec { strong: 1 << 40, weak: 1, value: [T_REC | IMMORTAL, 0, 0] };

pub(crate) fn none_addr() -> V {
    marmot_none_rec.value.as_ptr() as V
}

/// `none` of an `Option` of a heap value: the nullable layout's missing value, else the
/// record `none()`.
pub(crate) fn none_h() -> V {
    if nullable() {
        none_addr()
    } else {
        none()
    }
}

/// `none_h()` when `heap`, else the record `none()` (an `Option` of a value that is not a
/// heap value is always the record).
pub(crate) fn none_of(heap: bool) -> V {
    if heap {
        none_h()
    } else {
        none()
    }
}

thread_local! {
    /// This thread's `{ kind: "none" }`: made once, never freed, not counted as live.
    static NONE: V = {
        let p = record(&[("kind", lit("none"), true)]);
        live_add(-1);
        p
    };
}

/// `none` / `null` / `undefined`: a new reference to this thread's one `none` record (no
/// allocation). The thread keeps a reference of its own, so the record is never unique: it is
/// never changed in place or reused, and the last `drop` never comes.
pub(crate) fn none() -> V {
    let p = NONE.with(|p| *p);
    marmot_dup(p);
    p
}

#[no_mangle]
pub extern "C" fn marmot_none() -> V {
    none()
}

pub(crate) fn ok(v: V, heap: bool) -> V {
    record(&[("kind", lit("ok"), true), ("value", v, heap)])
}

pub(crate) fn err(e: V, heap: bool) -> V {
    record(&[("error", e, heap), ("kind", lit("err"), true)])
}

// ---------- exceptions ----------

thread_local! {
    /// The exception being thrown on this thread (0: none): compiled code checks after each
    /// call that can throw and leaves its frames itself, freeing what they own.
    pub(crate) static EXC: std::cell::Cell<V> = const { std::cell::Cell::new(0) };
    /// Its `name: message`, for the report when nothing catches it.
    pub(crate) static EXC_TEXT: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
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
    frames::note_throw();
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
pub(crate) fn take_uncaught() -> Option<String> {
    let v = marmot_exc_take();
    if v == 0 {
        return None;
    }
    marmot_drop(v);
    Some(EXC_TEXT.with(|t| std::mem::take(&mut *t.borrow_mut())))
}

/// An exception left the entry function: reported on stderr, and the exit code is 1 (Node's).
pub(crate) fn uncaught_exit() -> Option<i64> {
    let t = take_uncaught()?;
    let _ = std::io::stdout().flush();
    eprint!("marmot: uncaught exception: {t}\n{}", frames::thrown_trace());
    Some(1)
}
