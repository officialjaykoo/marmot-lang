//! MarmotLang native runtime, linked into every `mmx build --target native` program. It is a
//! library (`mmx_rt`) compiled once per runtime and rustc version and cached by the CLI.
//! The TS runtime (`std/ts/rt.ts`) is the reference: every function here must give the same
//! result, message and exit code.
//!
//! Every heap value starts with `[rc, tag]` (64-bit words). `rc < 0` marks an immortal value
//! (string literals). Tags: 0 record `[rc, 0 | n << 8, heap-field mask, shape, fields...]`,
//! 1 string, 2 array, 3 Map, 4 decimal. Unless a function says it consumes an argument, it
//! borrows its arguments and returns a new reference.
#![allow(dead_code, clippy::missing_safety_doc)]

use std::alloc::{alloc, dealloc, handle_alloc_error, Layout};
use std::collections::HashMap;
use std::io::Write;
use std::sync::atomic::{AtomicI64, Ordering};

type V = i64;

const T_REC: i64 = 0;
const T_STR: i64 = 1;
const T_ARR: i64 = 2;
const T_MAP: i64 = 3;
const T_DEC: i64 = 4;
const REC_HEADER: usize = 4;
const INT_MAX: i64 = (1 << 53) - 1;

static LIVE: AtomicI64 = AtomicI64::new(0);
static REUSED: AtomicI64 = AtomicI64::new(0);

extern "C" {
    fn mmx_main(argc: i64, argv: i64) -> i64;
}

#[repr(C)]
struct Head {
    rc: i64,
    tag: i64,
}

#[repr(C)]
struct StrObj {
    h: Head,
    s: String,
}

#[repr(C)]
struct ArrObj {
    h: Head,
    /// 1 when elements are heap values.
    heap: i64,
    v: Vec<V>,
}

#[repr(C)]
struct MapObj {
    h: Head,
    /// 1 when keys are strings (else raw ints).
    skeys: i64,
    /// 1 when values are heap values.
    heap: i64,
    keys: Vec<V>,
    vals: Vec<V>,
    ints: HashMap<i64, usize>,
    strs: HashMap<String, usize>,
}

#[repr(C)]
struct DecObj {
    h: Head,
    units: i128,
    scale: i64,
}

// ---------- memory ----------

fn tag(p: V) -> i64 {
    // SAFETY: every heap value starts with a Head.
    unsafe { (*(p as *const Head)).tag & 0xff }
}

fn rc(p: V) -> i64 {
    // SAFETY: as above.
    unsafe { (*(p as *const Head)).rc }
}

fn new_obj<T>(o: T) -> V {
    LIVE.fetch_add(1, Ordering::Relaxed);
    Box::into_raw(Box::new(o)) as V
}

fn rec_layout(n: i64) -> Layout {
    match Layout::from_size_align((REC_HEADER + n as usize) * 8, 8) {
        Ok(l) => l,
        Err(_) => panic_msg("out of memory"),
    }
}

#[no_mangle]
pub extern "C" fn mmx_alloc(n: i64, mask: i64, shape: i64) -> V {
    let l = rec_layout(n);
    // SAFETY: `l` is non-zero sized.
    let p = unsafe { alloc(l) } as *mut i64;
    if p.is_null() {
        handle_alloc_error(l);
    }
    // SAFETY: the block has REC_HEADER + n words.
    unsafe {
        *p = 1;
        *p.add(1) = T_REC | (n << 8);
        *p.add(2) = mask;
        *p.add(3) = shape;
    }
    LIVE.fetch_add(1, Ordering::Relaxed);
    p as V
}

fn field(p: V, i: usize) -> V {
    // SAFETY: callers index within the record.
    unsafe { *(p as *const i64).add(REC_HEADER + i) }
}

fn set_field(p: V, i: usize, v: V) {
    // SAFETY: callers index within the record.
    unsafe { *(p as *mut i64).add(REC_HEADER + i) = v }
}

fn rec_len(p: V) -> usize {
    // SAFETY: p is a record.
    (unsafe { *(p as *const i64).add(1) } >> 8) as usize
}

fn rec_shape(p: V) -> i64 {
    // SAFETY: p is a record.
    unsafe { *(p as *const i64).add(3) }
}

#[no_mangle]
pub extern "C" fn mmx_dup(p: V) {
    let h = p as *mut Head;
    // SAFETY: p is a live heap value.
    unsafe {
        if (*h).rc >= 0 {
            (*h).rc += 1;
        }
    }
}

#[no_mangle]
pub extern "C" fn mmx_drop(p: V) {
    let h = p as *mut Head;
    // SAFETY: p is a live heap value; each reference is dropped once.
    unsafe {
        if (*h).rc < 0 {
            return;
        }
        (*h).rc -= 1;
        if (*h).rc != 0 {
            return;
        }
    }
    free(p);
}

fn free(p: V) {
    LIVE.fetch_sub(1, Ordering::Relaxed);
    // SAFETY: rc reached 0, so this is the last reference; the tag says how it was made.
    unsafe {
        match tag(p) {
            T_REC => {
                let n = rec_len(p);
                let mask = *(p as *const i64).add(2);
                for i in 0..n {
                    if (mask >> i) & 1 == 1 {
                        mmx_drop(field(p, i));
                    }
                }
                dealloc(p as *mut u8, rec_layout(n as i64));
            }
            T_STR => drop(Box::from_raw(p as *mut StrObj)),
            T_ARR => {
                let a = Box::from_raw(p as *mut ArrObj);
                if a.heap == 1 {
                    a.v.iter().for_each(|x| mmx_drop(*x));
                }
            }
            T_MAP => {
                let m = Box::from_raw(p as *mut MapObj);
                if m.skeys == 1 {
                    m.keys.iter().for_each(|x| mmx_drop(*x));
                }
                if m.heap == 1 {
                    m.vals.iter().for_each(|x| mmx_drop(*x));
                }
            }
            _ => drop(Box::from_raw(p as *mut DecObj)),
        }
    }
}

fn dup_if(heap: bool, v: V) -> V {
    if heap {
        mmx_dup(v);
    }
    v
}

