use super::*;

// ---------- strings ----------

pub(crate) fn s<'a>(p: V) -> &'a str {
    live(p);
    // SAFETY: p is a live string.
    unsafe { &(*(p as *const StrObj)).s }
}

pub(crate) fn new_str(s: String) -> V {
    new_obj(StrObj { tag: T_STR, s, view: Default::default() })
}

pub(crate) fn bytes<'a>(ptr: V, len: i64) -> &'a str {
    // SAFETY: the compiler passes UTF-8 literal bytes it emitted.
    unsafe { std::str::from_utf8_unchecked(std::slice::from_raw_parts(ptr as *const u8, len as usize)) }
}

#[no_mangle]
pub extern "C" fn marmot_str_static(ptr: V, len: i64) -> V {
    immortal(bytes(ptr, len).to_string())
}

#[no_mangle]
pub extern "C" fn marmot_str_eq(a: V, b: V) -> i64 {
    i64::from(a == b || s(a) == s(b))
}

#[no_mangle]
pub extern "C" fn marmot_str_concat(a: V, b: V) -> V {
    new_str(format!("{}{}", s(a), s(b)))
}

/// `a += b` on a string the caller owns (the reference is given away): appended in place when
/// nobody else holds `a` (Perceus reuse), else a new string and `a` released.
#[no_mangle]
pub extern "C" fn marmot_str_append(a: V, b: V) -> V {
    if !is_immortal(a) && strong(a) == 1 && a != b {
        let add = s(b);
        live(a);
        // SAFETY: `a` is a live string held by one reference, so nobody else reads it now.
        let o = unsafe { &mut *(a as *mut StrObj) };
        // ASCII text stays ASCII: keep the index flag so `length` and `charAt` need no new scan
        let keep = matches!(o.view.get(), Some(None)) && add.is_ascii();
        o.s.push_str(add);
        if !keep {
            o.view = Default::default();
        }
        return a;
    }
    let r = marmot_str_concat(a, b);
    marmot_drop(a);
    r
}

/// A new, empty string to append to (the compiler owns it alone while building a template).
#[no_mangle]
pub extern "C" fn marmot_sb_new() -> V {
    new_str(String::new())
}

pub(crate) fn sb<'a>(p: V) -> &'a mut String {
    live(p);
    // SAFETY: the builder is a fresh string with a single owner.
    unsafe {
        let o = &mut *(p as *mut StrObj);
        o.view = Default::default();
        &mut o.s
    }
}

#[no_mangle]
pub extern "C" fn marmot_sb_str(b: V, x: V) {
    sb(b).push_str(s(x));
}

#[no_mangle]
pub extern "C" fn marmot_sb_lit(b: V, ptr: V, len: i64) {
    sb(b).push_str(bytes(ptr, len));
}

#[no_mangle]
pub extern "C" fn marmot_sb_int(b: V, x: i64) {
    let out = sb(b);
    if (-(1i64 << 53)..=(1i64 << 53)).contains(&x) {
        // the digits go straight into the builder (no temporary string)
        let _ = std::fmt::Write::write_fmt(out, format_args!("{x}"));
    } else {
        out.push_str(&int_text(x));
    }
}

/// An `int` as TS prints the number: every digit up to 2^53, beyond it the shortest digits
/// that give back the double (`2 ** 60` is `1152921504606847000`).
pub(crate) fn int_text(n: i64) -> String {
    if (-(1i64 << 53)..=(1i64 << 53)).contains(&n) {
        n.to_string()
    } else {
        js_num(n as f64)
    }
}

#[no_mangle]
pub extern "C" fn marmot_sb_float(b: V, x: i64) {
    sb(b).push_str(&js_num(f64::from_bits(x as u64)));
}

#[no_mangle]
pub extern "C" fn marmot_sb_bool(b: V, x: i64) {
    sb(b).push_str(if x != 0 { "true" } else { "false" });
}

