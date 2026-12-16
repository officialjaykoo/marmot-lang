//! Stack traces for run-time failures and uncaught exceptions.
//!
//! Nothing runs at a normal call. When something fails (or an exception is thrown) the stack
//! is scanned for return addresses into compiled functions (`scan`) and each one is looked up
//! in the frame table the compiler wrote (`marmot_set_frames`; layout in `native/frames.rs` of
//! the compiler). The scan does not rely on frame pointers: the runtime's own frames and
//! trampolines between compiled frames are skipped, and the hot paths pay nothing.
use super::*;
use std::fmt::Write as _;
use std::sync::atomic::AtomicUsize;

static TABLE: AtomicUsize = AtomicUsize::new(0);

/// How many frames a trace shows (V8's `Error.stackTraceLimit` is 10 as well).
pub(crate) const SHOWN: usize = 10;

/// The compiled program hands over its frame table when it starts.
#[no_mangle]
pub extern "C" fn marmot_set_frames(table: usize) {
    TABLE.store(table, Ordering::Relaxed);
}

/// One compiled function of the table.
struct Func {
    addr: usize,
    size: usize,
    name: &'static str,
    file: &'static str,
    /// `[code offset, line, column]`, sorted by code offset.
    pos: &'static [[u32; 3]],
}

fn text(base: usize, off: u64, len: u64) -> &'static str {
    // SAFETY: the compiler wrote these offsets into the table's own bytes (UTF-8 names).
    unsafe {
        std::str::from_utf8_unchecked(std::slice::from_raw_parts((base + off as usize) as *const u8, len as usize))
    }
}

fn funcs() -> impl Iterator<Item = Func> {
    let base = TABLE.load(Ordering::Relaxed);
    let n = if base == 0 {
        0
    } else {
        // SAFETY: `base` is the compiler's table: a count, then that many 8-word records.
        unsafe { *(base as *const u64) as usize }
    };
    (0..n).map(move |i| {
        // SAFETY: as above; the table lives as long as the program.
        let r: &[u64] = unsafe { std::slice::from_raw_parts((base + 8 + i * 64) as *const u64, 8) };
        let pos: &'static [[u32; 3]] = if r[7] == 0 {
            &[]
        } else {
            // SAFETY: `r[6]` is the offset of `r[7]` triples of u32 (4-byte aligned) in the table.
            unsafe { std::slice::from_raw_parts((base + r[6] as usize) as *const [u32; 3], r[7] as usize) }
        };
        Func {
            addr: r[0] as usize,
            size: r[1] as usize,
            name: text(base, r[2], r[3]),
            file: text(base, r[4], r[5]),
            pos,
        }
    })
}

/// A compiled frame: function, file, and where in it the call (the return address) is.
pub(crate) struct Frame {
    name: &'static str,
    file: &'static str,
    line: u32,
    col: u32,
}

impl Frame {
    /// `name (file:line:col)`, as V8 prints a frame (a closure is `outer.<anonymous>`).
    fn show(&self, out: &mut impl std::fmt::Write) {
        let _ = match self.name.split_once('@') {
            Some((outer, _)) => write!(out, "{outer}.<anonymous>"),
            None => write!(out, "{}", self.name),
        };
        if self.line > 0 {
            let _ = write!(out, " ({}:{}:{})", self.file, self.line, self.col);
        } else {
            let _ = write!(out, " ({})", self.file);
        }
    }
}

/// The compiled frame a return address is in, if it is one.
pub(crate) fn lookup(ret: usize) -> Option<Frame> {
    // the call is the instruction before the return address
    let at = ret.checked_sub(1)?;
    let f = funcs().find(|f| at >= f.addr && at < f.addr + f.size)?;
    let off = (at - f.addr) as u32;
    let i = f.pos.partition_point(|p| p[0] <= off);
    let (line, col) = if i == 0 { (0, 0) } else { (f.pos[i - 1][1], f.pos[i - 1][2]) };
    Some(Frame { name: f.name, file: f.file, line, col })
}