// ---------- panics ----------

fn panic_msg(msg: &str) -> ! {
    let _ = std::io::stdout().flush();
    eprintln!("mmx: {msg}");
    std::process::exit(101);
}

#[no_mangle]
pub extern "C" fn mmx_panic(code: i64) -> ! {
    panic_msg(match code {
        1 => "int overflow (beyond ±(2^53-1))",
        2 => "division by zero in intDiv",
        3 => "remainder by zero (%)",
        4 => "unreachable switch case",
        _ => "out of memory",
    })
}

// ---------- records built by the runtime (Option, Result, Json) ----------

/// FNV-1a of the sorted field names joined by NUL; must match the compiler.
fn shape(names: &[&str]) -> i64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for (i, n) in names.iter().enumerate() {
        if i > 0 {
            h ^= 0;
            h = h.wrapping_mul(0x100_0000_01b3);
        }
        for b in n.bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x100_0000_01b3);
        }
    }
    (h & 0x7fff_ffff_ffff_ffff) as i64
}

/// A record from (name, value, is-heap) in sorted name order.
fn record(fields: &[(&str, V, bool)]) -> V {
    let names: Vec<&str> = fields.iter().map(|f| f.0).collect();
    let mask = fields.iter().enumerate().filter(|(_, f)| f.2).map(|(i, _)| 1i64 << i).sum();
    let p = mmx_alloc(fields.len() as i64, mask, shape(&names));
    for (i, f) in fields.iter().enumerate() {
        set_field(p, i, f.1);
    }
    p
}

thread_local! {
    static LITS: std::cell::RefCell<HashMap<&'static str, V>> = std::cell::RefCell::new(HashMap::new());
}

/// An immortal string for a runtime literal.
fn lit(s: &'static str) -> V {
    LITS.with(|m| *m.borrow_mut().entry(s).or_insert_with(|| immortal(s.to_string())))
}

fn immortal(s: String) -> V {
    Box::into_raw(Box::new(StrObj { h: Head { rc: -1, tag: T_STR }, s })) as V
}

fn some(v: V, heap: bool) -> V {
    record(&[("kind", lit("some"), true), ("value", v, heap)])
}

fn none() -> V {
    record(&[("kind", lit("none"), true)])
}

fn ok(v: V, heap: bool) -> V {
    record(&[("kind", lit("ok"), true), ("value", v, heap)])
}

fn err(e: V, heap: bool) -> V {
    record(&[("error", e, heap), ("kind", lit("err"), true)])
}

// ---------- strings ----------

fn s<'a>(p: V) -> &'a str {
    // SAFETY: p is a live string.
    unsafe { &(*(p as *const StrObj)).s }
}

fn new_str(s: String) -> V {
    new_obj(StrObj { h: Head { rc: 1, tag: T_STR }, s })
}

fn bytes<'a>(ptr: V, len: i64) -> &'a str {
    // SAFETY: the compiler passes UTF-8 literal bytes it emitted.
    unsafe { std::str::from_utf8_unchecked(std::slice::from_raw_parts(ptr as *const u8, len as usize)) }
}

#[no_mangle]
pub extern "C" fn mmx_str_static(ptr: V, len: i64) -> V {
    immortal(bytes(ptr, len).to_string())
}

#[no_mangle]
pub extern "C" fn mmx_str_eq(a: V, b: V) -> i64 {
    i64::from(a == b || s(a) == s(b))
}

#[no_mangle]
pub extern "C" fn mmx_str_concat(a: V, b: V) -> V {
    new_str(format!("{}{}", s(a), s(b)))
}

/// A new, empty string to append to (the compiler owns it alone while building a template).
#[no_mangle]
pub extern "C" fn mmx_sb_new() -> V {
    new_str(String::new())
}

fn sb<'a>(p: V) -> &'a mut String {
    // SAFETY: the builder is a fresh string with a single owner.
    unsafe { &mut (*(p as *mut StrObj)).s }
}

#[no_mangle]
pub extern "C" fn mmx_sb_str(b: V, x: V) {
    sb(b).push_str(s(x));
}

#[no_mangle]
pub extern "C" fn mmx_sb_lit(b: V, ptr: V, len: i64) {
    sb(b).push_str(bytes(ptr, len));
}

#[no_mangle]
pub extern "C" fn mmx_sb_int(b: V, x: i64) {
    sb(b).push_str(&x.to_string());
}

#[no_mangle]
pub extern "C" fn mmx_sb_float(b: V, x: i64) {
    sb(b).push_str(&js_num(f64::from_bits(x as u64)));
}

#[no_mangle]
pub extern "C" fn mmx_sb_bool(b: V, x: i64) {
    sb(b).push_str(if x != 0 { "true" } else { "false" });
}

#[no_mangle]
pub extern "C" fn mmx_sb_dec(b: V, x: V) {
    sb(b).push_str(&dec_text(x));
}

/// JS `Number.prototype.toString()`.
fn js_num(x: f64) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    if x == 0.0 {
        return "0".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Infinity".into() } else { "-Infinity".into() };
    }
    let e = format!("{:e}", x.abs());
    let (mant, exp) = e.split_once('e').unwrap_or((&e, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    let digits: String = mant.chars().filter(|c| *c != '.').collect();
    let k = digits.len() as i32;
    let n = exp + 1;
    let body = if k <= n && n <= 21 {
        format!("{digits}{}", "0".repeat((n - k) as usize))
    } else if 0 < n && n <= 21 {
        format!("{}.{}", &digits[..n as usize], &digits[n as usize..])
    } else if -6 < n && n <= 0 {
        format!("0.{}{digits}", "0".repeat((-n) as usize))
    } else {
        let e = n - 1;
        let sign = if e >= 0 { '+' } else { '-' };
        if k == 1 {
            format!("{digits}e{sign}{}", e.abs())
        } else {
            format!("{}.{}e{sign}{}", &digits[..1], &digits[1..], e.abs())
        }
    };
    if x < 0.0 {
        format!("-{body}")
    } else {
        body
    }
}

/// JS `String.prototype.trim` whitespace: WhiteSpace and LineTerminator.
fn js_space(c: char) -> bool {
    matches!(
        c,
        '\u{9}' | '\u{a}' | '\u{b}' | '\u{c}' | '\u{d}' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}'
    )
}

