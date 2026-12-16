use super::*;

// ---------- database (`db: Db`: SQLite through rusqlite, a table per name) ----------

/// One connection for the whole program; a global (not per thread) so that the HTTP server's
/// replacement worker (after a crash) keeps an in-memory database.
pub(crate) static DB: std::sync::Mutex<Option<rusqlite::Connection>> = std::sync::Mutex::new(None);

pub(crate) type DbGuard = std::sync::MutexGuard<'static, Option<rusqlite::Connection>>;

thread_local! {
    /// While an HTTP request or a worker message runs (a unit): `Some`, holding the database
    /// lock from the unit's first `db` call (which also begins a transaction) to its end.
    pub(crate) static UNIT: std::cell::RefCell<Option<Option<DbGuard>>> = const { std::cell::RefCell::new(None) };
}

/// The locked database: the `--db` flag (a file), else in memory; opened on first use.
pub(crate) fn lock_db() -> DbGuard {
    let mut slot = lock(&DB);
    if slot.is_none() {
        let path = flag("db").unwrap_or_else(|| ":memory:".into());
        match rusqlite::Connection::open(&path) {
            Ok(conn) => *slot = Some(conn),
            Err(e) => {
                drop(slot);
                panic_msg(&format!("cannot open database {path}: {e}"))
            }
        }
    }
    slot
}

/// Runs `f` on the database. In a unit the lock is taken once and kept (with `BEGIN`), so the
/// unit's reads and writes are one transaction that no other request or worker interleaves
/// with: a `get` then `update` cannot lose another request's write. Elsewhere each call
/// locks on its own.
pub(crate) fn with_db<R>(f: impl FnOnce(&rusqlite::Connection) -> rusqlite::Result<R>) -> R {
    let in_unit = UNIT.with(|u| u.borrow().is_some());
    let r = if in_unit {
        let holding = UNIT.with(|u| matches!(&*u.borrow(), Some(Some(_))));
        if !holding {
            let g = lock_db();
            let begun = g.as_ref().map(|c| c.execute_batch("BEGIN"));
            UNIT.with(|u| *u.borrow_mut() = Some(Some(g)));
            if let Some(Err(e)) = begun {
                panic_msg(&format!("database error: {e}"));
            }
        }
        UNIT.with(|u| match &*u.borrow() {
            Some(Some(g)) => match g.as_ref() {
                Some(conn) => f(conn),
                None => Err(rusqlite::Error::InvalidQuery),
            },
            _ => Err(rusqlite::Error::InvalidQuery),
        })
    } else {
        let slot = lock_db();
        let r = match slot.as_ref() {
            Some(conn) => f(conn),
            None => Err(rusqlite::Error::InvalidQuery),
        };
        // Released before a possible crash, so that the next request can still use the database.
        drop(slot);
        r
    };
    r.unwrap_or_else(|e| panic_msg(&format!("database error: {e}")))
}

pub(crate) fn unit_begin() {
    UNIT.with(|u| *u.borrow_mut() = Some(None));
}

/// Ends the unit's transaction: `COMMIT` when `keep`, else `ROLLBACK`; releases the lock.
/// The unit goes on (`still`) or ends.
pub(crate) fn unit_release(keep: bool, still: bool) -> Result<(), String> {
    let held = UNIT.with(|u| {
        let mut u = u.borrow_mut();
        let g = u.as_mut().and_then(Option::take);
        if !still {
            *u = None;
        }
        g
    });
    let Some(g) = held else { return Ok(()) };
    let r = match g.as_ref() {
        Some(conn) => conn.execute_batch(if keep { "COMMIT" } else { "ROLLBACK" }).map_err(|e| e.to_string()),
        None => Ok(()),
    };
    if r.is_err() && keep {
        if let Some(conn) = g.as_ref() {
            let _ = conn.execute_batch("ROLLBACK");
        }
    }
    drop(g);
    r.map_err(|e| format!("database error: {e}"))
}

