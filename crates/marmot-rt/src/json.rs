use super::*;

// ---------- type descriptions (equals, json.encode) ----------
// i int, b boolean, f float, s string, l<len>:<text> string literal (json.decode only), d decimal, aT array, mKV Map,
// r<n>: then n × <len>:<name>T record (sorted), u<n>: then n variants, nT Option of a heap value T in the
// nullable layout (the value itself, or the one `marmot_none_rec`), R<k>: named type k.
// The whole description is `T` followed by `|T` for each named type.

#[derive(Clone)]
pub(crate) enum D {
    Int,
    Bool,
    Float,
    Str,
    /// A string literal type (only in `json.decode` descriptions).
    Lit(String),
    Dec,
    /// A `Json` value: already JSON, written as it is.
    Json,
    Arr(Box<D>),
    Map(Box<D>, Box<D>),
    Rec(Vec<(String, D)>, i64),
    Union(Vec<D>),
    /// An `Option` of a heap value in the nullable layout.
    Opt(Box<D>),
    Ref(usize),
}

pub(crate) struct Descs {
    pub(crate) main: D,
    pub(crate) defs: Vec<D>,
}

pub(crate) fn parse_num(b: &[u8], i: &mut usize) -> usize {
    let mut n = 0;
    while *i < b.len() && b[*i].is_ascii_digit() {
        n = n * 10 + usize::from(b[*i] - b'0');
        *i += 1;
    }
    *i += 1; // ':'
    n
}

pub(crate) fn parse_d(b: &[u8], i: &mut usize) -> D {
    let c = b[*i];
    *i += 1;
    match c {
        b'i' => D::Int,
        b'b' => D::Bool,
        b'f' => D::Float,
        b's' => D::Str,
        b'd' => D::Dec,
        b'J' => D::Json,
        b'l' => {
            let len = parse_num(b, i);
            let x = String::from_utf8_lossy(&b[*i..*i + len]).into_owned();
            *i += len;
            D::Lit(x)
        }
        b'a' => D::Arr(Box::new(parse_d(b, i))),
        b'm' => {
            let k = parse_d(b, i);
            D::Map(Box::new(k), Box::new(parse_d(b, i)))
        }
        b'r' => {
            let n = parse_num(b, i);
            let mut fs = Vec::new();
            for _ in 0..n {
                let len = parse_num(b, i);
                let name = String::from_utf8_lossy(&b[*i..*i + len]).into_owned();
                *i += len;
                fs.push((name, parse_d(b, i)));
            }
            let names: Vec<&str> = fs.iter().map(|f| f.0.as_str()).collect();
            let sh = shape(&names);
            D::Rec(fs, sh)
        }
        b'n' => D::Opt(Box::new(parse_d(b, i))),
        b'u' => {
            let n = parse_num(b, i);
            D::Union((0..n).map(|_| parse_d(b, i)).collect())
        }
        _ => D::Ref(parse_num(b, i)),
    }
}

thread_local! {
    pub(crate) static DESCS: std::cell::RefCell<HashMap<V, std::rc::Rc<Descs>>> = std::cell::RefCell::new(HashMap::default());
}

pub(crate) fn descs(ptr: V, len: i64) -> std::rc::Rc<Descs> {
    DESCS.with(|c| {
        c.borrow_mut()
            .entry(ptr)
            .or_insert_with(|| {
                let b = bytes(ptr, len).as_bytes();
                let mut i = 0;
                let main = parse_d(b, &mut i);
                let mut defs = Vec::new();
                while i < b.len() {
                    i += 1; // '|'
                    defs.push(parse_d(b, &mut i));
                }
                std::rc::Rc::new(Descs { main, defs })
            })
            .clone()
    })
}

pub(crate) fn deref<'a>(t: &'a D, ds: &'a Descs) -> &'a D {
    match t {
        D::Ref(k) => deref(&ds.defs[*k], ds),
        _ => t,
    }
}

/// The variant of a union that a value is.
pub(crate) fn variant<'a>(vs: &'a [D], v: V, ds: &'a Descs) -> &'a D {
    for x in vs {
        match deref(x, ds) {
            D::Rec(_, sh) if tag(v) == T_REC && rec_shape(v) == *sh => return x,
            D::Str | D::Lit(_) if tag(v) == T_STR => return x,
            _ => {}
        }
    }
    panic_msg("value matches no union variant")
}

pub(crate) fn heap(t: &D, ds: &Descs) -> bool {
    !matches!(deref(t, ds), D::Int | D::Bool | D::Float)
}