#[no_mangle]
pub extern "C" fn mmx_str_trim(a: V) -> V {
    new_str(s(a).trim_matches(js_space).to_string())
}

#[no_mangle]
pub extern "C" fn mmx_str_lower(a: V) -> V {
    new_str(s(a).to_lowercase())
}

#[no_mangle]
pub extern "C" fn mmx_str_upper(a: V) -> V {
    new_str(s(a).to_uppercase())
}

#[no_mangle]
pub extern "C" fn mmx_str_starts(a: V, b: V) -> i64 {
    i64::from(s(a).starts_with(s(b)))
}

#[no_mangle]
pub extern "C" fn mmx_str_ends(a: V, b: V) -> i64 {
    i64::from(s(a).ends_with(s(b)))
}

#[no_mangle]
pub extern "C" fn mmx_str_includes(a: V, b: V) -> i64 {
    i64::from(s(a).contains(s(b)))
}

fn str_array(items: Vec<String>) -> V {
    new_arr(1, items.into_iter().map(new_str).collect())
}

/// JS `split` with a string separator (an empty separator splits into code points).
#[no_mangle]
pub extern "C" fn mmx_str_split(a: V, sep: V) -> V {
    let (x, p) = (s(a), s(sep));
    if p.is_empty() {
        return str_array(x.chars().map(String::from).collect());
    }
    str_array(x.split(p).map(String::from).collect())
}

/// JS `replaceAll(string, string)`, including the `$$`, `$&`, `` $` ``, `$'` replacement patterns.
#[no_mangle]
pub extern "C" fn mmx_str_replace_all(a: V, from: V, to: V) -> V {
    let (x, f, t) = (s(a), s(from), s(to));
    let mut positions = Vec::new();
    if f.is_empty() {
        positions.extend(x.char_indices().map(|(i, _)| i));
        positions.push(x.len());
    } else {
        let mut i = 0;
        while let Some(j) = x[i..].find(f) {
            positions.push(i + j);
            i += j + f.len();
        }
    }
    let mut out = String::new();
    let mut last = 0;
    for pos in positions {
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
    new_str(out)
}

#[no_mangle]
pub extern "C" fn mmx_str_len(a: V) -> i64 {
    s(a).chars().count() as i64
}

#[no_mangle]
pub extern "C" fn mmx_str_chars(a: V) -> V {
    str_array(s(a).chars().map(String::from).collect())
}

#[no_mangle]
pub extern "C" fn mmx_str_compare(a: V, b: V) -> i64 {
    match s(a).cmp(s(b)) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    }
}

#[no_mangle]
pub extern "C" fn mmx_str_strip_prefix(a: V, p: V) -> V {
    match s(a).strip_prefix(s(p)) {
        Some(r) => some(new_str(r.to_string()), true),
        None => none(),
    }
}

#[no_mangle]
pub extern "C" fn mmx_str_strip_suffix(a: V, p: V) -> V {
    match s(a).strip_suffix(s(p)) {
        Some(r) => some(new_str(r.to_string()), true),
        None => none(),
    }
}

#[no_mangle]
pub extern "C" fn mmx_str_slice(a: V, start: i64, end: i64) -> V {
    let cs: Vec<char> = s(a).chars().collect();
    let n = cs.len() as i64;
    let from = start.clamp(0, n);
    let to = end.clamp(from, n);
    new_str(cs[from as usize..to as usize].iter().collect())
}

fn is_digits(x: &str) -> bool {
    !x.is_empty() && x.bytes().all(|b| b.is_ascii_digit())
}

#[no_mangle]
pub extern "C" fn mmx_to_int(a: V) -> V {
    let x = s(a);
    if !is_digits(x.strip_prefix('-').unwrap_or(x)) {
        return none();
    }
    let f: f64 = x.parse().unwrap_or(f64::NAN);
    if f.fract() == 0.0 && f.abs() <= INT_MAX as f64 {
        some(f as i64, false)
    } else {
        none()
    }
}

/// `str.toFloat`: `-?\d+(\.\d+)?([eE][+-]?\d+)?` only.
#[no_mangle]
pub extern "C" fn mmx_str_to_float(a: V) -> V {
    let x = s(a);
    let body = x.strip_prefix('-').unwrap_or(x);
    let (num, exp) = match body.find(['e', 'E']) {
        Some(i) => (&body[..i], Some(&body[i + 1..])),
        None => (body, None),
    };
    let (int, frac) = match num.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (num, None),
    };
    let exp_ok = exp.is_none_or(|e| is_digits(e.strip_prefix(['+', '-']).unwrap_or(e)));
    if !is_digits(int) || !frac.is_none_or(is_digits) || !exp_ok {
        return none();
    }
    let v: f64 = x.parse().unwrap_or(f64::NAN);
    if v.is_finite() {
        some((if v == 0.0 { 0.0f64 } else { v }).to_bits() as i64, false)
    } else {
        none()
    }
}

#[no_mangle]
pub extern "C" fn mmx_str_from_int(n: i64) -> V {
    new_str(n.to_string())
}

#[no_mangle]
pub extern "C" fn mmx_str_from_float(x: i64) -> V {
    new_str(js_num(f64::from_bits(x as u64)))
}

#[no_mangle]
pub extern "C" fn mmx_float_to_int(x: i64) -> V {
    let f = f64::from_bits(x as u64);
    if f.is_finite() && f.fract() == 0.0 && f.abs() <= INT_MAX as f64 {
        some(f as i64, false)
    } else {
        none()
    }
}

/// JS `%` on numbers.
#[no_mangle]
pub extern "C" fn mmx_fmod(a: i64, b: i64) -> i64 {
    (f64::from_bits(a as u64) % f64::from_bits(b as u64)).to_bits() as i64
}

#[no_mangle]
pub extern "C" fn mmx_note_reuse() {
    REUSED.fetch_add(1, Ordering::Relaxed);
}