pub(crate) fn unit_end() -> Result<(), String> {
    unit_release(true, false)
}

/// `table(name)`: the name, checked.
#[no_mangle]
pub extern "C" fn marmot_table(name: V) -> V {
    let n = s(name);
    let mut cs = n.chars();
    let first_ok = cs.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_');
    if !first_ok || !cs.all(|c| c.is_ascii_alphanumeric() || c == '_') {
        panic_msg(&format!("bad table name {n}"));
    }
    marmot_dup(name);
    name
}

pub(crate) fn ensure_table(conn: &rusqlite::Connection, t: &str) -> rusqlite::Result<()> {
    conn.execute(&format!("CREATE TABLE IF NOT EXISTS \"{t}\" (id TEXT PRIMARY KEY, data TEXT NOT NULL)"), [])?;
    Ok(())
}

/// A row read back from its JSON text.
pub(crate) fn decode_row(t: &str, data: &str, ds: &Descs) -> V {
    if let Some(x) = decode_fast(data, &ds.main, ds, false) {
        return x;
    }
    serde_json::from_str::<serde_json::Value>(data).ok().and_then(|v| decode(&v, &ds.main, ds)).unwrap_or_else(|| {
        let shown: String = data.chars().take(120).collect();
        panic_msg(&format!("bad row in table {t}: the stored JSON {shown} does not decode as the table's row type"))
    })
}

/// (id, JSON text) of a row record.
pub(crate) fn encode_row(row: V, ds: &Descs) -> (String, String) {
    let D::Rec(fs, _) = deref(&ds.main, ds) else { panic_msg("a table row must be a record") };
    let id = fs.iter().position(|(n, _)| n == "id").map(|i| s(field(row, i)).to_string()).unwrap_or_default();
    (id, json_text(row, &ds.main, ds))
}

#[no_mangle]
pub extern "C" fn marmot_db_get(_db: V, t: V, id: V, ptr: V, len: i64) -> V {
    let ds = descs(ptr, len);
    let name = s(t);
    let data: Option<String> = with_db(|c| {
        ensure_table(c, name)?;
        let mut st = c.prepare(&format!("SELECT data FROM \"{name}\" WHERE id = ?1"))?;
        let mut rows = st.query([s(id)])?;
        match rows.next()? {
            Some(r) => Ok(Some(r.get(0)?)),
            None => Ok(None),
        }
    });
    match data {
        Some(d) => some(decode_row(name, &d, &ds), heap(&ds.main, &ds)),
        None => none_of(heap(&ds.main, &ds)),
    }
}

#[no_mangle]
pub extern "C" fn marmot_db_all(_db: V, t: V, ptr: V, len: i64) -> V {
    let ds = descs(ptr, len);
    let name = s(t);
    let rows: Vec<String> = with_db(|c| {
        ensure_table(c, name)?;
        let mut st = c.prepare(&format!("SELECT data FROM \"{name}\" ORDER BY id"))?;
        let rows = st.query_map([], |r| r.get::<_, String>(0))?;
        rows.collect()
    });
    let heap = i64::from(heap(&ds.main, &ds));
    new_arr(heap, rows.iter().map(|d| decode_row(name, d, &ds)).collect())
}

#[no_mangle]
pub extern "C" fn marmot_db_insert(_db: V, t: V, row: V, ptr: V, len: i64) -> V {
    let ds = descs(ptr, len);
    let name = s(t);
    let (id, data) = encode_row(row, &ds);
    let added = with_db(|c| {
        ensure_table(c, name)?;
        let n = c.execute(&format!("INSERT OR IGNORE INTO \"{name}\" (id, data) VALUES (?1, ?2)"), [&id, &data])?;
        Ok(n == 1)
    });
    if !added {
        return err(lit("DUPLICATE_ID"), true);
    }
    marmot_dup(row);
    ok(row, true)
}

