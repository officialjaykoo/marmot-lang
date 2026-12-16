use super::*;
use std::cell::RefCell;
use std::io::{BufRead, BufReader};

// ---------- `fs.jsonLines<T>(path)` (marmot extra) ----------
//
// A reader over a JSON Lines file: each `next()` reads one line and decodes it as `T`, so a
// large file is never in memory whole. A reader is a number (an index into this thread's list
// of open readers, like a `BufWriter`); it is closed when the file ends. Blank lines are
// skipped. A line that is not valid JSON, or does not fit `T`, is an `err` with the same
// message `json.decode<T>` gives, and the next call goes on with the following line.

struct Reader {
    file: BufReader<std::fs::File>,
    ds: std::rc::Rc<Descs>,
    line: Vec<u8>,
}

thread_local! {
    static READERS: RefCell<Vec<Option<Reader>>> = const { RefCell::new(Vec::new()) };
}

/// `fs.jsonLines<T>(path)`: a reader, or the error `readToString` would give.
#[no_mangle]
pub extern "C" fn marmot_fs_json_lines(_fs: V, path: V, ptr: V, len: i64) -> V {
    let p = match crate::fsops::checked(path) {
        Ok(p) => p,
        Err(e) => return e,
    };
    if p.is_dir() {
        return crate::capabilities::fs_err("NOT_FOUND");
    }
    match std::fs::File::open(p) {
        Ok(f) => {
            let r = Reader { file: BufReader::with_capacity(64 * 1024, f), ds: descs(ptr, len), line: Vec::new() };
            let h = READERS.with(|rs| {
                let mut rs = rs.borrow_mut();
                rs.push(Some(r));
                rs.len() - 1
            });
            ok(h as V, false)
        }
        Err(e) => crate::fsops::io_err(&e),
    }
}

/// `lines.next()`: `undefined` at the end of the file, else `ok(value)` or `err(message)`.
#[no_mangle]
pub extern "C" fn marmot_lines_next(h: V) -> V {
    READERS.with(|rs| {
        let mut rs = rs.borrow_mut();
        let Some(slot) = rs.get_mut(h as usize) else { return none_h() };
        let Some(r) = slot.as_mut() else { return none_h() };
        loop {
            r.line.clear();
            match r.file.read_until(b'\n', &mut r.line) {
                Ok(0) | Err(_) => {
                    *slot = None;
                    return none_h();
                }
                Ok(_) => {}
            }
            let text = String::from_utf8_lossy(&r.line);
            let text = text.trim_end_matches(['\n', '\r']);
            if text.trim().is_empty() {
                continue;
            }
            let ds = &r.ds;
            if let Some(x) = decode_fast(text, &ds.main, ds, true) {
                return some(ok(x, crate::json::heap(&ds.main, ds)), true);
            }
            return some(
                match serde_json::from_str::<serde_json::Value>(text) {
                    Err(_) => err(new_str("invalid JSON".into()), true),
                    Ok(v) => match decode_at(&v, &ds.main, ds, true, &mut "$".to_string()) {
                        Ok(x) => ok(x, crate::json::heap(&ds.main, ds)),
                        Err(m) => err(new_str(m), true),
                    },
                },
                true,
            );
        }
    })
}