// ---------- decimal (exact; i128 units, beyond that the program stops) ----------

fn d<'a>(p: V) -> &'a DecObj {
    // SAFETY: p is a live decimal.
    unsafe { &*(p as *const DecObj) }
}

fn new_dec(units: i128, scale: i64) -> V {
    new_obj(DecObj { h: Head { rc: 1, tag: T_DEC }, units, scale })
}

fn pow10(n: i64) -> i128 {
    10i128.checked_pow(n as u32).unwrap_or_else(|| panic_msg("decimal out of range (native)"))
}

fn checked(x: Option<i128>) -> i128 {
    x.unwrap_or_else(|| panic_msg("decimal out of range (native)"))
}

fn align(a: &DecObj, b: &DecObj) -> (i128, i128, i64) {
    let sc = a.scale.max(b.scale);
    (checked(a.units.checked_mul(pow10(sc - a.scale))), checked(b.units.checked_mul(pow10(sc - b.scale))), sc)
}

fn parse_dec(x: &str) -> Option<(i128, i64)> {
    let neg = x.starts_with('-');
    let body = x.strip_prefix('-').unwrap_or(x);
    let (int, frac) = match body.split_once('.') {
        Some((i, f)) => (i, f),
        None => (body, ""),
    };
    if !is_digits(int) || (body.contains('.') && !is_digits(frac)) {
        return None;
    }
    let units: i128 = format!("{int}{frac}").parse().unwrap_or_else(|_| panic_msg("decimal out of range (native)"));
    Some((if neg { -units } else { units }, frac.len() as i64))
}

fn dec_text(p: V) -> String {
    let x = d(p);
    let neg = x.units < 0;
    let digits = format!("{:0>width$}", x.units.unsigned_abs(), width = x.scale as usize + 1);
    let cut = digits.len() - x.scale as usize;
    let frac = if x.scale > 0 { format!(".{}", &digits[cut..]) } else { String::new() };
    format!("{}{}{frac}", if neg { "-" } else { "" }, &digits[..cut])
}

#[no_mangle]
pub extern "C" fn mmx_dec_parse(a: V) -> V {
    match parse_dec(s(a)) {
        Some((u, sc)) => some(new_dec(u, sc), true),
        None => none(),
    }
}

#[no_mangle]
pub extern "C" fn mmx_dec_lit(a: V) -> V {
    match parse_dec(s(a)) {
        Some((u, sc)) => new_dec(u, sc),
        None => panic_msg(&format!("bad decimal literal {}", s(a))),
    }
}

#[no_mangle]
pub extern "C" fn mmx_dec_from_int(n: i64) -> V {
    new_dec(i128::from(n), 0)
}

#[no_mangle]
pub extern "C" fn mmx_dec_add(a: V, b: V) -> V {
    let (x, y, sc) = align(d(a), d(b));
    new_dec(checked(x.checked_add(y)), sc)
}

#[no_mangle]
pub extern "C" fn mmx_dec_sub(a: V, b: V) -> V {
    let (x, y, sc) = align(d(a), d(b));
    new_dec(checked(x.checked_sub(y)), sc)
}

#[no_mangle]
pub extern "C" fn mmx_dec_mul(a: V, b: V) -> V {
    let (x, y) = (d(a), d(b));
    new_dec(checked(x.units.checked_mul(y.units)), x.scale + y.scale)
}

#[no_mangle]
pub extern "C" fn mmx_dec_cmp(a: V, b: V) -> i64 {
    let (x, y, _) = align(d(a), d(b));
    match x.cmp(&y) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    }
}

#[no_mangle]
pub extern "C" fn mmx_dec_to_string(a: V) -> V {
    new_str(dec_text(a))
}

// ---------- arrays ----------

fn arr<'a>(p: V) -> &'a mut ArrObj {
    // SAFETY: p is a live array; callers only mutate arrays they own alone.
    unsafe { &mut *(p as *mut ArrObj) }
}

fn new_arr(heap: i64, v: Vec<V>) -> V {
    new_obj(ArrObj { h: Head { rc: 1, tag: T_ARR }, heap, v })
}

#[no_mangle]
pub extern "C" fn mmx_arr_new(heap: i64) -> V {
    new_arr(heap, Vec::new())
}

#[no_mangle]
pub extern "C" fn mmx_arr_len(a: V) -> i64 {
    arr(a).v.len() as i64
}

/// Element `i` (in range), borrowed.
#[no_mangle]
pub extern "C" fn mmx_arr_get(a: V, i: i64) -> V {
    arr(a).v[i as usize]
}

/// Consumes `a`: the same array when it is the only reference (reused), else a copy.
fn unique_arr(a: V) -> V {
    if rc(a) == 1 {
        REUSED.fetch_add(1, Ordering::Relaxed);
        return a;
    }
    let o = arr(a);
    let v: Vec<V> = o.v.iter().map(|x| dup_if(o.heap == 1, *x)).collect();
    let copy = new_arr(o.heap, v);
    mmx_drop(a);
    copy
}

/// Consumes `a` and `x`.
#[no_mangle]
pub extern "C" fn mmx_arr_push(a: V, x: V) -> V {
    let a = unique_arr(a);
    arr(a).v.push(x);
    a
}

/// Consumes `a`; borrows `b`.
#[no_mangle]
pub extern "C" fn mmx_arr_extend(a: V, b: V) -> V {
    let a = unique_arr(a);
    let (heap, items) = (arr(b).heap == 1, arr(b).v.clone());
    arr(a).v.extend(items.into_iter().map(|x| dup_if(heap, x)));
    a
}

/// `xs[i]` / `list.get`: `Option<T>`.
#[no_mangle]
pub extern "C" fn mmx_arr_at(a: V, i: i64) -> V {
    let o = arr(a);
    match o.v.get(i as usize) {
        Some(x) if i >= 0 => some(dup_if(o.heap == 1, *x), o.heap == 1),
        _ => none(),
    }
}

