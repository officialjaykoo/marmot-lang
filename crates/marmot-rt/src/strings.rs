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
    if !is_immortal(a) && strong(a) == 1 && a != b && !obj(a).is_view() {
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

pub(crate) fn sb<'a>(p: V) -> &'a mut Text {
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
    trimmed(a, |x| x.trim_matches(js_space))
}

/// `a` cut to `f(a)`, a part of it, as a view (or `a` itself when nothing was cut).
fn trimmed(a: V, f: impl Fn(&str) -> &str) -> V {
    let x = s(a);
    let t = f(x);
    if t.is_empty() {
        return empty_str();
    }
    let from = t.as_ptr() as usize - x.as_ptr() as usize;
    if t.len() < VIEW_MIN {
        return small_copy(x, from, from + t.len());
    }
    Cutter::new(a, false).cut(from, from + t.len())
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
        let parts =
            x.chars().map(|c| if c.is_ascii() { ascii_char(c as u8) } else { new_str(c.to_string()) }).collect();
        return new_arr(1, parts);
    }
    // memmem: a vectorised substring search (the empty separator was handled above)
    let (hay, finder) = (x.as_bytes(), memchr::memmem::Finder::new(p.as_bytes()));
    let cutter = Cutter::new(a, true);
    // one pass to count the parts (a single byte is counted at memory speed), so the array of
    // parts is allocated once
    let n = if p.len() == 1 { memchr::memchr_iter(p.as_bytes()[0], hay).count() } else { 0 };
    let (mut parts, mut from) = (Vec::with_capacity(n + 1), 0);
    for at in finder.find_iter(hay) {
        parts.push(cutter.cut(from, at));
        from = at + p.len();
    }
    parts.push(cutter.cut(from, x.len()));
    new_arr(1, parts)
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
        return from_utf16(&out, || "s.replaceAll(\"\", t)".to_string());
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
    /// `what` names the call for the stop when the cut leaves half of a character past U+FFFF.
    pub(crate) fn piece(&self, from: usize, to: usize, what: impl FnOnce() -> String) -> V {
        match self {
            Units::Ascii(x) => new_str(x[from..to].to_string()),
            Units::Wide(u) => match String::from_utf16(&u[from..to]) {
                Ok(x) => new_str(x),
                Err(_) => lone_surrogate(&u[from..to], from, &what()),
            },
        }
    }
}

/// The index of non-ASCII string `a` (made empty on first use).
fn index<'a>(a: V) -> &'a StrIndex {
    // SAFETY: a is a live string (checked by the caller's `s`); the index lives as long as the
    // text and is replaced only through `&mut` access (builder), never while a reader holds it.
    let o = unsafe { &*(a as *const StrObj) };
    if o.is_view() {
        return view_index(a);
    }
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

/// The string of UTF-16 units `u`; `what` names the call for the stop when `u` holds a lone
/// surrogate (a marmot string holds only whole characters, never a silent U+FFFD).
pub(crate) fn from_utf16(u: &[u16], what: impl FnOnce() -> String) -> V {
    match String::from_utf16(u) {
        Ok(x) => new_str(x),
        Err(_) => lone_surrogate(u, 0, &what()),
    }
}

/// `s.slice(start, end)` as written (an omitted `end` is `i64::MAX`).
fn range_call(name: &str, start: i64, end: i64) -> String {
    if end == i64::MAX {
        format!("s.{name}({start})")
    } else {
        format!("s.{name}({start}, {end})")
    }
}

/// Stops the program: `what` would give a string with the lone UTF-16 surrogate in `u` (the
/// first one; `base` is the position of `u[0]` in the text). JS has such strings, marmot does
/// not (it keeps UTF-8), so it stops instead of changing the text to U+FFFD.
#[cold]
pub(crate) fn lone_surrogate(u: &[u16], base: usize, what: &str) -> ! {
    let (mut at, mut unit) = (0, 0);
    for (i, r) in char::decode_utf16(u.iter().copied()).scan(0usize, |p, r| {
        let i = *p;
        *p += r.as_ref().map_or(1, |c| c.len_utf16());
        Some((i, r))
    }) {
        if let Err(e) = r {
            (at, unit) = (i, e.unpaired_surrogate());
            break;
        }
    }
    let half = if (0xD800..0xDC00).contains(&unit) { "first" } else { "second" };
    panic_msg(&format!(
        "{what} would give a lone UTF-16 surrogate (U+{unit:04X}, the {half} half of a character past U+FFFF, at position {}); a marmot string cannot hold one. Work by whole characters: str.chars(s) or s.codePointAt(i)",
        base + at
    ))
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
        some(u.piece(k as usize, k as usize + 1, || format!("s.at({i})")), true)
    } else {
        none_h()
    }
}

