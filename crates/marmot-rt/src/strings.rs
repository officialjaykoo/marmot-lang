use super::*;

// ---------- strings ----------

pub(crate) fn s<'a>(p: V) -> &'a str {
    live(p);
    // SAFETY: p is a live string.
    unsafe { &(*(p as *const StrObj)).s }
}

pub(crate) fn new_str(s: String) -> V {
    new_obj(StrObj::new(T_STR, s))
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
        // appending adds the units of `add` (no unit is ever split across the join); a string
        // that was not counted yet stays uncounted
        let len16 = o.len16.get();
        o.s.push_str(add);
        let p = o.index.replace(std::ptr::null_mut());
        if !p.is_null() {
            // SAFETY: owned by this string (see `StrObj::reset_caches`).
            drop(unsafe { Box::from_raw(p) });
        }
        o.len16.set(if len16 == 0 { 0 } else { len16 + count16(add) });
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
        o.reset_caches();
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

/// The length of `x` in UTF-16 units: one per byte that starts a character, two for a 4-byte
/// character. A single pass over the bytes (the compiler vectorizes it), no allocation.
pub(crate) fn count16(x: &str) -> usize {
    if x.is_ascii() {
        return x.len();
    }
    // byte lanes (at most 255 bytes each, so the lane sums cannot overflow) vectorize well
    let (mut cont, mut four) = (0usize, 0usize);
    for chunk in x.as_bytes().chunks(255) {
        let (mut c, mut f) = (0u8, 0u8);
        for &b in chunk {
            c += u8::from(b & 0xC0 == 0x80);
            f += u8::from(b >= 0xF0);
        }
        (cont, four) = (cont + usize::from(c), four + usize::from(f));
    }
    x.len() - cont + four
}

/// `s.length` (compiled code reads `len16` itself and comes here when it is 0). Counted by one
/// vectorized pass and kept on the string; text that is already indexed gets it from the index.
pub(crate) fn len16(a: V) -> usize {
    len16_of(obj(a))
}

/// The live string object `a` (stops in check mode when it was freed).
#[inline]
fn obj<'a>(a: V) -> &'a StrObj {
    live(a);
    // SAFETY: a is a live string; its caches live as long as the string.
    unsafe { &*(a as *const StrObj) }
}

#[inline]
fn len16_of(o: &StrObj) -> usize {
    let n = o.len16.get();
    if n != 0 {
        return n;
    }
    let n = count16(&o.s);
    o.len16.set(n);
    n
}

/// Strings at most this many bytes long are cut and searched by scanning, with no table kept.
const SHORT: usize = 256;

/// Checkpoints of a long non-ASCII string: `(unit position, byte offset)` of a character start
/// about every 64 units.
fn checkpoints(x: &str) -> Vec<(usize, usize)> {
    let mut t = vec![(0usize, 0usize)];
    let mut units = 0usize;
    for (i, c) in x.char_indices() {
        if units - t[t.len() - 1].0 >= 64 {
            t.push((units, i));
        }
        units += c.len_utf16();
    }
    t
}

/// Converts between UTF-16 positions and byte offsets of one string. ASCII text needs no table
/// (a position is a byte offset), short text is scanned from its start, and a long non-ASCII
/// string keeps a checkpoint every 64 units or so, so a conversion scans at most one stretch
/// instead of the whole prefix (a loop of `s.indexOf(x, from)` calls would otherwise be
/// quadratic).
pub(crate) struct Marks<'a> {
    x: &'a str,
    mode: Mode<'a>,
}

enum Mode<'a> {
    Ascii,
    Scan,
    Table(&'a [(usize, usize)], &'a std::cell::Cell<(usize, usize)>),
}

pub(crate) fn marks<'a>(a: V) -> Marks<'a> {
    let x = s(a);
    let mode = if len16(a) == x.len() {
        Mode::Ascii
    } else if x.len() <= SHORT {
        Mode::Scan
    } else {
        let ix = index(a);
        Mode::Table(ix.marks.get_or_init(|| checkpoints(x)), &ix.hint)
    };
    Marks { x, mode }
}