/// `list.set`: consumes `a` and `x`; `none()` when `i` is out of range.
#[no_mangle]
pub extern "C" fn mmx_arr_set(a: V, i: i64, x: V) -> V {
    let n = arr(a).v.len() as i64;
    let heap = arr(a).heap == 1;
    if i < 0 || i >= n {
        if heap {
            mmx_drop(x);
        }
        mmx_drop(a);
        return none();
    }
    let a = unique_arr(a);
    let old = std::mem::replace(&mut arr(a).v[i as usize], x);
    if heap {
        mmx_drop(old);
    }
    some(a, true)
}

/// JS `slice(start, end)` (negative positions count from the end).
#[no_mangle]
pub extern "C" fn mmx_arr_slice(a: V, start: i64, end: i64) -> V {
    let o = arr(a);
    let n = o.v.len() as i64;
    let rel = |x: i64| if x < 0 { (n + x).max(0) } else { x.min(n) };
    let (from, to) = (rel(start), rel(end));
    let v = if from < to { o.v[from as usize..to as usize].iter().map(|x| dup_if(o.heap == 1, *x)).collect() } else { Vec::new() };
    new_arr(o.heap, v)
}

/// A copy to sort in place (the compiler's merge sort), elements dup'd.
#[no_mangle]
pub extern "C" fn mmx_arr_copy(a: V) -> V {
    let o = arr(a);
    new_arr(o.heap, o.v.iter().map(|x| dup_if(o.heap == 1, *x)).collect())
}

/// Overwrites element `i` without touching reference counts (sorting moves values).
#[no_mangle]
pub extern "C" fn mmx_arr_put(a: V, i: i64, x: V) {
    arr(a).v[i as usize] = x;
}

#[no_mangle]
pub extern "C" fn mmx_arr_join(a: V, sep: V) -> V {
    let items: Vec<&str> = arr(a).v.iter().map(|x| s(*x)).collect();
    new_str(items.join(s(sep)))
}

/// `includes` on primitives: kind 0 raw bits, 1 float, 2 string.
#[no_mangle]
pub extern "C" fn mmx_arr_includes(a: V, x: V, kind: i64) -> i64 {
    i64::from(arr(a).v.iter().any(|y| match kind {
        1 => f64::from_bits(*y as u64) == f64::from_bits(x as u64) || (f64::from_bits(*y as u64).is_nan() && f64::from_bits(x as u64).is_nan()),
        2 => s(*y) == s(x),
        _ => *y == x,
    }))
}

#[no_mangle]
pub extern "C" fn mmx_range(a: i64, b: i64) -> V {
    new_arr(0, if a < b { (a..b).collect() } else { Vec::new() })
}

// ---------- maps (insertion order) ----------

fn map<'a>(p: V) -> &'a mut MapObj {
    // SAFETY: p is a live Map; callers only mutate maps they own alone.
    unsafe { &mut *(p as *mut MapObj) }
}

#[no_mangle]
pub extern "C" fn mmx_map_new(skeys: i64, heap: i64) -> V {
    new_obj(MapObj {
        h: Head { rc: 1, tag: T_MAP },
        skeys,
        heap,
        keys: Vec::new(),
        vals: Vec::new(),
        ints: HashMap::new(),
        strs: HashMap::new(),
    })
}

fn map_find(m: &MapObj, k: V) -> Option<usize> {
    if m.skeys == 1 {
        m.strs.get(s(k)).copied()
    } else {
        m.ints.get(&k).copied()
    }
}

/// Consumes `m`, `k` and `v`.
#[no_mangle]
pub extern "C" fn mmx_map_set(m: V, k: V, v: V) -> V {
    let m = if rc(m) == 1 {
        REUSED.fetch_add(1, Ordering::Relaxed);
        m
    } else {
        let o = map(m);
        let copy = mmx_map_new(o.skeys, o.heap);
        for i in 0..o.keys.len() {
            let (k, v) = (dup_if(o.skeys == 1, o.keys[i]), dup_if(o.heap == 1, o.vals[i]));
            map_insert(copy, k, v);
        }
        mmx_drop(m);
        copy
    };
    map_insert(m, k, v);
    m
}

fn map_insert(m: V, k: V, v: V) {
    let o = map(m);
    match map_find(o, k) {
        Some(i) => {
            if o.skeys == 1 {
                mmx_drop(k);
            }
            let old = std::mem::replace(&mut o.vals[i], v);
            if o.heap == 1 {
                mmx_drop(old);
            }
        }
        None => {
            let i = o.keys.len();
            if o.skeys == 1 {
                o.strs.insert(s(k).to_string(), i);
            } else {
                o.ints.insert(k, i);
            }
            o.keys.push(k);
            o.vals.push(v);
        }
    }
}

#[no_mangle]
pub extern "C" fn mmx_map_get(m: V, k: V) -> V {
    let o = map(m);
    match map_find(o, k) {
        Some(i) => some(dup_if(o.heap == 1, o.vals[i]), o.heap == 1),
        None => none(),
    }
}

#[no_mangle]
pub extern "C" fn mmx_map_has(m: V, k: V) -> i64 {
    i64::from(map_find(map(m), k).is_some())
}

#[no_mangle]
pub extern "C" fn mmx_map_len(m: V) -> i64 {
    map(m).keys.len() as i64
}

/// Key / value `i`, borrowed.
#[no_mangle]
pub extern "C" fn mmx_map_key(m: V, i: i64) -> V {
    map(m).keys[i as usize]
}

#[no_mangle]
pub extern "C" fn mmx_map_val(m: V, i: i64) -> V {
    map(m).vals[i as usize]
}

#[no_mangle]
pub extern "C" fn mmx_map_keys(m: V) -> V {
    let o = map(m);
    new_arr(o.skeys, o.keys.iter().map(|k| dup_if(o.skeys == 1, *k)).collect())
}

#[no_mangle]
pub extern "C" fn mmx_map_values(m: V) -> V {
    let o = map(m);
    new_arr(o.heap, o.vals.iter().map(|v| dup_if(o.heap == 1, *v)).collect())
}