pub(crate) fn eq(a: V, b: V, t: &D, ds: &Descs) -> bool {
    match deref(t, ds) {
        D::Int | D::Bool => a == b,
        D::Float => f64::from_bits(a as u64) == f64::from_bits(b as u64),
        D::Str | D::Lit(_) => s(a) == s(b),
        D::Dec => marmot_dec_cmp(a, b) == 0,
        D::Json => json_eq(a, b),
        D::Arr(e) => {
            let (x, y) = (&arr(a).v, &arr(b).v);
            x.len() == y.len() && x.iter().zip(y.iter()).all(|(p, q)| eq(*p, *q, e, ds))
        }
        D::Map(_, vt) => {
            let (x, y) = (map(a), map(b));
            x.keys.len() == y.keys.len()
                && (0..x.keys.len()).all(|i| match map_find(y, x.keys[i]) {
                    Some(j) => eq(x.vals[i], y.vals[j], vt, ds),
                    None => false,
                })
        }
        D::Rec(fs, _) => fs.iter().enumerate().all(|(i, (_, ft))| eq(field(a, i), field(b, i), ft, ds)),
        D::Opt(x) => {
            let (na, nb) = (a == none_addr(), b == none_addr());
            na == nb && (na || eq(a, b, x, ds))
        }
        D::Union(vs) => {
            if tag(a) != tag(b) || (tag(a) == T_REC && rec_shape(a) != rec_shape(b)) {
                return false;
            }
            eq(a, b, variant(vs, a, ds), ds)
        }
        D::Ref(_) => false,
    }
}

/// Structural equality of two `Json` values (object entries compared by key, numbers as doubles).
pub(crate) fn json_eq(a: V, b: V) -> bool {
    let k = j_kind(a);
    if k != j_kind(b) {
        return false;
    }
    match k {
        "null" => true,
        "bool" => field(a, 1) == field(b, 1),
        "number" => f64::from_bits(field(a, 1) as u64) == f64::from_bits(field(b, 1) as u64),
        "string" => s(field(a, 1)) == s(field(b, 1)),
        "array" => {
            let (x, y) = (&arr(field(a, 0)).v, &arr(field(b, 0)).v);
            x.len() == y.len() && x.iter().zip(y.iter()).all(|(p, q)| json_eq(*p, *q))
        }
        _ => {
            let (x, y) = (map(field(a, 0)), map(field(b, 0)));
            x.keys.len() == y.keys.len()
                && (0..x.keys.len()).all(|i| match map_find(y, x.keys[i]) {
                    Some(j) => json_eq(x.vals[i], y.vals[j]),
                    None => false,
                })
        }
    }
}

#[no_mangle]
pub extern "C" fn marmot_equals(a: V, b: V, ptr: V, len: i64) -> i64 {
    let ds = descs(ptr, len);
    i64::from(eq(a, b, &ds.main, &ds))
}

// ---------- JSON ----------
// Json = {kind:"null"} | {kind:"bool",value} | {kind:"number",value} | {kind:"string",value}
//      | {items,kind:"array"} | {fields,kind:"object"}

pub(crate) fn j_null() -> V {
    record(&[("kind", lit("null"), true)])
}
pub(crate) fn j_bool(b: bool) -> V {
    record(&[("kind", lit("bool"), true), ("value", i64::from(b), false)])
}
pub(crate) fn j_num(x: f64) -> V {
    record(&[("kind", lit("number"), true), ("value", x.to_bits() as i64, false)])
}
pub(crate) fn j_str(x: V) -> V {
    record(&[("kind", lit("string"), true), ("value", x, true)])
}
pub(crate) fn j_arr(items: Vec<V>) -> V {
    record(&[("items", new_arr(1, items), true), ("kind", lit("array"), true)])
}
/// An object from (key, Json) pairs in JS property order: array-index keys ascending first.
pub(crate) fn j_obj(pairs: Vec<(String, V)>) -> V {
    let m = marmot_map_new(1, 1);
    for (k, v) in js_order(pairs) {
        map_insert(m, new_str(k), v);
    }
    record(&[("fields", m, true), ("kind", lit("object"), true)])
}

pub(crate) fn array_index(k: &str) -> Option<u32> {
    let n: u32 = k.parse().ok()?;
    (n.to_string() == k && n != u32::MAX).then_some(n)
}

