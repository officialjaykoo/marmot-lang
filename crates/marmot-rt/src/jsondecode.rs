use super::*;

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
        D::Json => Ok(from_serde(v.clone())),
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
        Err(_) => json_error(s(text)),
        Ok(v) => match decode_at(&v, &ds.main, &ds, true, &mut "$".to_string()) {
            Ok(x) => ok(x, heap(&ds.main, &ds)),
            Err(m) => err(new_str(m), true),
        },
    }
}