// ---------- type descriptions (equals, json.encode) ----------
// i int, b boolean, f float, s string, d decimal, aT array, mKV Map,
// r<n>: then n × <len>:<name>T record (sorted), u<n>: then n variants, R<k>: named type k.
// The whole description is `T` followed by `|T` for each named type.

#[derive(Clone)]
enum D {
    Int,
    Bool,
    Float,
    Str,
    Dec,
    Arr(Box<D>),
    Map(Box<D>, Box<D>),
    Rec(Vec<(String, D)>, i64),
    Union(Vec<D>),
    Ref(usize),
}

struct Descs {
    main: D,
    defs: Vec<D>,
}

fn parse_num(b: &[u8], i: &mut usize) -> usize {
    let mut n = 0;
    while *i < b.len() && b[*i].is_ascii_digit() {
        n = n * 10 + usize::from(b[*i] - b'0');
        *i += 1;
    }
    *i += 1; // ':'
    n
}

fn parse_d(b: &[u8], i: &mut usize) -> D {
    let c = b[*i];
    *i += 1;
    match c {
        b'i' => D::Int,
        b'b' => D::Bool,
        b'f' => D::Float,
        b's' => D::Str,
        b'd' => D::Dec,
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
        b'u' => {
            let n = parse_num(b, i);
            D::Union((0..n).map(|_| parse_d(b, i)).collect())
        }
        _ => D::Ref(parse_num(b, i)),
    }
}

thread_local! {
    static DESCS: std::cell::RefCell<HashMap<V, std::rc::Rc<Descs>>> = std::cell::RefCell::new(HashMap::new());
}

