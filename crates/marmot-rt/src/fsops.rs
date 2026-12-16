use super::*;
use crate::capabilities::{fs_err, outside_root};

// ---------- more of `fs` (Rust `std::fs` names), `paths.*` ----------
//
// Every function takes the capability first (ignored), refuses paths that leave the working
// folder (`OUTSIDE_ROOT`) and writes out open `BufWriter`s first, so it sees what the program
// wrote. `FsError`: `NOT_FOUND` (also for a file where a folder was wanted and the reverse
// is `NOT_A_DIR`), `IO_ERROR` for the rest.

/// The error for a failed `std::fs` call.
pub(crate) fn io_err(e: &std::io::Error) -> V {
    match e.kind() {
        std::io::ErrorKind::NotFound => fs_err("NOT_FOUND"),
        std::io::ErrorKind::NotADirectory => fs_err("NOT_A_DIR"),
        _ => fs_err("IO_ERROR"),
    }
}

/// The path of a call, or the error to return at once.
pub(crate) fn checked<'a>(p: V) -> Result<&'a std::path::Path, V> {
    let p = s(p);
    if outside_root(p) {
        return Err(fs_err("OUTSIDE_ROOT"));
    }
    flush_writers();
    Ok(std::path::Path::new(if p.is_empty() { "." } else { p }))
}

/// `Result<int, FsError>` of a call that gives no value (the int is 0).
fn unit(r: std::io::Result<()>) -> V {
    match r {
        Ok(()) => ok(0, false),
        Err(e) => io_err(&e),
    }
}

/// `fs.tryExists(path)`: `ok(true)` when something is there (`Path::try_exists`: a path that
/// cannot be looked at, for instance for lack of permission, is an `IO_ERROR`).
#[no_mangle]
pub extern "C" fn marmot_fs_try_exists(_fs: V, path: V) -> V {
    match checked(path).map(|p| p.try_exists()) {
        Err(e) => e,
        Ok(Ok(b)) => ok(i64::from(b), false),
        Ok(Err(e)) => io_err(&e),
    }
}

#[no_mangle]
pub extern "C" fn marmot_fs_create_dir_all(_fs: V, path: V) -> V {
    match checked(path) {
        Err(e) => e,
        Ok(p) => unit(std::fs::create_dir_all(p)),
    }
}

#[no_mangle]
pub extern "C" fn marmot_fs_remove_file(_fs: V, path: V) -> V {
    match checked(path) {
        Err(e) => e,
        Ok(p) => unit(std::fs::remove_file(p)),
    }
}

#[no_mangle]
pub extern "C" fn marmot_fs_remove_dir_all(_fs: V, path: V) -> V {
    match checked(path) {
        Err(e) => e,
        Ok(p) => unit(std::fs::remove_dir_all(p)),
    }
}

/// `fs.renameTo(from, to)`: `std::fs::rename` (replaces `to` when it is a file).
#[no_mangle]
pub extern "C" fn marmot_fs_rename_to(_fs: V, from: V, to: V) -> V {
    match (checked(from), checked(to)) {
        (Err(e), _) | (_, Err(e)) => e,
        (Ok(a), Ok(b)) => unit(std::fs::rename(a, b)),
    }
}

/// `fs.metadata(path)`: `{ isDir, len, modifiedMs }` (milliseconds since 1970; 0 when the
/// system keeps no modification time).
#[no_mangle]
pub extern "C" fn marmot_fs_metadata(_fs: V, path: V) -> V {
    let p = match checked(path) {
        Ok(p) => p,
        Err(e) => return e,
    };
    match std::fs::metadata(p) {
        Ok(m) => {
            let ms = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_millis() as i64);
            ok(
                record(&[
                    ("isDir", i64::from(m.is_dir()), false),
                    ("len", m.len() as i64, false),
                    ("modifiedMs", ms, false),
                ]),
                true,
            )
        }
        Err(e) => io_err(&e),
    }
}

/// `fs.readDir(path)`: the entries of one folder, `{ isDir, name }`, in code point order of
/// the name (`listFiles` is the recursive one).
#[no_mangle]
pub extern "C" fn marmot_fs_read_dir(_fs: V, path: V) -> V {
    let p = match checked(path) {
        Ok(p) => p,
        Err(e) => return e,
    };
    if p.is_file() {
        return fs_err("NOT_A_DIR");
    }
    let rd = match std::fs::read_dir(p) {
        Ok(r) => r,
        Err(e) => return io_err(&e),
    };
    let mut rows: Vec<(String, bool)> = Vec::new();
    for e in rd {
        let Ok(e) = e else { return fs_err("IO_ERROR") };
        let is_dir = e.metadata().map(|m| m.is_dir()).unwrap_or(false);
        rows.push((e.file_name().to_string_lossy().into_owned(), is_dir));
    }
    rows.sort();
    let items =
        rows.into_iter().map(|(n, d)| record(&[("isDir", i64::from(d), false), ("name", new_str(n), true)])).collect();
    ok(new_arr(1, items), true)
}