impl Marks<'_> {
    /// The byte offset of UTF-16 position `pos` (clamped to the string) and whether that position
    /// is at a character boundary (false: in the middle of a surrogate pair; the offset is the
    /// end of that character).
    pub(crate) fn byte_of(&self, pos: i64) -> (usize, bool) {
        let pos = pos.max(0) as usize;
        let (t, hint): (&[(usize, usize)], _) = match self.mode {
            Mode::Ascii => return (pos.min(self.x.len()), true),
            Mode::Scan => (&[(0, 0)], None),
            Mode::Table(t, h) => (t, Some(h)),
        };
        // a scan that moves forward starts at the last conversion, else at a checkpoint
        let near = hint.map(|h| h.get()).filter(|h| h.0 <= pos && pos - h.0 <= 256);
        let (mut units, from) = near.unwrap_or_else(|| {
            let (u, b) = t[t.partition_point(|m| m.0 <= pos) - 1];
            hint.map(|h| h.get()).filter(|h| h.0 <= pos && h.0 > u).unwrap_or((u, b))
        });
        for (i, c) in self.x[from..].char_indices() {
            if units == pos {
                if let Some(h) = hint {
                    h.set((units, from + i));
                }
                return (from + i, true);
            }
            units += c.len_utf16();
            if units > pos {
                return (from + i + c.len_utf8(), false);
            }
        }
        (self.x.len(), true)
    }

    /// The UTF-16 position of byte offset `at` (a character boundary).
    pub(crate) fn u16_of(&self, at: usize) -> usize {
        let (t, hint): (&[(usize, usize)], _) = match self.mode {
            Mode::Ascii => return at,
            Mode::Scan => (&[(0, 0)], None),
            Mode::Table(t, h) => (t, Some(h)),
        };
        let near = hint.map(|h| h.get()).filter(|h| h.1 <= at && at - h.1 <= 768);
        let (units, from) = near.unwrap_or_else(|| {
            let (u, b) = t[t.partition_point(|m| m.1 <= at) - 1];
            hint.map(|h| h.get()).filter(|h| h.1 <= at && h.1 > b).unwrap_or((u, b))
        });
        let n = units + count16(&self.x[from..at]);
        if let Some(h) = hint {
            h.set((n, at));
        }
        n
    }

    /// The length in UTF-16 units.
    pub(crate) fn len16(&self) -> usize {
        self.u16_of(self.x.len())
    }
}

/// `startsWith(search, position)`; `position` 0 when left out.
#[no_mangle]
pub extern "C" fn marmot_str_starts(a: V, b: V, pos: i64) -> i64 {
    let (x, p) = (s(a), s(b));
    if pos <= 0 {
        return i64::from(x.starts_with(p));
    }
    let (at, whole) = marks(a).byte_of(pos);
    i64::from(if whole { x[at..].starts_with(p) } else { p.is_empty() })
}

/// `endsWith(search, endPosition)`; `endPosition` is `i64::MAX` when left out.
#[no_mangle]
pub extern "C" fn marmot_str_ends(a: V, b: V, end: i64) -> i64 {
    let (x, p) = (s(a), s(b));
    let (at, whole) = marks(a).byte_of(end);
    i64::from(if whole { x[..at].ends_with(p) } else { p.is_empty() })
}

