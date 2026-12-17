use super::*;

// ---------- more of `json.*`: pretty text, straight into a writer, typed accessors ----------

fn newline(out: &mut String, depth: usize) {
    out.push('\n');
    for _ in 0..depth {
        out.push_str("  ");
    }
}

/// `JSON.stringify(j, null, 2)`: two spaces per level, `[]` and `{}` for empty ones, `": "`
/// after a key (what serde_json's `to_string_pretty` writes too).
pub(crate) fn pretty(j: V, out: &mut String, depth: usize) {
    match j_kind(j) {
        "array" => {
            let xs = &arr(field(j, 0)).v;
            if xs.is_empty() {
                out.push_str("[]");
                return;
            }
            out.push('[');
            for (i, x) in xs.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                newline(out, depth + 1);
                pretty(*x, out, depth + 1);
            }
            newline(out, depth);
            out.push(']');
        }
        "object" => {
            let m = map(field(j, 0));
            if m.keys.is_empty() {
                out.push_str("{}");
                return;
            }
            out.push('{');
            for (n, i) in object_order(m).into_iter().enumerate() {
                if n > 0 {
                    out.push(',');
                }
                newline(out, depth + 1);
                quote_json(s(m.keys[i]), out);
                out.push_str(": ");
                pretty(m.vals[i], out, depth + 1);
            }
            newline(out, depth);
            out.push('}');
        }
        _ => stringify(j, out),
    }
}

/// `json.toStringPretty(j)`.
#[no_mangle]
pub extern "C" fn marmot_json_stringify_pretty(j: V) -> V {
    let mut out = String::new();
    pretty(j, &mut out, 0);
    new_str(out)
}

/// The JSON text `json.toString(json.encode(v))` gives, written from the value itself with no
/// `Json` tree in between (record fields in name order, Map entries with array-index keys first,
/// `Option` as `{"kind":"none"}` / `{"kind":"some","value":…}`).
pub(crate) fn write_value(v: V, t: &D, ds: &Descs, out: &mut String) {
    match deref(t, ds) {
        D::Int => push_int(v, out),
        D::Float => push_float(f64::from_bits(v as u64), out),
        D::Bool => out.push_str(if v != 0 { "true" } else { "false" }),
        D::Str | D::Lit(_) => quote_json(s(v), out),
        D::Dec => quote_json(&dec_text(v), out),
        D::Json => stringify(v, out),
        D::Arr(e) => {
            out.push('[');
            for (i, x) in arr(v).v.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_value(*x, e, ds, out);
            }
            out.push(']');
        }
        D::Map(_, vt) => {
            let o = map(v);
            let keys: Vec<String> = o.keys.iter().map(|k| key_text(o, *k)).collect();
            let (mut a, b): (Vec<usize>, Vec<usize>) = (0..keys.len()).partition(|i| array_index(&keys[*i]).is_some());
            a.sort_by_key(|i| array_index(&keys[*i]));
            out.push('{');
            for (n, i) in a.into_iter().chain(b).enumerate() {
                if n > 0 {
                    out.push(',');
                }
                quote_json(&keys[i], out);
                out.push(':');
                write_value(o.vals[i], vt, ds, out);
            }
            out.push('}');
        }
        D::Rec(fs, _) => {
            // JS order: names that are array indices (tuple fields) first, ascending
            let (mut a, b): (Vec<usize>, Vec<usize>) = (0..fs.len()).partition(|i| array_index(&fs[*i].0).is_some());
            a.sort_by_key(|i| array_index(&fs[*i].0));
            out.push('{');
            for (n, i) in a.into_iter().chain(b).enumerate() {
                if n > 0 {
                    out.push(',');
                }
                quote_json(&fs[i].0, out);
                out.push(':');
                write_value(field(v, i), &fs[i].1, ds, out);
            }
            out.push('}');
        }
        D::Opt(x) => {
            if v == none_addr() {
                out.push_str("{\"kind\":\"none\"}");
            } else {
                out.push_str("{\"kind\":\"some\",\"value\":");
                write_value(v, x, ds, out);
                out.push('}');
            }
        }
        D::Union(vs) => write_value(v, variant(vs, v, ds), ds, out),
        D::Ref(_) => panic_msg("cannot convert to JSON"),
    }
}

thread_local! {
    /// The text of the value being written to a writer: one buffer reused by every call.
    static SCRATCH: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

/// `json.toWriter(w, value)`: writes the JSON of `value` into the buffer of `w`; the number of
/// bytes. Borrows both.
#[no_mangle]
pub extern "C" fn marmot_json_to_writer(w: V, v: V, ptr: V, len: i64) -> i64 {
    let ds = descs(ptr, len);
    SCRATCH.with(|c| {
        let mut text = c.borrow_mut();
        text.clear();
        write_value(v, &ds.main, &ds, &mut text);
        let n = writer_append(w, |buf| buf.extend_from_slice(text.as_bytes()));
        if text.capacity() > (1 << 20) {
            *text = String::new();
        }
        n
    })
}

// ---------- accessors (`serde_json::Value::as_str` …) ----------

/// `json.asStr(j)`: the text of a string value.
#[no_mangle]
pub extern "C" fn marmot_json_as_str(j: V) -> V {
    if j_kind(j) == "string" {
        some(dup_if(true, field(j, 1)), true)
    } else {
        none_h()
    }
}

/// `json.asF64(j)`: the number of a number value.
#[no_mangle]
pub extern "C" fn marmot_json_as_f64(j: V) -> V {
    if j_kind(j) == "number" {
        some(field(j, 1), false)
    } else {
        none_of(false)
    }
}

/// `json.asBool(j)`.
#[no_mangle]
pub extern "C" fn marmot_json_as_bool(j: V) -> V {
    if j_kind(j) == "bool" {
        some(field(j, 1), false)
    } else {
        none_of(false)
    }
}

/// `json.asArray(j)`: the items of an array value.
#[no_mangle]
pub extern "C" fn marmot_json_as_array(j: V) -> V {
    if j_kind(j) == "array" {
        some(dup_if(true, field(j, 0)), true)
    } else {
        none_h()
    }
}

/// `json.asObject(j)`: the entries of an object value as a Map (insertion order).
#[no_mangle]
pub extern "C" fn marmot_json_as_object(j: V) -> V {
    if j_kind(j) == "object" {
        some(dup_if(true, field(j, 0)), true)
    } else {
        none_h()
    }
}

/// `json.isNull(j)`.
#[no_mangle]
pub extern "C" fn marmot_json_is_null(j: V) -> i64 {
    i64::from(j_kind(j) == "null")
}
