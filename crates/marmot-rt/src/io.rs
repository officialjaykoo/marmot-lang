use super::*;
use crate::capabilities::FAKE;
use std::io::{BufRead, IsTerminal, Read};
use std::sync::Mutex;

// ---------- `io: Io` (standard input and output), `clock.sleepMs`, `clock.monotonicNs` ----------
//
// Standard output is streamed: `io.writeStr` and `io.writeLine` fill a 64 KiB buffer that goes
// out when it is full, before the program reads standard input (a prompt shows before the
// answer is waited for), before a `log` line, and when the program ends; when standard output
// is a terminal every write goes out at once. Standard input is read as UTF-8 (bytes that are
// not become U+FFFD) and a closed or broken input is the end of the input.

const OUT_CHUNK: usize = 1 << 16;

static OUT: Mutex<Vec<u8>> = Mutex::new(Vec::new());

fn out() -> std::sync::MutexGuard<'static, Vec<u8>> {
    OUT.lock().unwrap_or_else(|e| e.into_inner())
}

fn is_tty() -> bool {
    static TTY: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *TTY.get_or_init(|| std::io::stdout().is_terminal())
}

fn drain(buf: &mut Vec<u8>) {
    if !buf.is_empty() {
        let mut so = std::io::stdout().lock();
        let _ = so.write_all(buf);
        let _ = so.flush();
        buf.clear();
    }
}

/// Sends what `io.writeStr` kept back to standard output (also called before anything else
/// writes there, and when the program ends).
pub(crate) fn flush_stdout() {
    if let Ok(mut b) = OUT.try_lock() {
        drain(&mut b);
    }
}

extern "C" {
    fn atexit(cb: extern "C" fn()) -> i32;
}

extern "C" fn flush_out_at_exit() {
    flush_stdout();
}

fn put_out(text: &str, newline: bool) -> i64 {
    static HOOK: std::sync::Once = std::sync::Once::new();
    // SAFETY: `flush_out_at_exit` is a plain `extern "C"` function that lives for the whole run.
    HOOK.call_once(|| unsafe {
        atexit(flush_out_at_exit);
    });
    let mut b = out();
    b.extend_from_slice(text.as_bytes());
    if newline {
        b.push(b'\n');
    }
    if b.len() >= OUT_CHUNK || is_tty() {
        drain(&mut b);
    }
    (text.len() + usize::from(newline)) as i64
}

#[no_mangle]
pub extern "C" fn marmot_io_write_str(_io: V, text: V) -> i64 {
    put_out(s(text), false)
}

#[no_mangle]
pub extern "C" fn marmot_io_write_line(_io: V, text: V) -> i64 {
    put_out(s(text), true)
}

#[no_mangle]
pub extern "C" fn marmot_io_flush(_io: V) -> i64 {
    flush_stdout();
    0
}

/// `io.readStdin()`: everything left on standard input (a test's `io` has none).
#[no_mangle]
pub extern "C" fn marmot_io_read_stdin(io: V) -> V {
    if io == FAKE {
        return new_str(String::new());
    }
    flush_stdout();
    let mut bytes = Vec::new();
    let _ = std::io::stdin().lock().read_to_end(&mut bytes);
    new_str(String::from_utf8_lossy(&bytes).into_owned())
}

/// `io.readLine()`: the next line without its `\n` or `\r\n`, `undefined` at the end of the input.
#[no_mangle]
pub extern "C" fn marmot_io_read_line(io: V) -> V {
    if io == FAKE {
        return none_h();
    }
    flush_stdout();
    let mut bytes = Vec::new();
    match std::io::stdin().lock().read_until(b'\n', &mut bytes) {
        Ok(0) | Err(_) => none_h(),
        Ok(_) => {
            if bytes.last() == Some(&b'\n') {
                bytes.pop();
                if bytes.last() == Some(&b'\r') {
                    bytes.pop();
                }
            }
            some(new_str(String::from_utf8_lossy(&bytes).into_owned()), true)
        }
    }
}

/// `clock.sleepMs(ms)`: waits (a test's clock stands still, so it does not wait). Value 0.
#[no_mangle]
pub extern "C" fn marmot_clock_sleep(c: V, ms: i64) -> i64 {
    if c != FAKE && ms > 0 {
        flush_stdout();
        std::thread::sleep(std::time::Duration::from_millis(ms as u64));
    }
    0
}

/// `clock.monotonicNs()`: nanoseconds since the first call, from `Instant` (never goes back,
/// unaffected by the wall clock); a test's clock stands still at 0.
#[no_mangle]
pub extern "C" fn marmot_clock_monotonic(c: V) -> i64 {
    if c == FAKE {
        return 0;
    }
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_nanos() as i64
}