#[no_mangle]
pub extern "C" fn marmot_db_update(_db: V, t: V, row: V, ptr: V, len: i64) -> V {
    let ds = descs(ptr, len);
    let name = s(t);
    let (id, data) = encode_row(row, &ds);
    let changed = with_db(|c| {
        ensure_table(c, name)?;
        c.execute(&format!("UPDATE \"{name}\" SET data = ?1 WHERE id = ?2"), [&data, &id])
    });
    if changed == 0 {
        return err(lit("NOT_FOUND"), true);
    }
    marmot_dup(row);
    ok(row, true)
}

/// `db.delete(t, id)`: the removed row, or `NOT_FOUND`. The id is a bound parameter.
#[no_mangle]
pub extern "C" fn marmot_db_delete(_db: V, t: V, id: V, ptr: V, len: i64) -> V {
    let ds = descs(ptr, len);
    let name = s(t);
    let data: Option<String> = with_db(|c| {
        ensure_table(c, name)?;
        let old = c
            .query_row(&format!("SELECT data FROM \"{name}\" WHERE id = ?1"), [s(id)], |r| r.get(0))
            .map(Some)
            .or_else(|e| if e == rusqlite::Error::QueryReturnedNoRows { Ok(None) } else { Err(e) })?;
        c.execute(&format!("DELETE FROM \"{name}\" WHERE id = ?1"), [s(id)])?;
        Ok(old)
    });
    match data {
        Some(d) => ok(decode_row(name, &d, &ds), heap(&ds.main, &ds)),
        None => err(lit("NOT_FOUND"), true),
    }
}

/// `db.findBy(t, field, value)`: the rows whose `field` equals `value` (id order). The field path
/// and the value are bound parameters; `kind` says how to bind the value (0 int, 1 float,
/// 2 boolean, 3 string).
#[no_mangle]
pub extern "C" fn marmot_db_find_by(_db: V, t: V, field: V, value: V, kind: i64, ptr: V, len: i64) -> V {
    let ds = descs(ptr, len);
    let name = s(t);
    let path = format!("$.\"{}\"", s(field).replace('"', "\"\""));
    let bound: rusqlite::types::Value = match kind {
        0 => value.into(),
        1 => f64::from_bits(value as u64).into(),
        2 => (value != 0).into(),
        _ => s(value).to_string().into(),
    };
    let rows: Vec<String> = with_db(|c| {
        ensure_table(c, name)?;
        let sql = format!("SELECT data FROM \"{name}\" WHERE json_extract(data, ?1) = ?2 ORDER BY id");
        let mut st = c.prepare(&sql)?;
        let rows = st.query_map(rusqlite::params![path, bound], |r| r.get::<_, String>(0))?;
        rows.collect()
    });
    let heap = i64::from(heap(&ds.main, &ds));
    new_arr(heap, rows.iter().map(|d| decode_row(name, d, &ds)).collect())
}

/// A value of type `t` from JSON written by `encode` (`None` when it does not fit). A union
/// takes its first variant that fits.
pub(crate) fn decode(v: &serde_json::Value, t: &D, ds: &Descs) -> Option<V> {
    decode_in(v, t, ds, false)
}

/// The two variants of an `Option`: `{kind}` and `{kind, value}` (the value's description).
pub(crate) fn option_value<'a>(vs: &'a [D], ds: &'a Descs) -> Option<&'a D> {
    if vs.len() != 2 {
        return None;
    }
    let one = |a: &'a D, b: &'a D| match (deref(a, ds), deref(b, ds)) {
        (D::Rec(a, _), D::Rec(b, _)) if a.len() == 1 && a[0].0 == "kind" && b.len() == 2 => {
            (b[0].0 == "kind" && b[1].0 == "value").then_some(&b[1].1)
        }
        _ => None,
    };
    one(&vs[0], &vs[1]).or_else(|| one(&vs[1], &vs[0]))
}

