use super::*;

// ---------- regular expressions (ECMAScript, `regress`) ----------

thread_local! {
    pub(crate) static REGEXES: std::cell::RefCell<HashMap<V, std::rc::Rc<regress::Regex>>> = std::cell::RefCell::new(HashMap::new());
}

/// The pattern as JS reads it without the `u` flag: a character past U+FFFF is two UTF-16 units,
/// so `😀+` repeats only the second half and `[😀]` holds two units, as in JS. (`regress` joins
/// `\uD83D\uDE00` back into one character, so the halves are kept apart: `(?:\uD83D)\uDE00`
/// outside a class, low half first inside one — a class is a set.)
pub(crate) fn pattern16(p: &str) -> String {
    let mut out = String::with_capacity(p.len());
    let (mut escaped, mut class) = (false, false);
    for c in p.chars() {
        if u32::from(c) > 0xFFFF {
            let mut pair = [0u16; 2];
            c.encode_utf16(&mut pair);
            if escaped {
                // `\😀` (an identity escape of the first half): drop the backslash already written
                out.pop();
            }
            if class {
                out.push_str(&format!("\\u{:04X}\\u{:04X}", pair[1], pair[0]));
            } else {
                out.push_str(&format!("(?:\\u{:04X})\\u{:04X}", pair[0], pair[1]));
            }
            escaped = false;
            continue;
        }
        out.push(c);
        if !escaped && c == '[' {
            class = true;
        } else if !escaped && c == ']' {
            class = false;
        }
        escaped = c == '\\' && !escaped;
    }
    out
}

/// The compiled literal `/pattern/` (cached by the address of its bytes).
pub(crate) fn regex(ptr: V, len: i64) -> std::rc::Rc<regress::Regex> {
    REGEXES.with(|c| {
        c.borrow_mut()
            .entry(ptr)
            .or_insert_with(|| match regress::Regex::new(&pattern16(bytes(ptr, len))) {
                Ok(r) => std::rc::Rc::new(r),
                Err(e) => panic_msg(&format!("invalid regular expression /{}/: {e}", bytes(ptr, len))),
            })
            .clone()
    })
}

/// `/pattern/.test(s)`. Matching runs over UTF-16 units like JS without the `u` flag (marmot
/// regexes have no flags): `.` and classes see each half of a character past U+FFFF.
#[no_mangle]
pub extern "C" fn marmot_re_test(ptr: V, len: i64, a: V) -> i64 {
    let units: Vec<u16> = s(a).encode_utf16().collect();
    i64::from(regex(ptr, len).find_from_ucs2(&units, 0).next().is_some())
}

/// Whether position `i` of `units` falls between the halves of a surrogate pair.
pub(crate) fn mid_pair(units: &[u16], i: usize) -> bool {
    i > 0 && i < units.len() && (0xD800..0xDC00).contains(&units[i - 1]) && (0xDC00..0xE000).contains(&units[i])
}

/// The string of `units[r]`; stops when `r` cuts a character past U+FFFF in two (JS would give
/// a lone surrogate, which a marmot string cannot hold).
pub(crate) fn piece16(units: &[u16], r: std::ops::Range<usize>) -> V {
    if mid_pair(units, r.start) || mid_pair(units, r.end) {
        let at = if mid_pair(units, r.start) { r.start } else { r.end };
        let c = String::from_utf16_lossy(&units[at - 1..at + 1]);
        cut_pair_check(&c, "s.split(/…/)");
    }
    new_str(String::from_utf16(&units[r]).unwrap_or_default())
}

/// `s.split(/pattern/)`: the ECMAScript algorithm over UTF-16 units (an empty match never
/// splits at the start of a piece; captured groups go into the result, a group that took no
/// part as "").
#[no_mangle]
pub extern "C" fn marmot_re_split(a: V, ptr: V, len: i64) -> V {
    let re = regex(ptr, len);
    let units: Vec<u16> = s(a).encode_utf16().collect();
    let mut out: Vec<V> = Vec::new();
    if units.is_empty() {
        if re.find_from_ucs2(&units, 0).next().is_none() {
            out.push(new_str(String::new()));
        }
        return new_arr(1, out);
    }
    let (mut p, mut q) = (0usize, 0usize);
    while q < units.len() {
        let Some(m) = re.find_from_ucs2(&units, q).next() else { break };
        let (start, end) = (m.start(), m.end());
        if start >= units.len() {
            break;
        }
        if end == p {
            q = start + 1;
            continue;
        }
        out.push(piece16(&units, p..start));
        for g in m.groups().skip(1) {
            out.push(g.map(|r| piece16(&units, r)).unwrap_or_else(|| new_str(String::new())));
        }
        p = end;
        q = end;
    }
    out.push(piece16(&units, p..units.len()));
    new_arr(1, out)
}