#[no_mangle]
pub extern "C" fn marmot_sb_dec(b: V, x: V) {
    sb(b).push_str(&dec_text(x));
}

/// JS `Number.prototype.toString()`.
pub(crate) fn js_num(x: f64) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    if x == 0.0 {
        return "0".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Infinity".into() } else { "-Infinity".into() };
    }
    // ryu-js: the ECMAScript Number::toString algorithm (shortest digits, ties to even)
    ryu_js::Buffer::new().format_finite(x).to_string()
}

/// JS `String.prototype.trim` whitespace: WhiteSpace and LineTerminator.
pub(crate) fn js_space(c: char) -> bool {
    matches!(
        c,
        '\u{9}' | '\u{a}' | '\u{b}' | '\u{c}' | '\u{d}' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}'
    )
}

#[no_mangle]
pub extern "C" fn marmot_str_trim(a: V) -> V {
    new_str(s(a).trim_matches(js_space).to_string())
}

#[no_mangle]
pub extern "C" fn marmot_str_lower(a: V) -> V {
    new_str(s(a).to_lowercase())
}

#[no_mangle]
pub extern "C" fn marmot_str_upper(a: V) -> V {
    new_str(s(a).to_uppercase())
}

/// The byte offset of UTF-16 position `pos` (clamped to the string) and whether that position
/// is at a character boundary (false: in the middle of a surrogate pair; the offset is the end
/// of that character).
pub(crate) fn byte_of_u16(x: &str, pos: i64) -> (usize, bool) {
    let pos = pos.max(0) as u64;
    let mut units = 0u64;
    for (i, c) in x.char_indices() {
        if units == pos {
            return (i, true);
        }
        units += c.len_utf16() as u64;
        if units > pos {
            return (i + c.len_utf8(), false);
        }
    }
    (x.len(), true)
}

/// `startsWith(search, position)`; `position` 0 when left out.
#[no_mangle]
pub extern "C" fn marmot_str_starts(a: V, b: V, pos: i64) -> i64 {
    let (x, p) = (s(a), s(b));
    let (at, whole) = byte_of_u16(x, pos);
    i64::from(if whole { x[at..].starts_with(p) } else { p.is_empty() })
}

/// `endsWith(search, endPosition)`; `endPosition` is `i64::MAX` when left out.
#[no_mangle]
pub extern "C" fn marmot_str_ends(a: V, b: V, end: i64) -> i64 {
    let (x, p) = (s(a), s(b));
    let (at, whole) = byte_of_u16(x, end);
    i64::from(if whole { x[..at].ends_with(p) } else { p.is_empty() })
}

/// `includes(search, position)`; `position` 0 when left out.
#[no_mangle]
pub extern "C" fn marmot_str_includes(a: V, b: V, pos: i64) -> i64 {
    let x = s(a);
    i64::from(memchr::memmem::find(&x.as_bytes()[byte_of_u16(x, pos).0..], s(b).as_bytes()).is_some())
}

pub(crate) fn str_array(items: Vec<String>) -> V {
    new_arr(1, items.into_iter().map(new_str).collect())
}

/// JS `split` with a string separator (an empty separator splits into code points).
#[no_mangle]
pub extern "C" fn marmot_str_split(a: V, sep: V) -> V {
    let (x, p) = (s(a), s(sep));
    if p.is_empty() {
        // one element per UTF-16 unit, as in JS; JS cuts a character past U+FFFF into two lone
        // surrogates, which a marmot string cannot hold: stop instead of differing silently
        cut_pair_check(x, "s.split(\"\")");
        return str_array(x.chars().map(String::from).collect());
    }
    // memmem: a vectorised substring search (the empty separator was handled above)
    let (hay, finder) = (x.as_bytes(), memchr::memmem::Finder::new(p.as_bytes()));
    let (mut parts, mut from) = (Vec::new(), 0);
    for at in finder.find_iter(hay) {
        parts.push(x[from..at].to_string());
        from = at + p.len();
    }
    parts.push(x[from..].to_string());
    str_array(parts)
}