/// `lenient` (arguments of a function entry, and `json.decode`): a missing record field is
/// `null`, extra fields are ignored, a decimal may be a number, and an `Option` is `null`
/// (none) or the value itself (some) as well as `{kind, value}`.
pub(crate) fn decode_in(v: &serde_json::Value, t: &D, ds: &Descs, lenient: bool) -> Option<V> {
    decode_at(v, t, ds, lenient, &mut "$".to_string()).ok()
}

/// What a JSON value is, for an error message.
pub(crate) fn json_kind(v: &serde_json::Value) -> &'static str {
    match v {
        serde_json::Value::Null => "null",
        serde_json::Value::Bool(_) => "a boolean",
        serde_json::Value::Number(_) => "a number",
        serde_json::Value::String(_) => "a string",
        serde_json::Value::Array(_) => "an array",
        serde_json::Value::Object(_) => "an object",
    }
}

/// `path` + `.name` (or `["name"]` when the name is not an identifier).
pub(crate) fn path_key(path: &str, name: &str) -> String {
    let ident = name.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_' || c == '$')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$');
    if ident {
        format!("{path}.{name}")
    } else {
        format!("{path}[{}]", serde_json::Value::from(name))
    }
}

/// The literal texts of a description made only of string literals.
pub(crate) fn literals<'a>(t: &'a D, ds: &'a Descs, out: &mut Vec<&'a str>) -> bool {
    match deref(t, ds) {
        D::Lit(x) => {
            out.push(x);
            true
        }
        D::Union(vs) => vs.iter().all(|x| literals(x, ds, out)),
        _ => false,
    }
}

