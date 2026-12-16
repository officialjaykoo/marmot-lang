use super::*;
use crate::capabilities::{fs_err, outside_root};
use std::sync::Mutex;

// ---------- `fs.createWriter`, `fs.lines` ----------
// A write stream is a number (1, 2, ...) into a list of open writers. Each holds a buffer that
// goes to its file in large chunks. Buffers are flushed by `finish()`, before any other `fs`
// call that could see the file, and when the process exits (so nothing is lost on a normal
// end or a `return`; a crash that kills the process outright is the one case that loses the
// last chunk, as with any buffered writer).

struct Writer {
    path: String,
    file: Option<std::fs::File>,
    buf: Vec<u8>,
    written: u64,
    failed: bool,
}

/// A chunk this big is written out at once.
const CHUNK: usize = 1 << 20;

static WRITERS: Mutex<Vec<Option<Writer>>> = Mutex::new(Vec::new());

impl Writer {
    fn flush(&mut self) {
        if self.buf.is_empty() {
            return;
        }
        if let Some(f) = self.file.as_mut() {
            if f.write_all(&self.buf).is_err() {
                self.failed = true;
            }
        }
        self.written += self.buf.len() as u64;
        self.buf.clear();
    }
}

fn writers() -> std::sync::MutexGuard<'static, Vec<Option<Writer>>> {
    WRITERS.lock().unwrap_or_else(|e| e.into_inner())
}

extern "C" {
    fn atexit(cb: extern "C" fn()) -> i32;
}

extern "C" fn flush_at_exit() {
    for w in writers().iter_mut().flatten() {
        w.flush();
        if w.failed {
            eprintln!("marmot: writing to {} failed (call finish() to get the error)", w.path);
        }
    }
}

/// Writes out every open writer's buffer (called before other `fs` calls).
pub(crate) fn flush_writers() {
    if let Ok(mut ws) = WRITERS.try_lock() {
        ws.iter_mut().flatten().for_each(Writer::flush);
    }
}

fn open_writer(path: V, append: bool) -> V {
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
    let file = made.and_then(|_| {
        let mut o = std::fs::OpenOptions::new();
        if append {
            o.append(true).create(true);
        } else {
            o.write(true).create(true).truncate(true);
        }
        o.open(full)
    });
    let Ok(file) = file else { return fs_err("IO_ERROR") };
    static HOOK: std::sync::Once = std::sync::Once::new();
    // SAFETY: `flush_at_exit` is a plain `extern "C"` function that lives for the whole run.
    HOOK.call_once(|| unsafe {
        atexit(flush_at_exit);
    });
    let mut ws = writers();
    let w = Writer {
        path: p.to_string(),
        file: Some(file),
        buf: Vec::with_capacity(CHUNK + 4096),
        written: 0,
        failed: false,
    };
    ws.push(Some(w));
    ok(ws.len() as i64, false)
}

#[no_mangle]
pub extern "C" fn marmot_fs_create_write(_fs: V, path: V) -> V {
    open_writer(path, false)
}

#[no_mangle]
pub extern "C" fn marmot_fs_create_append(_fs: V, path: V) -> V {
    open_writer(path, true)
}

/// Appends to the buffer of write stream `h` (the callback adds bytes) and returns how many it
/// added; the buffer goes to the file when it holds a chunk.
pub(crate) fn writer_append(h: V, add: impl FnOnce(&mut Vec<u8>)) -> i64 {
    let mut ws = writers();
    let Some(Some(w)) = usize::try_from(h - 1).ok().and_then(|i| ws.get_mut(i)) else {
        drop(ws);
        panic_msg("write to a write stream that was ended")
    };
    let before = w.buf.len();
    add(&mut w.buf);
    let added = (w.buf.len() - before) as i64;
    if w.buf.len() >= CHUNK {
        w.flush();
    }
    added
}