/// JS `replaceAll(string, string)`, including the `$$`, `$&`, `` $` ``, `$'` replacement patterns.
#[no_mangle]
pub extern "C" fn marmot_str_replace_all(a: V, from: V, to: V) -> V {
    let (x, f) = (s(a), s(from));
    let mut positions = Vec::new();
    if f.is_empty() {
        // JS puts the replacement before every UTF-16 unit and at the end: also between the
        // halves of a surrogate pair, which then become U+FFFD each
        cut_pair_check(x, "s.replaceAll(\"\", t)");
        let (units, t) = (x.encode_utf16().collect::<Vec<u16>>(), utf16(to));
        let mut out: Vec<u16> = Vec::new();
        for k in 0..=units.len() {
            expand16(&t, &units[..k], &units[k..], &mut out);
            if let Some(u) = units.get(k) {
                out.push(*u);
            }
        }
        return new_str(String::from_utf16_lossy(&out));
    } else {
        let mut i = 0;
        while let Some(j) = x[i..].find(f) {
            positions.push(i + j);
            i += j + f.len();
        }
    }
    new_str(replace_at(x, f, s(to), &positions))
}

/// TS `s.replace(from, to)` with a string pattern: the first match only.
#[no_mangle]
pub extern "C" fn marmot_str_replace(a: V, from: V, to: V) -> V {
    let (x, f) = (s(a), s(from));
    let positions: Vec<usize> = x.find(f).into_iter().collect();
    new_str(replace_at(x, f, s(to), &positions))
}

/// `x` with `f` at each byte position replaced by `t` read as a replacement pattern
/// (`$$`, `$&`, `` $` ``, `$'`).
/// Stops when `x` has a character past U+FFFF: `what` would split it into two UTF-16 halves
/// (JS gives lone surrogates, which a marmot string cannot hold).
pub(crate) fn cut_pair_check(x: &str, what: &str) {
    if let Some(c) = x.chars().find(|c| u32::from(*c) > 0xFFFF) {
        panic_msg(&format!(
            "{what} would cut {c:?} (U+{:X}) into two UTF-16 halves as TS does; use str.chars(s) for whole characters",
            u32::from(c)
        ));
    }
}

/// JS GetSubstitution for an empty string pattern, in UTF-16 units: `$$` is `$`, `$&` the
/// (empty) match, `` $` `` the text before it, `$'` the text after it; other `$` stay as written.
pub(crate) fn expand16(t: &[u16], before: &[u16], after: &[u16], out: &mut Vec<u16>) {
    let dollar = u16::from(b'$');
    let mut i = 0;
    while i < t.len() {
        if t[i] == dollar && i + 1 < t.len() {
            let next = t[i + 1];
            if next == dollar {
                out.push(dollar);
                i += 2;
                continue;
            } else if next == u16::from(b'&') {
                i += 2;
                continue;
            } else if next == u16::from(b'`') {
                out.extend_from_slice(before);
                i += 2;
                continue;
            } else if next == u16::from(b'\'') {
                out.extend_from_slice(after);
                i += 2;
                continue;
            }
        }
        out.push(t[i]);
        i += 1;
    }
}

pub(crate) fn replace_at(x: &str, f: &str, t: &str, positions: &[usize]) -> String {
    let mut out = String::new();
    let mut last = 0;
    for &pos in positions {
        out.push_str(&x[last..pos]);
        let mut cs = t.char_indices().peekable();
        while let Some((_, c)) = cs.next() {
            if c == '$' {
                match cs.peek().map(|p| p.1) {
                    Some('$') => {
                        out.push('$');
                        cs.next();
                        continue;
                    }
                    Some('&') => {
                        out.push_str(f);
                        cs.next();
                        continue;
                    }
                    Some('`') => {
                        out.push_str(&x[..pos]);
                        cs.next();
                        continue;
                    }
                    Some('\'') => {
                        out.push_str(&x[pos + f.len()..]);
                        cs.next();
                        continue;
                    }
                    _ => {}
                }
            }
            out.push(c);
        }
        last = pos + f.len();
    }
    out.push_str(&x[last..]);
    out
}