/// `includes(search, position)`; `position` 0 when left out.
#[no_mangle]
pub extern "C" fn marmot_str_includes(a: V, b: V, pos: i64) -> i64 {
    let x = s(a);
    let at = if pos <= 0 { 0 } else { marks(a).byte_of(pos).0 };
    i64::from(memchr::memmem::find(&x.as_bytes()[at..], s(b).as_bytes()).is_some())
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

/// The index of non-ASCII string `a` (made empty on first use).
fn index<'a>(a: V) -> &'a StrIndex {
    // SAFETY: a is a live string (checked by the caller's `s`); the index lives as long as the
    // text and is replaced only through `&mut` access (builder), never while a reader holds it.
    let o = unsafe { &*(a as *const StrObj) };
    let mut p = o.index.get();
    if p.is_null() {
        p = Box::into_raw(Box::new(StrIndex {
            units: Default::default(),
            marks: Default::default(),
            hint: Default::default(),
        }));
        o.index.set(p);
    }
    // SAFETY: `p` is the live box owned by the string.
    unsafe { &*p }
}

#[inline]
pub(crate) fn units<'a>(a: V) -> Units<'a> {
    let o = obj(a);
    let x: &str = &o.s;
    if len16_of(o) == x.len() {
        return Units::Ascii(x);
    }
    Units::Wide(index(a).units.get_or_init(|| x.encode_utf16().collect()))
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
    // text already known to be ASCII (its UTF-16 length is its byte length): one byte
    let o = obj(a);
    let b = o.s.as_bytes();
    if o.len16.get() == b.len() && !b.is_empty() {
        return if i >= 0 { b.get(i as usize).map(|&b| i64::from(b)) } else { None };
    }
    // SAFETY: the index pointer is null or the box this string owns.
    let u = if let Some(u) = unsafe { o.index.get().as_ref() }.and_then(|ix| ix.units.get()) {
        u
    } else {
        match units(a) {
            Units::Ascii(x) => {
                return if i >= 0 { x.as_bytes().get(i as usize).map(|&b| i64::from(b)) } else { None };
            }
            Units::Wide(u) => u,
        }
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

#[no_mangle]
pub extern "C" fn marmot_str_index_of(a: V, b: V, from: i64) -> i64 {
    let (x, m) = (s(a), marks(a));
    if s(b).is_empty() {
        // an empty string is found at any position, also inside a surrogate pair
        return from.clamp(0, m.len16() as i64);
    }
    let at = m.byte_of(from).0;
    memchr::memmem::find(&x.as_bytes()[at..], s(b).as_bytes()).map_or(-1, |p| m.u16_of(at + p) as i64)
}

#[no_mangle]
pub extern "C" fn marmot_str_last_index_of(a: V, b: V, from: i64) -> i64 {
    let (x, m, needle) = (s(a), marks(a), s(b));
    if needle.is_empty() {
        return from.clamp(0, m.len16() as i64);
    }
    // the last match that starts at or before `from` (a position inside a pair counts as before)
    let (at, whole) = m.byte_of(from);
    let limit = if whole { at } else { at - x[..at].chars().next_back().map_or(0, char::len_utf8) };
    let end = x.len().min(limit.saturating_add(needle.len()));
    memchr::memmem::rfind(&x.as_bytes()[..end], needle.as_bytes()).map_or(-1, |p| m.u16_of(p) as i64)
}

/// Byte offset of UTF-16 position `pos` by scanning from the start, and whether it is at a
/// character boundary (false: inside a surrogate pair).
fn scan_byte_of(x: &str, pos: usize) -> (usize, bool) {
    let mut units = 0usize;
    for (i, c) in x.char_indices() {
        if units == pos {
            return (i, true);
        }
        units += c.len_utf16();
        if units > pos {
            return (i, false);
        }
    }
    (x.len(), true)
}

/// `a.slice(start, end)` of a short non-ASCII string that has no index yet: cut by scanning, so
/// no table of its units is built for one slice. `None`: not that case (or the cut is inside a
/// surrogate pair), use the index.
fn slice_short(a: V, start: i64, end: i64, substring: bool) -> Option<V> {
    let x = s(a);
    // SAFETY: a is a live string (checked by `s`).
    let o = unsafe { &*(a as *const StrObj) };
    // SAFETY: the index pointer is null or owned by the string.
    let indexed = unsafe { o.index.get().as_ref() }.is_some_and(|i| i.units.get().is_some());
    if indexed || x.len() > SHORT {
        return None;
    }
    // ASCII text is cut by byte, and no index is made for it either
    let ascii = x.is_ascii();
    let n = if ascii { x.len() } else { count16(x) };
    let (from, to) = if substring {
        let clamp = |v: i64| v.clamp(0, n as i64) as usize;
        let (p, q) = (clamp(start), clamp(end));
        (p.min(q), p.max(q))
    } else {
        let (f, t) = (relative(start, n), relative(end, n));
        (f, t.max(f))
    };
    if ascii {
        return Some(new_str(x[from..to].to_string()));
    }
    let ((bf, wf), (bt, wt)) = (scan_byte_of(x, from), scan_byte_of(x, to));
    (wf && wt).then(|| new_str(x[bf..bt].to_string()))
}

#[no_mangle]
pub extern "C" fn marmot_str_slice16(a: V, start: i64, end: i64) -> V {
    if let Some(r) = slice_short(a, start, end, false) {
        return r;
    }
    let u = units(a);
    let (from, to) = (relative(start, u.len()), relative(end, u.len()));
    u.piece(from, to.max(from))
}

#[no_mangle]
pub extern "C" fn marmot_str_substring(a: V, start: i64, end: i64) -> V {
    if let Some(r) = slice_short(a, start, end, true) {
        return r;
    }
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
