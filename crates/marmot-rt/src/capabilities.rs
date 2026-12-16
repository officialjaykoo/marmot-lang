use super::*;

// ---------- capabilities ----------

/// TS `outsideRoot`: absolute paths, drive letters and `..` segments leave the working folder.
pub(crate) fn outside_root(p: &str) -> bool {
    let b = p.as_bytes();
    p.starts_with('/')
        || p.starts_with('\\')
        || (b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':')
        || p.split(['/', '\\']).any(|seg| seg == "..")
}

pub(crate) fn fs_err(code: &'static str) -> V {
    err(lit(code), true)
}

#[no_mangle]
pub extern "C" fn marmot_fs_read(_fs: V, path: V) -> V {
    let p = s(path);
    if outside_root(p) {
        return fs_err("OUTSIDE_ROOT");
    }
    flush_writers();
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
    flush_writers();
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

pub(crate) fn walk(abs: &std::path::Path, rel: &str, out: &mut Vec<String>) {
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
    flush_writers();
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

/// The capability value a test function receives (`marmot test`; others get 0): its `clock`
/// stands still at [`FAKE_NOW_MS`] and its `rand` is seeded, so a test gives the same result on
/// every run (Jest's fake timers with a fixed `now`, and a fixed seed).
pub(crate) const FAKE: V = 1;
/// 2026-01-01T00:00:00.000Z.
pub(crate) const FAKE_NOW_MS: i64 = 1_767_225_600_000;
const FAKE_SEED: u64 = 0x6d61_726d_6f74; // "marmot"

thread_local! {
    /// Seeded randomness of a test's `rand` (each test runs in its own process; each thread
    /// starts from the seed).
    static FAKE_RAND: std::cell::RefCell<fastrand::Rng> =
        const { std::cell::RefCell::new(fastrand::Rng::with_seed(FAKE_SEED)) };
    /// How many version-7 ids a test's `rand` made (they sort in making order).
    static FAKE_V7: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

fn fake_bytes<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    FAKE_RAND.with(|r| r.borrow_mut().fill(&mut b));
    b
}

#[no_mangle]
pub extern "C" fn marmot_clock_now(c: V) -> i64 {
    if c == FAKE {
        return FAKE_NOW_MS;
    }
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
pub(crate) fn log_line(level: &str, msg: V) -> i64 {
    crate::io::flush_stdout();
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

/// `crypto.randomUUID()`: a random version-4 UUID (`uuid` crate, operating-system randomness),
/// as in Node. A global like Node's, so a test's seeded `rand` does not reach it.
#[no_mangle]
pub extern "C" fn marmot_crypto_random_uuid() -> V {
    new_str(uuid::Uuid::new_v4().to_string())
}

thread_local! {
    /// Keeps version-7 UUIDs of the same millisecond in order (a counter after the time).
    pub(crate) static UUID7: uuid::ContextV7 = const { uuid::ContextV7::new() };
}

/// `rand.uuidV7(clock)`: a version-7 UUID (RFC 9562): the clock's milliseconds first, then a
/// counter and random bits, so later ids sort after earlier ones as text.
#[no_mangle]
pub extern "C" fn marmot_rand_uuid_v7(r: V, clock: V) -> V {
    let ms = marmot_clock_now(clock).max(0) as u64;
    if r == FAKE {
        // after the time: a count (so ids of one millisecond keep their order), then seeded bits
        let n = FAKE_V7.with(|c| {
            c.set(c.get() + 1);
            c.get()
        });
        let mut bytes = [0u8; 10];
        bytes[3..9].copy_from_slice(&n.to_be_bytes()[2..]);
        bytes[9] = fake_bytes::<1>()[0];
        return new_str(uuid::Builder::from_unix_timestamp_millis(ms, &bytes).into_uuid().to_string());
    }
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
    crate::io::flush_stdout();
    print!("{}", s(field(e, 2)));
    let _ = std::io::stdout().flush();
    eprint!("{}", s(field(e, 1)));
    marmot_drop(e);
    code
}

// ---------- environment variables and other programs ----------

/// `env.get(name)`: the environment variable `name`, `undefined` when it is not set or not
/// valid Unicode (also for a name `std::env::var` refuses: empty, or with `=` or NUL). Borrows.
#[no_mangle]
pub extern "C" fn marmot_env_get(_e: V, name: V) -> V {
    let n = s(name);
    if n.is_empty() || n.contains(['=', '\0']) {
        return none_h();
    }
    match std::env::var(n) {
        Ok(v) => some(new_str(v), true),
        Err(_) => none_h(),
    }
}

/// `proc.run(command, args, input?)`: runs the program (found on PATH, no shell) with the
/// input text on its standard input (none when left out) and waits for it. `ProcOutput = { code, stderr, stdout }` (code -1 when a signal ended it,
/// output as UTF-8, invalid bytes become U+FFFD). Borrows.
#[no_mangle]
pub extern "C" fn marmot_proc_run(_p: V, cmd: V, args: V, input: V) -> V {
    let argv: Vec<&str> = arr(args).v.iter().map(|a| s(*a)).collect();
    crate::io::flush_stdout();
    let mut c = std::process::Command::new(s(cmd));
    c.args(&argv);
    // `input` is 0 when the call gave none: the program reads an empty input
    let out =
        if input == 0 { c.stdin(std::process::Stdio::null()).output() } else { run_with_input(c, s(input).as_bytes()) };
    match out {
        Ok(o) => {
            let text = |b: &[u8]| new_str(String::from_utf8_lossy(b).into_owned());
            let code = i64::from(o.status.code().unwrap_or(-1));
            ok(
                record(&[("code", code, false), ("stderr", text(&o.stderr), true), ("stdout", text(&o.stdout), true)]),
                true,
            )
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => err(lit("NOT_FOUND"), true),
        Err(_) => err(lit("IO_ERROR"), true),
    }
}

/// Runs `c` with `input` on its standard input. The input is written from another thread, so a
/// program that answers before it has read everything cannot block both sides; a program that
/// stops reading early (a closed pipe) is not an error.
fn run_with_input(mut c: std::process::Command, input: &[u8]) -> std::io::Result<std::process::Output> {
    c.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    let mut child = c.spawn()?;
    let mut stdin = child.stdin.take();
    std::thread::scope(|sc| {
        let w = sc.spawn(move || {
            if let Some(mut si) = stdin.take() {
                let _ = si.write_all(input);
            }
        });
        let r = child.wait_with_output();
        let _ = w.join();
        r
    })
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