// ---------- TS string methods on UTF-16 positions ----------
// A slice that cuts a surrogate pair gets U+FFFD for the lone half (a Rust string cannot hold it).

pub(crate) fn utf16(a: V) -> Vec<u16> {
    s(a).encode_utf16().collect()
}

/// UTF-16 positions of a string: ASCII text is indexed by byte, other text by its cached units.
pub(crate) enum Units<'a> {
    Ascii(&'a str),
    Wide(&'a [u16]),
}

impl Units<'_> {
    pub(crate) fn len(&self) -> usize {
        match self {
            Units::Ascii(x) => x.len(),
            Units::Wide(u) => u.len(),
        }
    }
    /// The text of positions `from..to` (both within `0..=len`, `from <= to`).
    pub(crate) fn piece(&self, from: usize, to: usize) -> V {
        match self {
            Units::Ascii(x) => new_str(x[from..to].to_string()),
            Units::Wide(u) => from_utf16(&u[from..to]),
        }
    }
}

pub(crate) fn units<'a>(a: V) -> Units<'a> {
    let x = s(a);
    // SAFETY: a is a live string (checked by `s`); the cache lives as long as the string.
    let cache = unsafe { &(*(a as *const StrObj)).view };
    match cache.get_or_init(|| if x.is_ascii() { None } else { Some(x.encode_utf16().collect()) }) {
        None => Units::Ascii(x),
        Some(u) => Units::Wide(u),
    }
}

pub(crate) fn from_utf16(u: &[u16]) -> V {
    new_str(String::from_utf16_lossy(u))
}

/// ECMAScript relative index: negative counts from the end, then clamped to `0..=n`.
pub(crate) fn relative(i: i64, n: usize) -> usize {
    let n = n as i64;
    (if i < 0 { (n + i).max(0) } else { i.min(n) }) as usize
}

#[no_mangle]
pub extern "C" fn marmot_str_same(a: V) -> V {
    marmot_dup(a);
    a
}

#[no_mangle]
pub extern "C" fn marmot_str_at(a: V, i: i64) -> V {
    let u = units(a);
    let k = if i < 0 { i + u.len() as i64 } else { i };
    if k >= 0 && (k as usize) < u.len() {
        some(u.piece(k as usize, k as usize + 1), true)
    } else {
        none_h()
    }
}

/// The shared one-character string for an ASCII byte: made on first use, never freed (like a
/// literal), so `charAt` on ASCII text allocates nothing.
fn ascii_char(b: u8) -> V {
    static CHARS: [std::sync::atomic::AtomicI64; 128] = [const { AtomicI64::new(0) }; 128];
    let slot = &CHARS[usize::from(b)];
    let p = slot.load(Ordering::Acquire);
    if p != 0 {
        return p;
    }
    let made = immortal((b as char).to_string());
    match slot.compare_exchange(0, made, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => made,
        Err(other) => other,
    }
}

#[no_mangle]
pub extern "C" fn marmot_str_char_at(a: V, i: i64) -> V {
    match units(a) {
        Units::Ascii(x) => match x.as_bytes().get(i as usize) {
            Some(&b) if i >= 0 => ascii_char(b),
            _ => new_str(String::new()),
        },
        u => {
            if i >= 0 && (i as usize) < u.len() {
                u.piece(i as usize, i as usize + 1)
            } else {
                new_str(String::new())
            }
        }
    }
}

/// The code point starting at UTF-16 position `i` (a lone surrogate gives itself).
fn code_point(a: V, i: i64) -> Option<i64> {
    let u = match units(a) {
        Units::Ascii(x) => {
            return if i >= 0 { x.as_bytes().get(i as usize).map(|&b| i64::from(b)) } else { None };
        }
        Units::Wide(u) => u,
    };
    if i < 0 || i as usize >= u.len() {
        return None;
    }
    let k = i as usize;
    Some(match char::decode_utf16(u[k..].iter().copied()).next() {
        Some(Ok(c)) => c as i64,
        _ => i64::from(u[k]),
    })
}