/// The shared empty string (never freed, like a literal).
fn empty_str() -> V {
    static EMPTY: std::sync::atomic::AtomicI64 = AtomicI64::new(0);
    let p = EMPTY.load(Ordering::Acquire);
    if p != 0 {
        return p;
    }
    let made = immortal(String::new());
    match EMPTY.compare_exchange(0, made, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => made,
        Err(other) => other,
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
                u.piece(i as usize, i as usize + 1, || format!("s.charAt({i})"))
            } else {
                new_str(String::new())
            }
        }
    }
}

/// The code point starting at UTF-16 position `i` (a lone surrogate gives itself).
fn code_point(a: V, i: i64) -> Option<i64> {
    unit_at(a, i, true)
}

/// The UTF-16 code unit at position `i` (`whole`: the code point that starts there instead).
fn unit_at(a: V, i: i64, whole: bool) -> Option<i64> {
    // text already known to be ASCII (its UTF-16 length is its byte length): one byte
    let o = obj(a);
    let b = o.s.as_bytes();
    if o.len16.get() == b.len() && !b.is_empty() {
        return if i >= 0 { b.get(i as usize).map(|&b| i64::from(b)) } else { None };
    }
    // SAFETY: the index pointer is null or the box this string owns.
    let u = if let Some(u) = existing_index(a, o).and_then(|ix| ix.units.get()) {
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
    if !whole {
        return Some(i64::from(u[k]));
    }
    Some(match char::decode_utf16(u[k..].iter().copied()).next() {
        Some(Ok(c)) => c as i64,
        _ => i64::from(u[k]),
    })
}

/// `s.charCodeAt(i)` where the checker has shown `0 <= i < s.length`: the UTF-16 code unit.
#[no_mangle]
pub extern "C" fn marmot_str_char_code_at(a: V, i: i64) -> i64 {
    match unit_at(a, i, false) {
        Some(c) => c,
        None => panic_msg(&format!("charCodeAt({i}) is outside the string")),
    }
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

/// `a.slice(start, end)` (or `substring`, which clamps and swaps) as a cut of the text by byte
/// offsets: a view or a short copy (see "String views"). `None` when a cut falls inside a
/// surrogate pair: the caller builds the text from UTF-16 units (a lone half becomes U+FFFD).
fn cut_units(a: V, start: i64, end: i64, substring: bool) -> Option<V> {
    let o = obj(a);
    let n = len16_of(o);
    let (from, to) = if substring {
        let clamp = |v: i64| v.clamp(0, n as i64) as usize;
        let (p, q) = (clamp(start), clamp(end));
        (p.min(q), p.max(q))
    } else {
        let (f, t) = (relative(start, n), relative(end, n));
        (f, t.max(f))
    };
    if n == o.s.len() {
        // ASCII: a position is a byte offset
        if to - from < VIEW_MIN {
            return Some(small_copy(&o.s, from, to));
        }
        return Some(Cutter::new(a, false).cut(from, to));
    }
    let m = marks(a);
    let ((bf, wf), (bt, wt)) = (m.byte_of(from as i64), m.byte_of(to as i64));
    (wf && wt).then(|| Cutter::new(a, false).cut(bf, bt))
}

/// A cut too short to be a view: the shared empty or one-character string, else a copy.
#[inline]
fn small_copy(x: &str, from: usize, to: usize) -> V {
    match to - from {
        0 => empty_str(),
        1 if x.as_bytes()[from] < 128 => ascii_char(x.as_bytes()[from]),
        _ => new_str(x[from..to].to_string()),
    }
}

#[no_mangle]
pub extern "C" fn marmot_str_slice16(a: V, start: i64, end: i64) -> V {
    if let Some(r) = cut_units(a, start, end, false) {
        return r;
    }
    let u = units(a);
    let (from, to) = (relative(start, u.len()), relative(end, u.len()));
    u.piece(from, to.max(from), || range_call("slice", start, end))
}

#[no_mangle]
pub extern "C" fn marmot_str_substring(a: V, start: i64, end: i64) -> V {
    if let Some(r) = cut_units(a, start, end, true) {
        return r;
    }
    let u = units(a);
    let clamp = |x: i64| x.clamp(0, u.len() as i64) as usize;
    let (p, q) = (clamp(start), clamp(end));
    u.piece(p.min(q), p.max(q), || range_call("substring", start, end))
}

// ---------- String views (zero-copy substrings) ----------
//
// `slice`, `substring`, `trim*`, `split` and the lines of a file cut a string without copying
// it (Go's string slicing, Roc's seamless slices, Swift's Substring): the result is a small
// `StrObj` tagged `VIEW` whose text is a range of the bytes of the *root* string (a view of a
// view points at the root, so chains stay one step deep) and which owns one reference to that
// root. Perceus counts the view like any string; the root's bytes stay put while a view lives
// (an in-place `+=` needs a unique root, and a view's reference makes it shared).
//
// Retention (a tiny view keeping a huge root alive) decides when a cut copies instead:
//   * a cut shorter than `VIEW_MIN` (64) bytes is copied: measured, a view of a 35-byte tail is no
//     faster than a copy (one reference to the root against a small allocation and a memcpy), and
//     it pins the root; `split` parts and lines (`VIEW_MIN_BULK`, 16) are viewed, since they save
//     one of the two allocations of every part;
//   * a root of at most `KEEP_SMALL` (64 KiB) is always viewed: the most a view can pin is 64 KiB;
//   * a cut of a bigger root is viewed only when it holds at least 1/8 of it, so waste is at most
//     8x of what the program holds (a one-line `slice` of a 100 MB text is copied);
//   * `split` and file lines (all the parts together cover the root, so the root is not wasted
//     while the parts live) view for roots up to `KEEP_BULK` (64 MiB).

/// Cuts shorter than this are copied.
const VIEW_MIN: usize = 64;
/// Parts of a `split` or of a file's lines (all alive together, one allocation each instead of
/// two) are viewed from this length.
const VIEW_MIN_BULK: usize = 16;
/// A root up to this size is always viewed.
const KEEP_SMALL: usize = 64 * 1024;
/// `split` / lines view roots up to this size.
pub(crate) const KEEP_BULK: usize = 64 << 20;

thread_local! {
    /// The `StrIndex` of a view (the `index` word of a view holds its root), by the address of the
    /// view; made on the first position query of a long non-ASCII view, freed with it.
    static VIEW_INDEX: std::cell::RefCell<HashMap<V, *mut StrIndex>> = std::cell::RefCell::new(HashMap::default());
}

/// The index of non-ASCII view `a` (see `VIEW_INDEX`).
fn view_index<'a>(a: V) -> &'a StrIndex {
    let p = VIEW_INDEX.with(|m| {
        *m.borrow_mut().entry(a).or_insert_with(|| {
            Box::into_raw(Box::new(StrIndex {
                units: Default::default(),
                marks: Default::default(),
                hint: Default::default(),
            }))
        })
    });
    // SAFETY: the tag word of a live string is ours to set (a flag for `release_view`).
    unsafe { *(a as *mut i64) |= VIEW_INDEXED };
    // SAFETY: `p` is the live box owned by the table entry of this view.
    unsafe { &*p }
}

/// The index of `a` when it has one already (no index is made).
fn existing_index<'a>(a: V, o: &StrObj) -> Option<&'a StrIndex> {
    if o.is_view() {
        if o.tag & VIEW_INDEXED == 0 {
            return None;
        }
        return Some(view_index(a));
    }
    // SAFETY: the index pointer is null or the box this string owns.
    unsafe { o.index.get().as_ref() }
}

impl StrObj {
    /// Gives back what a view holds (its root, its index) and makes it an empty owned string.
    pub(crate) fn release_view(&mut self) {
        let me = self as *const StrObj as V;
        if self.tag & VIEW_INDEXED != 0 {
            if let Some(p) = VIEW_INDEX.with(|m| m.borrow_mut().remove(&me)) {
                // SAFETY: made by `Box::into_raw` in `view_index`, owned by the table entry.
                drop(unsafe { Box::from_raw(p) });
            }
        }
        let root = self.index.replace(std::ptr::null_mut()) as V;
        // the text borrowed the root's bytes (capacity 0): nothing to free
        self.s = Text::new(String::new());
        self.len16.set(0);
        self.tag &= !(VIEW | VIEW_INDEXED);
        // a root is a plain string: its last reference frees it (`Rc`), a literal is immortal
        if rc_check() || is_immortal(root) {
            marmot_drop(root);
        } else {
            // SAFETY: `root` is a live string and this view owned one reference to it.
            unsafe { Rc::decrement_strong_count(root as *const StrObj) };
        }
    }
}

/// Cuts pieces out of one string by byte offset (at character boundaries): a view of the root,
/// the string itself for the whole text, a shared one-character string, or a short copy.
pub(crate) struct Cutter {
    a: V,
    root: V,
    base: *const u8,
    len: usize,
    /// A cut of this length or longer is viewed (else copied).
    min_len: usize,
    /// The root is a literal (never counted).
    immortal: bool,
}

impl Cutter {
    /// `bulk`: the cuts together cover the text (`split`, lines), see the retention rules above.
    pub(crate) fn new(a: V, bulk: bool) -> Cutter {
        let o = obj(a);
        let x: &str = &o.s;
        let root = if o.is_view() { o.index.get() as V } else { a };
        let root_len = if root == a { x.len() } else { obj(root).s.len() };
        let min_len = if bulk {
            if root_len <= KEEP_BULK {
                VIEW_MIN_BULK
            } else {
                usize::MAX
            }
        } else if root_len <= KEEP_SMALL {
            VIEW_MIN
        } else {
            VIEW_MIN.max(root_len / 8)
        };
        Cutter { a, root, base: x.as_ptr(), len: x.len(), min_len, immortal: is_immortal(root) }
    }

    pub(crate) fn cut(&self, from: usize, to: usize) -> V {
        let len = to - from;
        if len == self.len {
            marmot_dup(self.a);
            return self.a;
        }
        if len == 0 {
            return empty_str();
        }
        // SAFETY: `from..to` lies inside the text of `a`, which the caller keeps alive.
        let bytes = unsafe { std::slice::from_raw_parts(self.base.add(from), len) };
        if len == 1 && bytes[0] < 128 {
            return ascii_char(bytes[0]);
        }
        if len < self.min_len {
            // SAFETY: a cut at character boundaries of a valid string.
            return new_str(unsafe { std::str::from_utf8_unchecked(bytes) }.to_string());
        }
        if !self.immortal {
            // SAFETY: `root` is a live string; the view takes one reference to it.
            unsafe { Rc::increment_strong_count(self.root as *const StrObj) };
        }
        // SAFETY: the view borrows the root's bytes, and owns a reference to the root, so they
        // outlive it (and nothing changes a string held by two references).
        let text = unsafe { Text::borrowed(bytes.as_ptr(), len) };
        let o = StrObj {
            tag: T_STR | VIEW,
            // an ASCII root (its UTF-16 length is its byte length; counted once, kept on the
            // string): its cuts know their own length, and compiled `.length` is one load
            len16: std::cell::Cell::new(if len16_of(obj(self.a)) == self.len { len } else { 0 }),
            s: text,
            index: std::cell::Cell::new(self.root as *mut StrIndex),
        };
        new_obj(o)
    }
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
    from_utf16(&all, || format!("s.{}({len}, fill)", if start != 0 { "padStart" } else { "padEnd" }))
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
    trimmed(a, |x| x.trim_start_matches(js_space))
}

#[no_mangle]
pub extern "C" fn marmot_str_trim_end(a: V) -> V {
    trimmed(a, |x| x.trim_end_matches(js_space))
}