fn put(h: V, text: &str, newline: bool) -> i64 {
    writer_append(h, |buf| {
        buf.extend_from_slice(text.as_bytes());
        if newline {
            buf.push(b'\n');
        }
    })
}

#[no_mangle]
pub extern "C" fn marmot_ws_write(h: V, text: V) -> i64 {
    put(h, s(text), false)
}

#[no_mangle]
pub extern "C" fn marmot_ws_write_line(h: V, text: V) -> i64 {
    put(h, s(text), true)
}

#[no_mangle]
pub extern "C" fn marmot_ws_end(h: V) -> V {
    let mut ws = writers();
    let Some(slot) = usize::try_from(h - 1).ok().and_then(|i| ws.get_mut(i)) else {
        drop(ws);
        panic_msg("end of a write stream that does not exist")
    };
    let Some(mut w) = slot.take() else {
        drop(ws);
        panic_msg("a write stream was ended twice")
    };
    w.flush();
    w.file = None; // closes the file (no fsync: Node's `finish()` does not either)
    if w.failed {
        return fs_err("IO_ERROR");
    }
    ok(w.written as i64, false)
}

/// Files of at least this size are mapped instead of read into memory first.
const MAP_FROM: u64 = 1 << 20;

/// `fs.lines(path)`: the lines as an array (`\n` or `\r\n` ends one; no empty last line).
#[no_mangle]
pub extern "C" fn marmot_fs_read_lines(_fs: V, path: V) -> V {
    let p = s(path);
    if outside_root(p) {
        return fs_err("OUTSIDE_ROOT");
    }
    flush_writers();
    let full = std::path::Path::new(p);
    if !full.exists() || full.is_dir() {
        return fs_err("NOT_FOUND");
    }
    let Ok(file) = std::fs::File::open(full) else { return fs_err("IO_ERROR") };
    let size = file.metadata().map_or(0, |m| m.len());
    let owned;
    let mapped;
    let bytes: &[u8] = if size >= MAP_FROM {
        // SAFETY: the map is read once, inside this call, and dropped before returning; a
        // program that truncates the same file at the same moment is not supported.
        match unsafe { memmap2::Mmap::map(&file) } {
            Ok(m) => {
                mapped = m;
                &mapped
            }
            Err(_) => return fs_err("IO_ERROR"),
        }
    } else {
        match std::fs::read(full) {
            Ok(b) => {
                owned = b;
                &owned
            }
            Err(_) => return fs_err("IO_ERROR"),
        }
    };
    let Ok(text) = std::str::from_utf8(bytes) else { return fs_err("IO_ERROR") };
    let mut lines: Vec<V> = Vec::with_capacity(memchr::memchr_iter(b'\n', bytes).count() + 1);
    if text.len() <= crate::strings::KEEP_BULK {
        // the file's text once, and every line a view of it (one allocation per line, no copy)
        let root = new_str(text.to_string());
        let cut = crate::strings::Cutter::new(root, true);
        let end_of = |start: usize, end: usize| if end > start && bytes[end - 1] == b'\r' { end - 1 } else { end };
        let mut start = 0;
        for end in memchr::memchr_iter(b'\n', bytes) {
            lines.push(cut.cut(start, end_of(start, end)));
            start = end + 1;
        }
        if start < text.len() {
            lines.push(cut.cut(start, end_of(start, text.len())));
        }
        marmot_drop(root);
        return ok(new_arr(1, lines), true);
    }
    let mut start = 0;
    for end in memchr::memchr_iter(b'\n', bytes) {
        lines.push(new_str(line_at(text, start, end).to_string()));
        start = end + 1;
    }
    if start < text.len() {
        lines.push(new_str(line_at(text, start, text.len()).to_string()));
    }
    ok(new_arr(1, lines), true)
}

fn line_at(text: &str, start: usize, end: usize) -> &str {
    let line = &text[start..end];
    line.strip_suffix('\r').unwrap_or(line)
}