thread_local! {
    /// Highest stack address of this thread that compiled code can use: the scan stops there.
    static STACK_TOP: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Called first thing on every thread that runs compiled code (its stack ends above this frame).
#[inline(never)]
pub(crate) fn mark_stack_top() {
    let here = 0u8;
    STACK_TOP.with(|t| t.set(std::ptr::addr_of!(here) as usize));
}

/// Is `ret` a return address into compiled code: inside a function, right after a call
/// instruction. (Stale words on the stack that only look like code addresses fail the call
/// check almost always.)
fn is_return_into_code(ret: usize) -> bool {
    let Some(f) = funcs().find(|f| ret > f.addr && ret <= f.addr + f.size) else { return false };
    let back = ret - f.addr;
    let byte = |n: usize| -> Option<u8> {
        // SAFETY: `ret - n` is inside the function's code (checked by the caller of `byte`).
        (back >= n).then(|| unsafe { *((ret - n) as *const u8) })
    };
    #[cfg(target_arch = "x86_64")]
    {
        // call rel32 | call [rip+disp32] | call reg | call r8..r15
        byte(5) == Some(0xE8)
            || (byte(6) == Some(0xFF) && byte(5) == Some(0x15))
            || (byte(2) == Some(0xFF) && byte(1).is_some_and(|m| m & 0xF8 == 0xD0))
            || (byte(3) == Some(0x41) && byte(2) == Some(0xFF) && byte(1).is_some_and(|m| m & 0xF8 == 0xD0))
    }
    #[cfg(target_arch = "aarch64")]
    {
        // bl imm26 | blr xN
        let w = if back >= 4 {
            // SAFETY: inside the function's code, 4-byte aligned instructions.
            unsafe { *((ret - 4) as *const u32) }
        } else {
            0
        };
        let _ = byte;
        w & 0xFC00_0000 == 0x9400_0000 || w & 0xFFFF_FC1F == 0xD63F_0000
    }
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    {
        let _ = byte;
        false
    }
}

/// The return addresses into compiled code on the stack from `from` up to `top`, innermost
/// first, at most `out.len()` of them: the call chain of compiled functions. The runtime's own
/// frames and trampolines in between have no frame table and are skipped, and nothing but the
/// stack words is read, so no frame layout is assumed (Windows x64 frames of Rust code do not
/// keep a frame-pointer chain the way compiled code could).
pub(crate) fn scan(from: usize, top: usize, out: &mut [usize]) -> usize {
    if TABLE.load(Ordering::Relaxed) == 0 {
        return 0;
    }
    let mut n = 0;
    let mut at = (from + 7) & !7;
    while at + 8 <= top && n < out.len() {
        // SAFETY: `at..at + 8` lies between this frame and the top of this thread's stack.
        let w = unsafe { *(at as *const usize) };
        if is_return_into_code(w) {
            out[n] = w;
            n += 1;
        }
        at += 8;
    }
    n
}

/// The call chain of the caller of this function (innermost first).
#[inline(never)]
pub(crate) fn capture(out: &mut [usize]) -> usize {
    let here = 0u8;
    let from = std::ptr::addr_of!(here) as usize;
    let top = STACK_TOP.with(std::cell::Cell::get);
    // a thread nobody marked: look at the next megabyte only
    let top = if top > from { top } else { from + (1 << 20) };
    scan(from, top, out)
}

/// Frames kept per walk: one more than a trace shows, to know that there are more.
const KEEP: usize = SHOWN + 1;

/// `    at …` lines of the compiled frames in `raw` (at most `SHOWN`, then `    ...`).
pub(crate) fn render(raw: &[usize]) -> String {
    let mut out = String::new();
    for (i, &r) in raw.iter().enumerate() {
        let Some(f) = lookup(r) else { continue };
        if i == SHOWN {
            out.push_str("    ...\n");
            break;
        }
        out.push_str("    at ");
        f.show(&mut out);
        out.push('\n');
    }
    out
}

/// The trace of the caller: `    at …` lines, empty when there are no compiled frames.
#[inline(never)]
pub(crate) fn trace_here() -> String {
    let mut raw = [0usize; KEEP];
    let n = capture(&mut raw);
    render(&raw[..n])
}

thread_local! {
    /// The call chain where the exception now in flight was thrown.
    static THROWN_AT: std::cell::RefCell<([usize; KEEP], usize)> = const { std::cell::RefCell::new(([0; KEEP], 0)) };
}

/// Remembers where an exception is thrown (return addresses only: formatting waits until
/// something reports it).
#[inline(never)]
pub(crate) fn note_throw() {
    let mut raw = [0usize; KEEP];
    let n = capture(&mut raw);
    THROWN_AT.with(|t| *t.borrow_mut() = (raw, n));
}

/// The trace of the exception last thrown on this thread.
pub(crate) fn thrown_trace() -> String {
    THROWN_AT.with(|t| {
        let (raw, n) = &*t.borrow();
        render(&raw[..*n])
    })
}

/// `file:line:col` of the innermost compiled frame where the last exception was thrown.
pub(crate) fn thrown_top() -> Option<String> {
    THROWN_AT.with(|t| {
        let (raw, n) = &*t.borrow();
        raw[..*n].iter().find_map(|r| lookup(*r)).map(|f| format!("{}:{}:{}", f.file, f.line, f.col))
    })
}

/// Trace for the stack overflow handler, which allocates nothing (it may run anywhere, even
/// inside the allocator): `    at …` lines of the chain from stack pointer `sp` up, and the
/// function `ip` is in, into `out`.
#[cfg(all(windows, target_arch = "x86_64"))]
pub(crate) fn overflow_trace(ip: usize, sp: usize, out: &mut StackText) {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentThreadStackLimits(low: *mut usize, high: *mut usize);
    }
    let (mut lo, mut hi) = (0usize, 0usize);
    // SAFETY: fills two out-parameters.
    unsafe { GetCurrentThreadStackLimits(&mut lo, &mut hi) };
    let mut raw = [0usize; KEEP];
    // the function that ran out of stack is where the instruction pointer is
    raw[0] = ip + 1;
    let n = 1 + scan(sp, hi, &mut raw[1..]);
    for (i, &r) in raw[..n].iter().enumerate() {
        let Some(f) = lookup(r) else { continue };
        if i == SHOWN {
            let _ = out.write_str("    ...\n");
            break;
        }
        let _ = out.write_str("    at ");
        f.show(out);
        let _ = out.write_str("\n");
    }
}

/// A fixed buffer for text, for the places that cannot allocate.
pub(crate) struct StackText {
    pub(crate) buf: [u8; 4096],
    pub(crate) len: usize,
}

impl std::fmt::Write for StackText {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        let n = s.len().min(self.buf.len() - self.len);
        self.buf[self.len..self.len + n].copy_from_slice(&s.as_bytes()[..n]);
        self.len += n;
        Ok(())
    }
}
