use super::*;

// `JSON.stringify(value, null, space)` exactly as ECMAScript does it, from a description the
// compiler writes (the key order of each object literal is in it; records carry none):
// i int, f float, b boolean, s string, d decimal (as a string), j a `Json` value,
// aT array, t<n>: tuple (array), oT `T | undefined`, nT `T | null`,
// r<n>: then n × <len>:<name>T an object (fields in the order to write them), u<n>: then n
// variants (records), T<n>: tuple fields as `r`.

#[derive(Clone)]
pub(crate) enum J {
    Int,
    Float,
    Bool,
    Str,
    Dec,
    Json,
    Arr(Box<J>),
    /// (layout position in the record, type) in index order.
    Tuple(Vec<(usize, J)>),
    Opt(Box<J>),
    Null(Box<J>),
    /// (key, layout position, type) in the order to write.
    Rec(Vec<(String, usize, J)>),
    Union(Vec<(i64, J)>),
}

fn num(b: &[u8], i: &mut usize) -> usize {
    let mut n = 0;
    while *i < b.len() && b[*i].is_ascii_digit() {
        n = n * 10 + usize::from(b[*i] - b'0');
        *i += 1;
    }
    *i += 1; // ':'
    n
}

fn fields(b: &[u8], i: &mut usize) -> Vec<(String, J)> {
    let n = num(b, i);
    let mut fs = Vec::new();
    for _ in 0..n {
        let len = num(b, i);
        let name = String::from_utf8_lossy(&b[*i..*i + len]).into_owned();
        *i += len;
        fs.push((name, parse(b, i)));
    }
    fs
}

/// Each name's position among all of them in sorted order: the layout of a record.
fn ranks(fs: &[(String, J)]) -> Vec<usize> {
    let mut names: Vec<&str> = fs.iter().map(|f| f.0.as_str()).collect();
    names.sort_unstable();
    fs.iter().map(|f| names.iter().position(|n| *n == f.0).unwrap_or(0)).collect()
}

fn parse(b: &[u8], i: &mut usize) -> J {
    let c = b[*i];
    *i += 1;
    match c {
        b'i' => J::Int,
        b'f' => J::Float,
        b'b' => J::Bool,
        b's' => J::Str,
        b'd' => J::Dec,
        b'j' => J::Json,
        b'a' => J::Arr(Box::new(parse(b, i))),
        b'o' => J::Opt(Box::new(parse(b, i))),
        b'n' => J::Null(Box::new(parse(b, i))),
        b'r' => {
            let fs = fields(b, i);
            let rk = ranks(&fs);
            J::Rec(fs.into_iter().zip(rk).map(|((n, t), r)| (n, r, t)).collect())
        }
        b't' => {
            let fs = fields(b, i);
            let rk = ranks(&fs);
            J::Tuple(fs.into_iter().zip(rk).map(|((_, t), r)| (r, t)).collect())
        }
        _ => {
            // `u<n>:` variants, each a record
            let n = num(b, i);
            let mut vs = Vec::new();
            for _ in 0..n {
                *i += 1; // 'r'
                let fs = fields(b, i);
                let mut names: Vec<&str> = fs.iter().map(|f| f.0.as_str()).collect();
                names.sort_unstable();
                let sh = shape(&names);
                let rk = ranks(&fs);
                vs.push((sh, J::Rec(fs.into_iter().zip(rk).map(|((n, t), r)| (n, r, t)).collect())));
            }
            J::Union(vs)
        }
    }
}

thread_local! {
    static DESCS: std::cell::RefCell<HashMap<V, std::rc::Rc<J>>> = std::cell::RefCell::new(HashMap::default());
}

fn desc(ptr: V, len: i64) -> std::rc::Rc<J> {
    DESCS.with(|c| {
        c.borrow_mut()
            .entry(ptr)
            .or_insert_with(|| {
                let b = bytes(ptr, len).as_bytes();
                std::rc::Rc::new(parse(b, &mut 0))
            })
            .clone()
    })
}

struct Out<'a> {
    text: String,
    /// The `space` argument (at most 10 characters), empty for compact output.
    gap: &'a str,
}

impl Out<'_> {
    fn newline(&mut self, depth: usize) {
        if !self.gap.is_empty() {
            self.text.push('\n');
            for _ in 0..depth {
                self.text.push_str(self.gap);
            }
        }
    }

    fn colon(&mut self) {
        self.text.push(':');
        if !self.gap.is_empty() {
            self.text.push(' ');
        }
    }
}

fn is_some_variant(v: V) -> bool {
    thread_local! {
        static SOME: i64 = shape(&["kind", "value"]);
    }
    rec_shape(v) == SOME.with(|s| *s)
}

/// Whether an optional value of inner type `x` is the nullable layout (the value itself or
/// `marmot_none_rec`; the compiler uses it for every optional heap value) and not the record.
fn bare(x: &J) -> bool {
    nullable() && !matches!(x, J::Int | J::Float | J::Bool)
}

