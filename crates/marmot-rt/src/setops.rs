use super::*;

// ---------- the ES2025 `Set` methods (`union`, `intersection` …) ----------
//
// A `Set<T>` is a Map without values. These follow the ECMAScript specification, including the
// order of the result: `union` is this set's elements then the other's new ones;
// `intersection` follows the smaller set (this one when the sizes are equal);
// `difference` keeps this set's order; `symmetricDifference` is this set's remaining elements
// then the other's new ones.

fn len(o: &MapObj) -> usize {
    o.keys.len()
}

/// A new empty set with the key kind of `like`.
fn empty_like(like: &MapObj) -> V {
    marmot_map_new(like.skeys, 0)
}

fn add(set: V, key: V, string_keys: bool) {
    map_insert(set, dup_if(string_keys, key), 0);
}

/// `a.union(b)` (op 0), `a.intersection(b)` (1), `a.difference(b)` (2), `a.symmetricDifference(b)` (3).
/// Borrows both; the result is new.
#[no_mangle]
pub extern "C" fn marmot_set_op(a: V, b: V, op: i64) -> V {
    let (x, y) = (map(a), map(b));
    let strs = x.skeys == 1;
    let out = empty_like(x);
    match op {
        0 => {
            x.keys.iter().for_each(|k| add(out, *k, strs));
            y.keys.iter().for_each(|k| add(out, *k, strs));
        }
        1 => {
            if len(x) <= len(y) {
                x.keys.iter().filter(|k| map_find(y, **k).is_some()).for_each(|k| add(out, *k, strs));
            } else {
                y.keys.iter().filter(|k| map_find(x, **k).is_some()).for_each(|k| add(out, *k, strs));
            }
        }
        2 => x.keys.iter().filter(|k| map_find(y, **k).is_none()).for_each(|k| add(out, *k, strs)),
        _ => {
            x.keys.iter().filter(|k| map_find(y, **k).is_none()).for_each(|k| add(out, *k, strs));
            y.keys.iter().filter(|k| map_find(x, **k).is_none()).for_each(|k| add(out, *k, strs));
        }
    }
    out
}

/// `a.isSubsetOf(b)` (op 0), `a.isSupersetOf(b)` (1), `a.isDisjointFrom(b)` (2). Borrows both.
#[no_mangle]
pub extern "C" fn marmot_set_rel(a: V, b: V, op: i64) -> i64 {
    let (x, y) = (map(a), map(b));
    let all_in = |s: &MapObj, t: &MapObj| s.keys.iter().all(|k| map_find(t, *k).is_some());
    let r = match op {
        0 => len(x) <= len(y) && all_in(x, y),
        1 => len(x) >= len(y) && all_in(y, x),
        _ => {
            if len(x) <= len(y) {
                !x.keys.iter().any(|k| map_find(y, *k).is_some())
            } else {
                !y.keys.iter().any(|k| map_find(x, *k).is_some())
            }
        }
    };
    i64::from(r)
}