/// JS own-property order; a repeated key keeps its first position and its last value.
pub(crate) fn js_order(pairs: Vec<(String, V)>) -> Vec<(String, V)> {
    let mut out: Vec<(String, V)> = Vec::new();
    for (k, v) in pairs {
        if let Some(slot) = out.iter_mut().find(|p| p.0 == k) {
            marmot_drop(std::mem::replace(&mut slot.1, v));
        } else {
            out.push((k, v));
        }
    }
    let (mut idx, rest): (Vec<_>, Vec<_>) = out.into_iter().partition(|p| array_index(&p.0).is_some());
    idx.sort_by_key(|p| array_index(&p.0));
    idx.extend(rest);
    idx
}

pub(crate) fn encode(v: V, t: &D, ds: &Descs) -> V {
    match deref(t, ds) {
        D::Int => j_num(v as f64),
        D::Float => j_num(f64::from_bits(v as u64)),
        D::Bool => j_bool(v != 0),
        D::Str | D::Lit(_) => {
            marmot_dup(v);
            j_str(v)
        }
        D::Dec => j_str(new_str(dec_text(v))),
        D::Json => {
            marmot_dup(v);
            v
        }
        D::Arr(e) => j_arr(arr(v).v.iter().map(|x| encode(*x, e, ds)).collect()),
        D::Map(_, vt) => {
            let o = map(v);
            let pairs = (0..o.keys.len()).map(|i| (key_text(o, o.keys[i]), encode(o.vals[i], vt, ds))).collect();
            j_obj(pairs)
        }
        D::Rec(fs, _) => {
            j_obj(fs.iter().enumerate().map(|(i, (n, ft))| (n.clone(), encode(field(v, i), ft, ds))).collect())
        }
        D::Opt(x) => {
            // the same JSON as the record form: `{ kind: "none" }` / `{ kind: "some", value }`
            if v == none_addr() {
                j_obj(vec![("kind".to_string(), j_str(lit("none")))])
            } else {
                j_obj(vec![("kind".to_string(), j_str(lit("some"))), ("value".to_string(), encode(v, x, ds))])
            }
        }
        D::Union(vs) => encode(v, variant(vs, v, ds), ds),
        D::Ref(_) => panic_msg("cannot convert to JSON"),
    }
}

#[no_mangle]
pub extern "C" fn marmot_json_encode(v: V, ptr: V, len: i64) -> V {
    let ds = descs(ptr, len);
    encode(v, &ds.main, &ds)
}

pub(crate) fn j_kind(j: V) -> &'static str {
    // `kind` is field 0 except for array/object, whose field 0 is the items array or fields map.
    let k = if tag(field(j, 0)) == T_STR { field(j, 0) } else { field(j, 1) };
    match s(k) {
        "null" => "null",
        "bool" => "bool",
        "number" => "number",
        "string" => "string",
        "array" => "array",
        _ => "object",
    }
}

/// `JSON.stringify` of a string, written straight into `out` (runs with nothing to escape are
/// copied whole). Escapes `"`, `\\`, and the control characters below 0x20 (`\b \t \n \f \r` short,
/// the rest as `\u00xx`), as ECMAScript and serde_json do.
pub(crate) fn quote_json(x: &str, out: &mut String) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    out.reserve(x.len() + 2);
    out.push('"');
    let b = x.as_bytes();
    let mut start = 0;
    for (i, &c) in b.iter().enumerate() {
        if c >= 0x20 && c != b'"' && c != b'\\' {
            continue;
        }
        out.push_str(&x[start..i]);
        start = i + 1;
        match c {
            b'"' => out.push_str("\\\""),
            b'\\' => out.push_str("\\\\"),
            b'\n' => out.push_str("\\n"),
            b'\r' => out.push_str("\\r"),
            b'\t' => out.push_str("\\t"),
            0x08 => out.push_str("\\b"),
            0x0c => out.push_str("\\f"),
            _ => {
                out.push_str("\\u00");
                out.push(HEX[usize::from(c >> 4)] as char);
                out.push(HEX[usize::from(c & 15)] as char);
            }
        }
    }
    out.push_str(&x[start..]);
    out.push('"');
}

/// A finite number as `JSON.stringify` writes it (`null` when not finite), with no allocation.
pub(crate) fn push_float(x: f64, out: &mut String) {
    if !x.is_finite() {
        out.push_str("null");
    } else if x == 0.0 {
        out.push('0');
    } else {
        out.push_str(ryu_js::Buffer::new().format_finite(x));
    }
}

/// An `int` as it is printed: all digits within ±2^53, else as the double it rounds to.
pub(crate) fn push_int(n: i64, out: &mut String) {
    if (-(1i64 << 53)..=(1i64 << 53)).contains(&n) {
        out.push_str(itoa::Buffer::new().format(n));
    } else {
        out.push_str(&js_num(n as f64));
    }
}