fn descs(ptr: V, len: i64) -> std::rc::Rc<Descs> {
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

fn deref<'a>(t: &'a D, ds: &'a Descs) -> &'a D {
    match t {
        D::Ref(k) => deref(&ds.defs[*k], ds),
        _ => t,
    }
}

/// The variant of a union that a value is.
fn variant<'a>(vs: &'a [D], v: V, ds: &'a Descs) -> &'a D {
    for x in vs {
        match deref(x, ds) {
            D::Rec(_, sh) if tag(v) == T_REC && rec_shape(v) == *sh => return x,
            D::Str if tag(v) == T_STR => return x,
            _ => {}
        }
    }
    panic_msg("value matches no union variant")
}

fn heap(t: &D, ds: &Descs) -> bool {
    !matches!(deref(t, ds), D::Int | D::Bool | D::Float)
}

fn eq(a: V, b: V, t: &D, ds: &Descs) -> bool {
    match deref(t, ds) {
        D::Int | D::Bool => a == b,
        D::Float => f64::from_bits(a as u64) == f64::from_bits(b as u64),
        D::Str => s(a) == s(b),
        D::Dec => mmx_dec_cmp(a, b) == 0,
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
        D::Union(vs) => {
            if tag(a) != tag(b) || (tag(a) == T_REC && rec_shape(a) != rec_shape(b)) {
                return false;
            }
            eq(a, b, variant(vs, a, ds), ds)
        }
        D::Ref(_) => false,
    }
}

#[no_mangle]
pub extern "C" fn mmx_equals(a: V, b: V, ptr: V, len: i64) -> i64 {
    let ds = descs(ptr, len);
    i64::from(eq(a, b, &ds.main, &ds))
}

// ---------- JSON ----------
// Json = {kind:"null"} | {kind:"bool",value} | {kind:"number",value} | {kind:"string",value}
//      | {items,kind:"array"} | {fields,kind:"object"}

fn j_null() -> V {
    record(&[("kind", lit("null"), true)])
}
fn j_bool(b: bool) -> V {
    record(&[("kind", lit("bool"), true), ("value", i64::from(b), false)])
}
fn j_num(x: f64) -> V {
    record(&[("kind", lit("number"), true), ("value", x.to_bits() as i64, false)])
}
fn j_str(x: V) -> V {
    record(&[("kind", lit("string"), true), ("value", x, true)])
}
fn j_arr(items: Vec<V>) -> V {
    record(&[("items", new_arr(1, items), true), ("kind", lit("array"), true)])
}
/// An object from (key, Json) pairs in JS property order: array-index keys ascending first.
fn j_obj(pairs: Vec<(String, V)>) -> V {
    let m = mmx_map_new(1, 1);
    for (k, v) in js_order(pairs) {
        map_insert(m, new_str(k), v);
    }
    record(&[("fields", m, true), ("kind", lit("object"), true)])
}

fn array_index(k: &str) -> Option<u32> {
    let n: u32 = k.parse().ok()?;
    (n.to_string() == k && n != u32::MAX).then_some(n)
}

/// JS own-property order; a repeated key keeps its first position and its last value.
fn js_order(pairs: Vec<(String, V)>) -> Vec<(String, V)> {
    let mut out: Vec<(String, V)> = Vec::new();
    for (k, v) in pairs {
        if let Some(slot) = out.iter_mut().find(|p| p.0 == k) {
            mmx_drop(std::mem::replace(&mut slot.1, v));
        } else {
            out.push((k, v));
        }
    }
    let (mut idx, rest): (Vec<_>, Vec<_>) = out.into_iter().partition(|p| array_index(&p.0).is_some());
    idx.sort_by_key(|p| array_index(&p.0));
    idx.extend(rest);
    idx
}

fn encode(v: V, t: &D, ds: &Descs) -> V {
    match deref(t, ds) {
        D::Int => j_num(v as f64),
        D::Float => j_num(f64::from_bits(v as u64)),
        D::Bool => j_bool(v != 0),
        D::Str => {
            mmx_dup(v);
            j_str(v)
        }
        D::Dec => j_str(new_str(dec_text(v))),
        D::Arr(e) => j_arr(arr(v).v.iter().map(|x| encode(*x, e, ds)).collect()),
        D::Map(_, vt) => {
            let o = map(v);
            let pairs = (0..o.keys.len())
                .map(|i| {
                    let k = if o.skeys == 1 { s(o.keys[i]).to_string() } else { o.keys[i].to_string() };
                    (k, encode(o.vals[i], vt, ds))
                })
                .collect();
            j_obj(pairs)
        }
        D::Rec(fs, _) => {
            j_obj(fs.iter().enumerate().map(|(i, (n, ft))| (n.clone(), encode(field(v, i), ft, ds))).collect())
        }
        D::Union(vs) => encode(v, variant(vs, v, ds), ds),
        D::Ref(_) => panic_msg("cannot convert to JSON"),
    }
}

#[no_mangle]
pub extern "C" fn mmx_json_encode(v: V, ptr: V, len: i64) -> V {
    let ds = descs(ptr, len);
    encode(v, &ds.main, &ds)
}

fn j_kind(j: V) -> &'static str {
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

fn quote_json(x: &str, out: &mut String) {
    out.push('"');
    for c in x.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

fn stringify(j: V, out: &mut String) {
    match j_kind(j) {
        "null" => out.push_str("null"),
        "bool" => out.push_str(if field(j, 1) != 0 { "true" } else { "false" }),
        "number" => {
            let x = f64::from_bits(field(j, 1) as u64);
            out.push_str(&if x.is_finite() { js_num(x) } else { "null".into() });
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
            let mut idx: Vec<usize> = (0..m.keys.len()).collect();
            let (mut a, b): (Vec<usize>, Vec<usize>) = idx.drain(..).partition(|i| array_index(s(m.keys[*i])).is_some());
            a.sort_by_key(|i| array_index(s(m.keys[*i])));
            out.push('{');
            for (n, i) in a.into_iter().chain(b).enumerate() {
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
pub extern "C" fn mmx_json_stringify(j: V) -> V {
    let mut out = String::new();
    stringify(j, &mut out);
    new_str(out)
}

struct JP<'a> {
    b: &'a [u8],
    i: usize,
}

impl JP<'_> {
    fn ws(&mut self) {
        while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\t' | b'\n' | b'\r') {
            self.i += 1;
        }
    }
    fn eat(&mut self, w: &str) -> Option<()> {
        if self.b[self.i..].starts_with(w.as_bytes()) {
            self.i += w.len();
            Some(())
        } else {
            None
        }
    }
    fn value(&mut self) -> Option<V> {
        self.ws();
        let c = *self.b.get(self.i)?;
        match c {
            b'n' => self.eat("null").map(|_| j_null()),
            b't' => self.eat("true").map(|_| j_bool(true)),
            b'f' => self.eat("false").map(|_| j_bool(false)),
            b'"' => self.string().map(|x| j_str(new_str(x))),
            b'[' => {
                self.i += 1;
                let mut items = Vec::new();
                self.ws();
                if self.eat("]").is_some() {
                    return Some(j_arr(items));
                }
                loop {
                    match self.value() {
                        Some(v) => items.push(v),
                        None => {
                            items.into_iter().for_each(|x| mmx_drop(x));
                            return None;
                        }
                    }
                    self.ws();
                    if self.eat(",").is_some() {
                        continue;
                    }
                    if self.eat("]").is_some() {
                        return Some(j_arr(items));
                    }
                    items.into_iter().for_each(|x| mmx_drop(x));
                    return None;
                }
            }
            b'{' => {
                self.i += 1;
                let mut pairs: Vec<(String, V)> = Vec::new();
                self.ws();
                if self.eat("}").is_some() {
                    return Some(j_obj(pairs));
                }
                loop {
                    self.ws();
                    let k = if self.b.get(self.i) == Some(&b'"') { self.string() } else { None };
                    self.ws();
                    let v = match (k, self.eat(":")) {
                        (Some(k), Some(())) => self.value().map(|v| (k, v)),
                        _ => None,
                    };
                    match v {
                        Some(p) => pairs.push(p),
                        None => {
                            pairs.into_iter().for_each(|p| mmx_drop(p.1));
                            return None;
                        }
                    }
                    self.ws();
                    if self.eat(",").is_some() {
                        continue;
                    }
                    if self.eat("}").is_some() {
                        return Some(j_obj(pairs));
                    }
                    pairs.into_iter().for_each(|p| mmx_drop(p.1));
                    return None;
                }
            }
            _ => self.number().map(j_num),
        }
    }
    fn number(&mut self) -> Option<f64> {
        let start = self.i;
        let digits = |p: &mut Self| {
            let s = p.i;
            while p.i < p.b.len() && p.b[p.i].is_ascii_digit() {
                p.i += 1;
            }
            p.i - s
        };
        let _ = self.eat("-");
        if self.eat("0").is_none() && digits(self) == 0 {
            return None;
        }
        if self.eat(".").is_some() && digits(self) == 0 {
            return None;
        }
        if self.eat("e").is_some() || self.eat("E").is_some() {
            if self.eat("+").is_none() {
                let _ = self.eat("-");
            }
            if digits(self) == 0 {
                return None;
            }
        }
        std::str::from_utf8(&self.b[start..self.i]).ok()?.parse().ok()
    }
    fn hex4(&mut self) -> Option<u32> {
        let h = std::str::from_utf8(self.b.get(self.i..self.i + 4)?).ok()?;
        self.i += 4;
        u32::from_str_radix(h, 16).ok()
    }
    fn string(&mut self) -> Option<String> {
        self.i += 1;
        let mut out = String::new();
        loop {
            let c = *self.b.get(self.i)?;
            self.i += 1;
            match c {
                b'"' => return Some(out),
                b'\\' => {
                    let e = *self.b.get(self.i)?;
                    self.i += 1;
                    match e {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let mut u = self.hex4()?;
                            if (0xd800..0xdc00).contains(&u) && self.eat("\\u").is_some() {
                                let lo = self.hex4()?;
                                u = 0x10000 + ((u - 0xd800) << 10) + (lo.wrapping_sub(0xdc00) & 0x3ff);
                            }
                            out.push(char::from_u32(u).unwrap_or('\u{fffd}'));
                        }
                        _ => return None,
                    }
                }
                c if c < 0x20 => return None,
                _ => {
                    let start = self.i - 1;
                    let len = match c {
                        0..=0x7f => 1,
                        0xc0..=0xdf => 2,
                        0xe0..=0xef => 3,
                        _ => 4,
                    };
                    self.i = start + len;
                    out.push_str(std::str::from_utf8(self.b.get(start..self.i)?).ok()?);
                }
            }
        }
    }
}

#[no_mangle]
pub extern "C" fn mmx_json_parse(a: V) -> V {
    let mut p = JP { b: s(a).as_bytes(), i: 0 };
    match p.value() {
        Some(v) => {
            p.ws();
            if p.i == p.b.len() {
                ok(v, true)
            } else {
                mmx_drop(v);
                err(new_str("invalid JSON".into()), true)
            }
        }
        None => err(new_str("invalid JSON".into()), true),
    }
}

#[no_mangle]
pub extern "C" fn mmx_json_get(j: V, key: V) -> V {
    if j_kind(j) == "object" {
        mmx_map_get(field(j, 0), key)
    } else {
        none()
    }
}

// ---------- capabilities ----------

/// TS `outsideRoot`: absolute paths, drive letters and `..` segments leave the working folder.
fn outside_root(p: &str) -> bool {
    let b = p.as_bytes();
    p.starts_with('/')
        || p.starts_with('\\')
        || (b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':')
        || p.split(['/', '\\']).any(|seg| seg == "..")
}

fn fs_err(code: &'static str) -> V {
    err(lit(code), true)
}

#[no_mangle]
pub extern "C" fn mmx_fs_read(_fs: V, path: V) -> V {
    let p = s(path);
    if outside_root(p) {
        return fs_err("OUTSIDE_ROOT");
    }
    let full = std::path::Path::new(p);
    if !full.exists() || full.is_dir() {
        return fs_err("NOT_FOUND");
    }
    match std::fs::read_to_string(full) {
        Ok(t) => ok(new_str(t), true),
        Err(_) => fs_err("IO_ERROR"),
    }
}

#[no_mangle]
pub extern "C" fn mmx_fs_write(_fs: V, path: V, text: V) -> V {
    let p = s(path);
    if outside_root(p) {
        return fs_err("OUTSIDE_ROOT");
    }
    let full = std::path::Path::new(p);
    let made = match full.parent() {
        Some(d) if !d.as_os_str().is_empty() => std::fs::create_dir_all(d),
        _ => Ok(()),
    };
    match made.and_then(|_| std::fs::write(full, s(text))) {
        Ok(()) => ok(s(text).chars().count() as i64, false),
        Err(_) => fs_err("IO_ERROR"),
    }
}

fn walk(abs: &std::path::Path, rel: &str, out: &mut Vec<String>) {
    let Ok(rd) = std::fs::read_dir(abs) else { return };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let child = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
        match e.file_type() {
            Ok(t) if t.is_dir() => walk(&e.path(), &child, out),
            Ok(t) if t.is_file() => out.push(child),
            _ => {}
        }
    }
}

#[no_mangle]
pub extern "C" fn mmx_fs_list(_fs: V, dir: V) -> V {
    let p = s(dir);
    if outside_root(p) {
        return fs_err("OUTSIDE_ROOT");
    }
    let full = std::path::Path::new(if p.is_empty() { "." } else { p });
    if !full.exists() {
        return fs_err("NOT_FOUND");
    }
    if !full.is_dir() {
        return fs_err("NOT_A_DIR");
    }
    let mut out = Vec::new();
    walk(full, "", &mut out);
    out.sort();
    ok(str_array(out), true)
}

#[no_mangle]
pub extern "C" fn mmx_clock_now(_c: V) -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// A version-4 UUID from the operating system's hash seed and the clock.
#[no_mangle]
pub extern "C" fn mmx_rand_uuid(_r: V) -> V {
    use std::hash::{BuildHasher, Hasher};
    let mut bytes = [0u8; 16];
    for (i, chunk) in bytes.chunks_mut(8).enumerate() {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_i64(mmx_clock_now(0));
        h.write_usize(i);
        chunk.copy_from_slice(&h.finish().to_le_bytes());
    }
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    new_str(format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..]))
}