/// The literal fields of a record description: `kind: "rect"` → `("kind", "rect")`.
pub(crate) fn lit_fields<'a>(t: &'a D, ds: &'a Descs) -> Vec<(&'a str, &'a str)> {
    match deref(t, ds) {
        D::Rec(fs, _) => fs
            .iter()
            .filter_map(|(n, ft)| match deref(ft, ds) {
                D::Lit(want) => Some((n.as_str(), want.as_str())),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// [`decode_in`] that says where and why a value does not fit: `$.items[2].title: expected a
/// string, got a number`.
pub(crate) fn decode_at(
    v: &serde_json::Value,
    t: &D,
    ds: &Descs,
    lenient: bool,
    path: &mut String,
) -> Result<V, String> {
    let drop_all = |xs: &[V], heap: bool| {
        if heap {
            xs.iter().for_each(|x| marmot_drop(*x));
        }
    };
    let here = path.clone();
    let expected = |what: &str| match v {
        // A wrong string is shown, a wrong kind of value is named.
        serde_json::Value::String(_) if what.starts_with(['"', 'o']) => format!("{here}: expected {what}, got {v}"),
        _ => format!("{here}: expected {what}, got {}", json_kind(v)),
    };
    match deref(t, ds) {
        // an integer TS reads exactly: written as an integer, or (like `3.0`) below 2^53, where
        // reading it as a double cannot have rounded it
        D::Int => match (v.as_i64(), v.as_u64(), v.as_f64()) {
            (Some(n), _, _) if exact_int(n) => Ok(n),
            (Some(_), _, _) | (None, Some(_), _) => Err(format!(
                "{here}: expected an integer TS reads exactly, got {v} (TS rounds it to {})",
                js_num(v.as_f64().unwrap_or(0.0))
            )),
            (None, None, Some(x)) if x.fract() == 0.0 && x.abs() < 9_007_199_254_740_992.0 => Ok(x as i64),
            _ => Err(expected("an integer")),
        },
        D::Float => v.as_f64().map(|x| x.to_bits() as i64).ok_or_else(|| expected("a number")),
        D::Bool => v.as_bool().map(i64::from).ok_or_else(|| expected("a boolean")),
        D::Str => v.as_str().map(|x| new_str(x.to_string())).ok_or_else(|| expected("a string")),
        D::Lit(want) => match v.as_str() {
            Some(x) if x == want => Ok(new_str(x.to_string())),
            _ => Err(expected(&serde_json::Value::from(want.as_str()).to_string())),
        },
        D::Dec => match v {
            serde_json::Value::Number(n) if lenient => parse_dec(&n.to_string()).map(|(u, sc)| new_dec(u, sc)),
            _ => v.as_str().and_then(parse_dec).map(|(u, sc)| new_dec(u, sc)),
        }
        .ok_or_else(|| expected("a decimal")),
        D::Arr(e) => {
            let xs = v.as_array().ok_or_else(|| expected("an array"))?;
            let h = heap(e, ds);
            let mut out = Vec::new();
            for (i, x) in xs.iter().enumerate() {
                match decode_at(x, e, ds, lenient, &mut format!("{path}[{i}]")) {
                    Ok(y) => out.push(y),
                    Err(m) => {
                        drop_all(&out, h);
                        return Err(m);
                    }
                }
            }
            Ok(new_arr(i64::from(h), out))
        }
        D::Map(k, vt) => {
            let o = v.as_object().ok_or_else(|| expected("an object"))?;
            let skeys = !matches!(deref(k, ds), D::Int);
            let m = marmot_map_new(i64::from(skeys), i64::from(heap(vt, ds)));
            for (key, x) in o {
                let at = path_key(path, key);
                let kv = if skeys {
                    decode_at(&serde_json::Value::from(key.as_str()), k, ds, lenient, &mut at.clone())
                        .map_err(|_| format!("{at}: the key is not one of the allowed keys"))
                } else {
                    key.parse::<i64>().map_err(|_| format!("{at}: the key is not an integer"))
                };
                let val = kv.and_then(|kv| match decode_at(x, vt, ds, lenient, &mut at.clone()) {
                    Ok(y) => Ok((kv, y)),
                    Err(m) => {
                        drop_all(&[kv], skeys);
                        Err(m)
                    }
                });
                match val {
                    Ok((kv, y)) => map_insert(m, kv, y),
                    Err(e) => {
                        marmot_drop(m);
                        return Err(e);
                    }
                }
            }
            Ok(m)
        }
        D::Rec(fs, sh) => {
            let o = v.as_object().ok_or_else(|| expected("an object"))?;
            if !lenient {
                if let Some(extra) = o.keys().find(|k| !fs.iter().any(|(n, _)| n == *k)) {
                    return Err(format!("{}: unknown field", path_key(path, extra)));
                }
            }
            let mut vals: Vec<(V, bool)> = Vec::new();
            for (n, ft) in fs {
                let mut at = path_key(path, n);
                let y = match o.get(n) {
                    Some(x) => decode_at(x, ft, ds, lenient, &mut at),
                    None => {
                        let fallback = if lenient {
                            decode_at(&serde_json::Value::Null, ft, ds, lenient, &mut at).ok()
                        } else {
                            None
                        };
                        fallback.ok_or_else(|| format!("{at}: missing field"))
                    }
                };
                match y {
                    Ok(y) => vals.push((y, heap(ft, ds))),
                    Err(m) => {
                        vals.iter().for_each(|(x, h)| drop_all(&[*x], *h));
                        return Err(m);
                    }
                }
            }
            let heap: Vec<bool> = vals.iter().map(|(_, h)| *h).collect();
            let p = alloc_rec(&heap, *sh);
            for (i, (x, _)) in vals.iter().enumerate() {
                set_field(p, i, *x);
            }
            Ok(p)
        }
        D::Opt(e) => {
            // `{ kind: "none" }` / `{ kind: "some", value }`; lenient: `null` and the bare value too
            let tagged = v.as_object().and_then(|o| match (o.get("kind").and_then(|k| k.as_str()), o.len()) {
                (Some("none"), 1) => Some(None),
                (Some("some"), 2) => o.get("value").map(Some),
                _ => None,
            });
            let inner = match tagged {
                Some(inner) => inner,
                None if lenient && v.is_null() => None,
                None if lenient => Some(v),
                None => return Err(expected("an object with kind \"some\" or \"none\"")),
            };
            match inner {
                None => Ok(none_addr()),
                Some(x) => decode_at(x, e, ds, lenient, path),
            }
        }
        D::Union(vs) => {
            if lenient {
                if let Some(e) = option_value(vs, ds) {
                    let tagged = v.as_object().and_then(|o| match (o.get("kind").and_then(|k| k.as_str()), o.len()) {
                        (Some("none"), 1) => Some(None),
                        (Some("some"), 2) => o.get("value").map(Some),
                        _ => None,
                    });
                    let inner = match tagged {
                        Some(inner) => inner,
                        None if v.is_null() => None,
                        None => Some(v),
                    };
                    return match inner {
                        None => Ok(none()),
                        Some(x) => decode_at(x, e, ds, true, path).map(|y| some_rec(y, heap(e, ds))),
                    };
                }
            }
            let mut errs = Vec::new();
            for x in vs {
                match decode_at(v, x, ds, lenient, path) {
                    Ok(y) => return Ok(y),
                    Err(m) => errs.push(m),
                }
            }
            let mut lits = Vec::new();
            if literals(t, ds, &mut lits) {
                let names: Vec<String> = lits.iter().map(|x| serde_json::Value::from(*x).to_string()).collect();
                return Err(expected(&format!("one of {}", names.join(", "))));
            }
            // A record variant whose literal fields (`kind: "rect"`) all agree with the object
            // is the one meant: its error names the problem.
            let tags = |x| lit_fields(x, ds);
            let o = v.as_object();
            let agree: Vec<usize> = (0..vs.len())
                .filter(|&i| {
                    let ts = tags(&vs[i]);
                    !ts.is_empty()
                        && ts.iter().all(|(n, want)| o.and_then(|o| o.get(*n)).and_then(|y| y.as_str()) == Some(*want))
                })
                .collect();
            if let [i] = agree[..] {
                return Err(errs.swap_remove(i));
            }
            // No variant agrees: name the tag field all of them share.
            let first = tags(&vs[0]);
            for (n, _) in &first {
                let mut wants = Vec::new();
                for x in vs {
                    match tags(x).iter().find(|(m, _)| m == n) {
                        Some((_, w)) => wants.push(serde_json::Value::from(*w).to_string()),
                        None => wants.clear(),
                    }
                    if wants.is_empty() {
                        break;
                    }
                }
                if wants.len() == vs.len() {
                    let got = o.and_then(|o| o.get(*n)).map_or("nothing".to_string(), |y| match y {
                        serde_json::Value::String(_) => y.to_string(),
                        _ => json_kind(y).to_string(),
                    });
                    return Err(format!("{}: expected one of {}, got {got}", path_key(path, n), wants.join(", ")));
                }
            }
            Err(format!("{path}: matches none of the allowed forms"))
        }
        D::Ref(_) => Err(format!("{path}: unreadable type")),
    }
}

/// `json.decode(text)`: `ok(value)` when the JSON text fits the description, else `err` naming
/// the place (`$.title: expected a string, got a number`).
#[no_mangle]
pub extern "C" fn marmot_json_decode(text: V, ptr: V, len: i64) -> V {
    let ds = descs(ptr, len);
    if let Some(x) = decode_fast(s(text), &ds.main, &ds, true) {
        return ok(x, heap(&ds.main, &ds));
    }
    match serde_json::from_str::<serde_json::Value>(s(text)) {
        Err(_) => err(new_str("invalid JSON".into()), true),
        Ok(v) => match decode_at(&v, &ds.main, &ds, true, &mut "$".to_string()) {
            Ok(x) => ok(x, heap(&ds.main, &ds)),
            Err(m) => err(new_str(m), true),
        },
    }
}