/// The slots of a Json object's entries in the order JS writes them: array-index keys
/// ascending, then the rest in insertion order.
pub(crate) fn object_order(m: &MapObj) -> Vec<usize> {
    let idx: Vec<usize> = (0..m.keys.len()).collect();
    let (mut a, b): (Vec<usize>, Vec<usize>) = idx.into_iter().partition(|i| array_index(s(m.keys[*i])).is_some());
    a.sort_by_key(|i| array_index(s(m.keys[*i])));
    a.extend(b);
    a
}

pub(crate) fn stringify(j: V, out: &mut String) {
    match j_kind(j) {
        "null" => out.push_str("null"),
        "bool" => out.push_str(if field(j, 1) != 0 { "true" } else { "false" }),
        "number" => {
            let x = f64::from_bits(field(j, 1) as u64);
            push_float(x, out);
        }
        "string" => quote_json(s(field(j, 1)), out),
        "array" => {
            out.push('[');
            for (i, x) in arr(field(j, 0)).v.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                stringify(*x, out);
            }
            out.push(']');
        }
        _ => {
            let m = map(field(j, 0));
            out.push('{');
            for (n, i) in object_order(m).into_iter().enumerate() {
                if n > 0 {
                    out.push(',');
                }
                quote_json(s(m.keys[i]), out);
                out.push(':');
                stringify(m.vals[i], out);
            }
            out.push('}');
        }
    }
}

#[no_mangle]
pub extern "C" fn marmot_json_stringify(j: V) -> V {
    let mut out = String::new();
    stringify(j, &mut out);
    new_str(out)
}

/// A Json value from a parsed `serde_json` value (object keys in JS property order).
pub(crate) fn from_serde(v: serde_json::Value) -> V {
    match v {
        serde_json::Value::Null => j_null(),
        serde_json::Value::Bool(b) => j_bool(b),
        serde_json::Value::Number(n) => j_num(n.as_f64().unwrap_or(f64::NAN)),
        serde_json::Value::String(x) => j_str(new_str(x)),
        serde_json::Value::Array(xs) => j_arr(xs.into_iter().map(from_serde).collect()),
        serde_json::Value::Object(o) => j_obj(o.into_iter().map(|(k, v)| (k, from_serde(v))).collect()),
    }
}

/// The message of a JSON text that did not parse: the fixed `invalid JSON`, except for a \uD800-style
/// escape that is not half of a pair (TS reads it into a string with a lone surrogate, which a
/// marmot string cannot hold: an error that says so, never a U+FFFD).
pub(crate) fn json_error(text: &str) -> V {
    err(new_str(lone_escape(text).map_or_else(|| "invalid JSON".to_string(), |(at, u)| {
        format!("invalid JSON: the escape \\u{u:04X} at byte {at} is a lone UTF-16 surrogate (TS accepts it, a marmot string cannot hold one)")
    })), true)
}

/// The byte offset and value of the first `\uXXXX` escape in `text` that is a surrogate without its
/// partner (only looked for after the parse failed).
fn lone_escape(text: &str) -> Option<(usize, u16)> {
    let b = text.as_bytes();
    let hex = |i: usize| -> Option<u16> {
        let h = std::str::from_utf8(b.get(i + 2..i + 6)?).ok()?;
        if b.get(i) != Some(&b'\\') || b.get(i + 1) != Some(&b'u') {
            return None;
        }
        u16::from_str_radix(h, 16).ok()
    };
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'\\' {
            i += 1;
            continue;
        }
        match hex(i) {
            Some(u) if (0xD800..0xDC00).contains(&u) => match hex(i + 6) {
                Some(l) if (0xDC00..0xE000).contains(&l) => i += 12,
                _ => return Some((i, u)),
            },
            Some(u) if (0xDC00..0xE000).contains(&u) => return Some((i, u)),
            Some(_) => i += 6,
            None => i += 2,
        }
    }
    None
}

/// `JSON.parse`; any failure is the fixed message `invalid JSON` (see `json_error`).
#[no_mangle]
pub extern "C" fn marmot_json_parse(a: V) -> V {
    match serde_json::from_str::<serde_json::Value>(s(a)) {
        Ok(v) => ok(from_serde(v), true),
        Err(_) => json_error(s(a)),
    }
}

#[no_mangle]
pub extern "C" fn marmot_json_get(j: V, key: V) -> V {
    if j_kind(j) == "object" {
        marmot_map_get(field(j, 0), key)
    } else {
        none_h()
    }
}
