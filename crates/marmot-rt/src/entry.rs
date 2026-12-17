use super::*;

// ---------- function and test entries ----------

thread_local! {
    pub(crate) static ENTRY_ARGS: std::cell::RefCell<Option<serde_json::Value>> = const { std::cell::RefCell::new(None) };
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

/// JSON text of a value of type `t`, as `json.toString(json.encode(v))` writes it except that
/// an `int` keeps all its digits (a `Json` number is a `float`).
pub(crate) fn json_text(v: V, t: &D, ds: &Descs) -> String {
    let mut out = String::new();
    write_json(v, t, ds, &mut out);
    out
}

/// Whether a record's keys may include an array index (`"0"`), which JS writes first.
fn indexed_keys(fs: &[(String, D)]) -> bool {
    fs.iter().any(|(n, _)| n.as_bytes().first().is_some_and(u8::is_ascii_digit) && array_index(n).is_some())
}

/// An object whose keys are given in JS property order: array-index keys ascending, then the
/// others as they come. `item` writes the value of entry `i`.
fn write_object(keys: &[String], out: &mut String, mut item: impl FnMut(usize, &mut String)) {
    let mut order: Vec<usize> = (0..keys.len()).collect();
    if keys.iter().any(|k| array_index(k).is_some()) {
        let (mut idx, rest): (Vec<_>, Vec<_>) = order.into_iter().partition(|i| array_index(&keys[*i]).is_some());
        idx.sort_by_key(|i| array_index(&keys[*i]));
        idx.extend(rest);
        order = idx;
    }
    out.push('{');
    for (n, i) in order.into_iter().enumerate() {
        if n > 0 {
            out.push(',');
        }
        quote_json(&keys[i], out);
        out.push(':');
        item(i, out);
    }
    out.push('}');
}

/// Writes `v` of type `t` into `out` as `json.toString(json.encode(v))` does (an `int` keeps
/// all its digits within ±2^53, where a `float` would print the same), straight from the value:
/// no `Json` tree and no text per member.
pub(crate) fn write_json(v: V, t: &D, ds: &Descs, out: &mut String) {
    match deref(t, ds) {
        D::Int => push_int(v, out),
        D::Float => push_float(f64::from_bits(v as u64), out),
        D::Bool => out.push_str(if v != 0 { "true" } else { "false" }),
        D::Str | D::Lit(_) => quote_json(s(v), out),
        D::Dec => quote_json(&dec_text(v), out),
        D::Json => stringify(v, out),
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
            let keys: Vec<String> = o.keys.iter().map(|k| key_text(o, *k)).collect();
            write_object(&keys, out, |i, out| write_json(o.vals[i], vt, ds, out));
        }
        D::Rec(fs, _) if !indexed_keys(fs) => {
            out.push('{');
            for (i, (n, ft)) in fs.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                quote_json(n, out);
                out.push(':');
                write_json(field(v, i), ft, ds, out);
            }
            out.push('}');
        }
        D::Rec(fs, _) => {
            let keys: Vec<String> = fs.iter().map(|f| f.0.clone()).collect();
            write_object(&keys, out, |i, out| write_json(field(v, i), &fs[i].1, ds, out));
        }
        D::Opt(x) => {
            if v == none_addr() {
                out.push_str("{\"kind\":\"none\"}");
            } else {
                out.push_str("{\"kind\":\"some\",\"value\":");
                write_json(v, x, ds, out);
                out.push('}');
            }
        }
        D::Union(vs) => write_json(v, variant(vs, v, ds), ds, out),
        D::Ref(_) => panic_msg("cannot convert to JSON"),
    }
}

/// `json.toString(json.encode(v))` in one step.
#[no_mangle]
pub extern "C" fn marmot_json_encode_text(v: V, ptr: V, len: i64) -> V {
    let ds = descs(ptr, len);
    let mut out = String::with_capacity(256);
    write_json(v, &ds.main, &ds, &mut out);
    new_str(out)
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

pub(crate) fn check(ok: bool, message: String, at: V) -> V {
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
        let at = frames::thrown_top().unwrap_or_else(|| "-".to_string());
        println!("AT\t{at}\t{}", one_line(&format!("uncaught exception: {t}")));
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

// ---------- printing and entry ----------

#[no_mangle]
pub extern "C" fn marmot_print_int(v: i64) -> i64 {
    // an exception that left `main` is reported instead of its (meaningless) result
    if let Some(code) = uncaught_exit() {
        return code;
    }
    println!("{v}");
    0
}

#[no_mangle]
pub extern "C" fn marmot_print_bool(v: i64) -> i64 {
    if let Some(code) = uncaught_exit() {
        return code;
    }
    println!("{}", v != 0);
    0
}

/// Stack of the thread that runs `main`, and of server and worker threads. Only reserved: the
/// memory is used as the stack grows.
pub(crate) const MAIN_STACK: usize = 256 << 20;
pub(crate) const THREAD_STACK: usize = 64 << 20;

/// On Windows a stack overflow (recursion deeper than the stack) stops the program with a
/// message and exit code 101, like the runtime's other stops, instead of a silent crash. The
/// handler writes and exits without allocating: the overflow may have happened anywhere, even
/// inside the allocator, so it does not try to end only the one request or worker. Elsewhere
/// the OS stops the program (a signal).
#[cfg(not(test))]
pub(crate) fn catch_stack_overflow() {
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
                let mut text = frames::StackText { buf: [0; 4096], len: 0 };
                let _ = std::fmt::Write::write_str(&mut text, "marmot: stack overflow (recursion too deep)\n");
                #[cfg(target_arch = "x86_64")]
                {
                    // SAFETY: the x64 CONTEXT holds Rsp at byte 152 and Rip at byte 248.
                    let (sp, ip) = unsafe {
                        let c = (*p).context as *const u8;
                        (*(c.add(152) as *const usize), *(c.add(248) as *const usize))
                    };
                    frames::overflow_trace(ip, sp, &mut text);
                }
                let mut written = 0;
                // SAFETY: plain kernel32 calls with a buffer on this stack; nothing runs after them.
                unsafe {
                    WriteFile(
                        GetStdHandle(STD_ERROR),
                        text.buf.as_ptr(),
                        text.len as u32,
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
pub(crate) fn stack_guarantee() {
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
pub(crate) fn run() {
    ext_init();
    RC_CHECK.store(std::env::var_os("MARMOT_RC_CHECK").is_some(), Ordering::Relaxed);
    marmot_count_reuse.store(i64::from(std::env::var_os("MARMOT_LEAK_CHECK").is_some()), Ordering::Relaxed);
    FREE_AT_EXIT.store(
        std::env::var_os("MARMOT_RC_CHECK").is_some() || std::env::var_os("MARMOT_LEAK_CHECK").is_some(),
        Ordering::Relaxed,
    );
    catch_stack_overflow();
    // the program runs on a thread with a big stack: recursion is allowed (when it shrinks an
    // argument), so it can go deep on big inputs
    let main = std::thread::Builder::new().name("marmot-main".into()).stack_size(MAIN_STACK).spawn(|| {
        stack_guarantee();
        frames::mark_stack_top();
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
        eprintln!("marmot: reused: {}", REUSED.load(Ordering::Relaxed) + marmot_reused_inline.load(Ordering::Relaxed));
    }
    std::process::exit(code.clamp(0, 255) as i32);
}