#[no_mangle]
pub extern "C" fn marmot_str_code_point_at(a: V, i: i64) -> V {
    match code_point(a, i) {
        Some(cp) => some(cp, false),
        None => none(),
    }
}

/// `s.codePointAt(i) ?? d` without the `Option`.
#[no_mangle]
pub extern "C" fn marmot_str_code_point_or(a: V, i: i64, d: i64) -> i64 {
    code_point(a, i).unwrap_or(d)
}

pub(crate) fn utf16_len(x: &str) -> i64 {
    if x.is_ascii() {
        return x.len() as i64;
    }
    x.encode_utf16().count() as i64
}

#[no_mangle]
pub extern "C" fn marmot_str_index_of(a: V, b: V, from: i64) -> i64 {
    let x = s(a);
    if s(b).is_empty() {
        // an empty string is found at any position, also inside a surrogate pair
        return from.clamp(0, utf16_len(x));
    }
    let at = byte_of_u16(x, from).0;
    memchr::memmem::find(&x.as_bytes()[at..], s(b).as_bytes()).map_or(-1, |p| utf16_len(&x[..at + p]))
}

#[no_mangle]
pub extern "C" fn marmot_str_last_index_of(a: V, b: V, from: i64) -> i64 {
    let x = s(a);
    if s(b).is_empty() {
        return from.clamp(0, utf16_len(x));
    }
    // the last match that starts at or before `from` (a position inside a pair counts as before)
    let (at, whole) = byte_of_u16(x, from);
    let limit = if whole { at } else { at - x[..at].chars().next_back().map_or(0, char::len_utf8) };
    memchr::memmem::rfind_iter(x.as_bytes(), s(b).as_bytes()).find(|p| *p <= limit).map_or(-1, |p| utf16_len(&x[..p]))
}

#[no_mangle]
pub extern "C" fn marmot_str_slice16(a: V, start: i64, end: i64) -> V {
    let u = units(a);
    let (from, to) = (relative(start, u.len()), relative(end, u.len()));
    u.piece(from, to.max(from))
}

#[no_mangle]
pub extern "C" fn marmot_str_substring(a: V, start: i64, end: i64) -> V {
    let u = units(a);
    let clamp = |x: i64| x.clamp(0, u.len() as i64) as usize;
    let (p, q) = (clamp(start), clamp(end));
    u.piece(p.min(q), p.max(q))
}

/// `padStart`/`padEnd`: `fill` repeated and cut to reach `len` UTF-16 units.
#[no_mangle]
pub extern "C" fn marmot_str_pad(a: V, len: i64, fill: V, start: i64) -> V {
    let u = utf16(a);
    let f = utf16(fill);
    if len <= u.len() as i64 || f.is_empty() {
        marmot_dup(a);
        return a;
    }
    let pad: Vec<u16> = f.iter().copied().cycle().take(len as usize - u.len()).collect();
    let all: Vec<u16> = if start != 0 { [pad, u].concat() } else { [u, pad].concat() };
    from_utf16(&all)
}

#[no_mangle]
pub extern "C" fn marmot_str_repeat(a: V, n: i64) -> V {
    if n < 0 {
        panic_msg(&format!("RangeError: Invalid count value: {n} (repeat count must be non-negative)"));
    }
    new_str(s(a).repeat(n as usize))
}

#[no_mangle]
pub extern "C" fn marmot_str_trim_start(a: V) -> V {
    new_str(s(a).trim_start_matches(js_space).to_string())
}

#[no_mangle]
pub extern "C" fn marmot_str_trim_end(a: V) -> V {
    new_str(s(a).trim_end_matches(js_space).to_string())
}
