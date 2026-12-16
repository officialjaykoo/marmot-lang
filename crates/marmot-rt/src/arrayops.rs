use super::*;

// ---------- `list.binarySearch`, `list.chunks`, `list.windows` (Rust slice names) ----------

/// `list.binarySearch(xs, x)` on an array sorted by `<`: `ok(i)` where `i` is the first position
/// holding `x`, else `err(i)` where `x` would go (`slice::partition_point`, so the answer for
/// equal elements is the same on every Rust version). `kind` as `includes`: 0 `int`, 1 `number`
/// (NaN in the array or as `x` has no meaningful position), 2 string (UTF-16 order, as `<`).
/// Borrows both.
#[no_mangle]
pub extern "C" fn marmot_arr_binary_search(a: V, x: V, kind: i64) -> V {
    let v = &arr(a).v;
    let less = |y: &V| match kind {
        1 => fl(*y) < fl(x),
        2 => s(*y).encode_utf16().lt(s(x).encode_utf16()),
        _ => *y < x,
    };
    let at = v.partition_point(less);
    let found = at < v.len()
        && match kind {
            1 => fl(v[at]) == fl(x),
            2 => s(v[at]) == s(x),
            _ => v[at] == x,
        };
    if found {
        ok(at as i64, false)
    } else {
        err(at as i64, false)
    }
}

fn size(n: i64, what: &str) -> usize {
    if n <= 0 {
        panic_msg(&format!("RangeError: {what} size must be positive, got {n}"));
    }
    n as usize
}

/// `list.chunks(xs, n)`: pieces of `n` elements, the last one shorter when `n` does not divide
/// the length (Rust's `chunks`). Borrows `a`.
#[no_mangle]
pub extern "C" fn marmot_arr_chunks(a: V, n: i64) -> V {
    let n = size(n, "chunk");
    let o = arr(a);
    let h = o.heap == 1;
    new_arr(1, o.v.chunks(n).map(|c| new_arr(o.heap, c.iter().map(|x| dup_if(h, *x)).collect())).collect())
}

/// `list.windows(xs, n)`: every run of `n` neighbours, overlapping (none when the array has
/// fewer than `n` elements; Rust's `windows`). Borrows `a`.
#[no_mangle]
pub extern "C" fn marmot_arr_windows(a: V, n: i64) -> V {
    let n = size(n, "window");
    let o = arr(a);
    let h = o.heap == 1;
    new_arr(1, o.v.windows(n).map(|c| new_arr(o.heap, c.iter().map(|x| dup_if(h, *x)).collect())).collect())
}