/// Whether optional value `v` (inner type `x`) holds a value.
fn present(v: V, x: &J) -> bool {
    if bare(x) {
        v != none_addr()
    } else {
        is_some_variant(v)
    }
}

/// The value inside optional value `v` that holds one.
fn inner(v: V, x: &J) -> V {
    if bare(x) {
        v
    } else {
        field(v, 1)
    }
}

/// Whether `v` is `undefined` (nothing is written for it in an object, `null` in an array).
fn undefined(v: V, t: &J) -> bool {
    match t {
        J::Opt(x) => !present(v, x),
        _ => false,
    }
}

fn write(v: V, t: &J, o: &mut Out, depth: usize) {
    match t {
        J::Int => o.text.push_str(&(v).to_string()),
        J::Float => {
            let x = f64::from_bits(v as u64);
            o.text.push_str(&if x.is_finite() { js_num(x) } else { "null".into() });
        }
        J::Bool => o.text.push_str(if v != 0 { "true" } else { "false" }),
        J::Str => quote_json(s(v), &mut o.text),
        J::Dec => quote_json(&dec_text(v), &mut o.text),
        J::Json => write_json(v, o, depth),
        J::Opt(x) | J::Null(x) => {
            if present(v, x) {
                write(inner(v, x), x, o, depth);
            } else {
                o.text.push_str("null");
            }
        }
        J::Arr(e) => {
            let items = &arr(v).v;
            write_items(items.len(), o, depth, '[', ']', |k, o| write(items[k], e, o, depth + 1));
        }
        J::Tuple(es) => {
            write_items(es.len(), o, depth, '[', ']', |k, o| write(field(v, es[k].0), &es[k].1, o, depth + 1));
        }
        J::Rec(fs) => write_object(v, fs, o, depth),
        J::Union(vs) => match vs.iter().find(|(sh, _)| rec_shape(v) == *sh) {
            Some((_, J::Rec(fs))) => write_object(v, fs, o, depth),
            _ => panic_msg("value matches no union variant"),
        },
    }
}

fn write_items(n: usize, o: &mut Out, depth: usize, open: char, close: char, mut item: impl FnMut(usize, &mut Out)) {
    o.text.push(open);
    for k in 0..n {
        if k > 0 {
            o.text.push(',');
        }
        o.newline(depth + 1);
        item(k, o);
    }
    if n > 0 {
        o.newline(depth);
    }
    o.text.push(close);
}

fn write_object(v: V, fs: &[(String, usize, J)], o: &mut Out, depth: usize) {
    o.text.push('{');
    let mut first = true;
    for (k, rank, t) in fs {
        let x = field(v, *rank);
        if undefined(x, t) {
            continue;
        }
        if !first {
            o.text.push(',');
        }
        first = false;
        o.newline(depth + 1);
        quote_json(k, &mut o.text);
        o.colon();
        write(x, t, o, depth + 1);
    }
    if !first {
        o.newline(depth);
    }
    o.text.push('}');
}

/// A `Json` value (its objects already in JS property order).
fn write_json(j: V, o: &mut Out, depth: usize) {
    match j_kind(j) {
        "null" => o.text.push_str("null"),
        "bool" => o.text.push_str(if field(j, 1) != 0 { "true" } else { "false" }),
        "number" => {
            let x = f64::from_bits(field(j, 1) as u64);
            o.text.push_str(&if x.is_finite() { js_num(x) } else { "null".into() });
        }
        "string" => quote_json(s(field(j, 1)), &mut o.text),
        "array" => {
            let items = &arr(field(j, 0)).v;
            write_items(items.len(), o, depth, '[', ']', |k, o| write_json(items[k], o, depth + 1));
        }
        _ => {
            let m = map(field(j, 0));
            let mut idx: Vec<usize> = (0..m.keys.len()).collect();
            let (mut a, b): (Vec<usize>, Vec<usize>) =
                idx.drain(..).partition(|i| array_index(s(m.keys[*i])).is_some());
            a.sort_by_key(|i| array_index(s(m.keys[*i])));
            let order: Vec<usize> = a.into_iter().chain(b).collect();
            o.text.push('{');
            for (n, i) in order.iter().enumerate() {
                if n > 0 {
                    o.text.push(',');
                }
                o.newline(depth + 1);
                quote_json(s(m.keys[*i]), &mut o.text);
                o.colon();
                write_json(m.vals[*i], o, depth + 1);
            }
            if !order.is_empty() {
                o.newline(depth);
            }
            o.text.push('}');
        }
    }
}

/// `JSON.stringify(value, null, gap)`: `ptr`/`len` the description, `gap` the indent text.
#[no_mangle]
pub extern "C" fn marmot_js_stringify(v: V, ptr: V, len: i64, gap: V) -> V {
    let t = desc(ptr, len);
    let mut o = Out { text: String::new(), gap: s(gap) };
    write(v, &t, &mut o, 0);
    new_str(o.text)
}
