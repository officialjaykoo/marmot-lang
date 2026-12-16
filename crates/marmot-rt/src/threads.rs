use super::*;

// ---------- threads that run compiled code: command-line flags, crash handling ----------

/// The value of `--name value` / `--name=value` on the command line.
pub(crate) fn flag(name: &str) -> Option<String> {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < argv.len() {
        if let Some(rest) = argv[i].strip_prefix("--") {
            match rest.split_once('=') {
                Some((k, v)) if k == name => return Some(v.to_string()),
                Some(_) => {}
                None if rest == name => return argv.get(i + 1).cloned(),
                None => i += 1,
            }
        }
        i += 1;
    }
    None
}
/// Reports a crash of a server thread to whoever waits for the reply.
pub(crate) type CrashReport = Box<dyn FnOnce(&str)>;

thread_local! {
    /// Set by a native package (the HTTP server) on a thread that runs compiled code for it:
    /// where a crash of that thread is reported.
    pub(crate) static CRASH: std::cell::RefCell<Option<CrashReport>> = const { std::cell::RefCell::new(None) };
}

/// On a server or worker thread: reports the crash to whoever waits for it and stops this
/// thread for good (compiled code has no unwinding, so the thread cannot go on; its values
/// stay allocated). Elsewhere returns and the program stops as usual.
pub(crate) fn handler_crashed(msg: &str) {
    // a crashed request or message changes nothing in the database (if a package keeps one)
    let _ = unit_release(false, false);
    if let Some(report) = CRASH.with(|c| c.borrow_mut().take()) {
        report(msg);
        end_thread();
    }
    if let Some(tx) = WORKER_CRASH.with(|c| c.borrow_mut().take()) {
        let _ = tx.send(Err(msg.to_string()));
        end_thread();
    }
}

/// Ends this (crashed) thread without going back through its frames. On Windows the thread
/// exits (`ExitThread`: its stack and OS thread are given back; the values its frames held stay
/// allocated, a few per crash). A parked thread instead would keep a whole thread per crash, so
/// requests that crash on purpose could pile up threads until the server cannot start one.
/// Elsewhere a forced exit (`pthread_exit`) unwinds, which compiled frames do not support:
/// the thread parks for good.
pub(crate) fn end_thread() -> ! {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        extern "system" {
            fn ExitThread(code: u32) -> !;
        }
        // SAFETY: nothing on this thread runs again. The frames skipped (compiled code, the
        // request loop, the thread's start) own only heap values and channel ends, which leak;
        // no other thread points into this stack. Thread-local destructors run as the thread
        // exits.
        unsafe { ExitThread(0) }
    }
    #[cfg(not(windows))]
    loop {
        std::thread::park();
    }
}

/// A Rust panic inside the runtime while compiled code runs on a server or worker thread is a
/// crash of that request or worker (the thread cannot unwind through compiled code).
pub(crate) fn install_crash_hook() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let default_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let msg = info
                .payload()
                .downcast_ref::<&str>()
                .map(|m| m.to_string())
                .or_else(|| info.payload().downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "runtime panic".into());
            handler_crashed(&msg);
            default_hook(info);
        }));
    });
}