/// `fs.readBytes(path)`: the file as a `Uint8Array`.
#[no_mangle]
pub extern "C" fn marmot_fs_read_bytes(_fs: V, path: V) -> V {
    let p = match checked(path) {
        Ok(p) => p,
        Err(e) => return e,
    };
    if p.is_dir() {
        return fs_err("NOT_FOUND");
    }
    match std::fs::read(p) {
        Ok(b) => ok(u8_array(&b), true),
        Err(e) => io_err(&e),
    }
}

/// `fs.writeBytes(path, bytes)`: writes the elements of a `Uint8Array` (folders above are made,
/// as `writeString` does); the value is the number of bytes.
#[no_mangle]
pub extern "C" fn marmot_fs_write_bytes(_fs: V, path: V, bytes: V) -> V {
    let p = match checked(path) {
        Ok(p) => p,
        Err(e) => return e,
    };
    let made = match p.parent() {
        Some(d) if !d.as_os_str().is_empty() => std::fs::create_dir_all(d),
        _ => Ok(()),
    };
    let data = ta_bytes(bytes);
    match made.and_then(|_| std::fs::write(p, data)) {
        Ok(()) => ok(data.len() as i64, false),
        Err(e) => io_err(&e),
    }
}

// ---------- `paths.*`: text only, `/` separators, no access to the file system ----------

/// `paths.joinPath(a, b)`: `b` after `a` with one `/` between; an absolute `b` (starting with
/// `/`) replaces `a`, an empty `a` gives `b`, as `Path::join` does.
#[no_mangle]
pub extern "C" fn marmot_paths_join_path(a: V, b: V) -> V {
    let (a, b) = (s(a), s(b));
    let out = if b.starts_with('/') || a.is_empty() {
        b.to_string()
    } else if a.ends_with('/') {
        format!("{a}{b}")
    } else {
        format!("{a}/{b}")
    };
    new_str(out)
}

/// The path without trailing `/` (but `/` stays `/`).
fn trimmed(p: &str) -> &str {
    let t = p.trim_end_matches('/');
    if t.is_empty() && p.starts_with('/') {
        "/"
    } else {
        t
    }
}

/// The last component, or `None` for `""`, `/`, and a path ending in `..`.
fn last_component(p: &str) -> Option<&str> {
    let t = trimmed(p);
    if t.is_empty() || t == "/" {
        return None;
    }
    let name = t.rsplit('/').next().unwrap_or(t);
    // `a/./b` is `a/b` to `Path`, a `.` alone as the last component is dropped
    if name == ".." {
        return None;
    }
    if name == "." {
        return last_component(&t[..t.len() - 1]);
    }
    Some(name)
}

/// `paths.fileName(p)`: the last component (`Path::file_name`).
#[no_mangle]
pub extern "C" fn marmot_paths_file_name(p: V) -> V {
    match last_component(s(p)) {
        Some(n) => some(new_str(n.to_string()), true),
        None => none_h(),
    }
}

/// `paths.extension(p)`: the text after the last `.` of the file name, none for `.bashrc`,
/// `a`, `a.` gives `""` (`Path::extension`).
#[no_mangle]
pub extern "C" fn marmot_paths_extension(p: V) -> V {
    let Some(n) = last_component(s(p)) else { return none_h() };
    if n == ".." {
        return none_h();
    }
    match n.rfind('.') {
        Some(0) | None => none_h(),
        Some(i) => some(new_str(n[i + 1..].to_string()), true),
    }
}

/// `paths.parent(p)`: everything before the last component (`Path::parent`): `a/b` gives `a`,
/// `a` gives `""`, `/` and `""` give none.
#[no_mangle]
pub extern "C" fn marmot_paths_parent(p: V) -> V {
    let t = trimmed(s(p));
    if t.is_empty() || t == "/" {
        return none_h();
    }
    let up = match t.rfind('/') {
        None => "",
        Some(0) => "/",
        Some(i) => trimmed(&t[..i]),
    };
    some(new_str(up.to_string()), true)
}