/// TS `parseArgv`: `--name value` / `--name=value` flags, the rest positional.
#[no_mangle]
pub extern "C" fn mmx_cli(_argc: i64, _argv: i64) -> V {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let args = mmx_arr_new(1);
    let flags = mmx_map_new(1, 1);
    let mut i = 0;
    while i < argv.len() {
        let a = &argv[i];
        if let Some(rest) = a.strip_prefix("--") {
            match rest.split_once('=') {
                Some((k, v)) => map_insert(flags, new_str(k.into()), new_str(v.into())),
                None => {
                    map_insert(flags, new_str(rest.into()), new_str(argv.get(i + 1).cloned().unwrap_or_default()));
                    i += 1;
                }
            }
        } else {
            arr(args).v.push(new_str(a.clone()));
        }
        i += 1;
    }
    record(&[("args", args, true), ("flags", flags, true)])
}

/// Writes an `Exit` record's output, drops it, and returns its code.
#[no_mangle]
pub extern "C" fn mmx_cli_exit(e: V) -> i64 {
    // Exit = { code, stderr, stdout } in field order.
    let code = field(e, 0);
    print!("{}", s(field(e, 2)));
    let _ = std::io::stdout().flush();
    eprint!("{}", s(field(e, 1)));
    mmx_drop(e);
    code
}

// ---------- printing and entry ----------

#[no_mangle]
pub extern "C" fn mmx_print_int(v: i64) {
    println!("{v}");
}

#[no_mangle]
pub extern "C" fn mmx_print_bool(v: i64) {
    println!("{}", v != 0);
}

/// The program's start: the executable's `main` (a two-line stub the build writes) calls this.
pub fn run() {
    // SAFETY: `mmx_main` is the compiled program's entry, defined in the linked object.
    let code = unsafe { mmx_main(0, 0) };
    let _ = std::io::stdout().flush();
    if std::env::var_os("MMX_LEAK_CHECK").is_some() {
        eprintln!("mmx: live objects: {}", LIVE.load(Ordering::Relaxed));
        eprintln!("mmx: reused: {}", REUSED.load(Ordering::Relaxed));
    }
    std::process::exit(code.clamp(0, 255) as i32);
}
