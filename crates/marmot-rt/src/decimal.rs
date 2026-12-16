use super::*;

// ---------- decimal (exact; i128 units, beyond that the program stops) ----------

pub(crate) fn d<'a>(p: V) -> &'a DecObj {
    live(p);
    // SAFETY: p is a live decimal.
    unsafe { &*(p as *const DecObj) }
}

pub(crate) fn new_dec(units: i128, scale: i64) -> V {
    new_obj(DecObj { tag: T_DEC, units, scale })
}

pub(crate) const DEC_RANGE: &str =
    "decimal out of range (38 digits; each dec.mul adds the factors' decimal places: round with dec.round(d, places))";

pub(crate) fn pow10(n: i64) -> i128 {
    u32::try_from(n).ok().and_then(|n| 10i128.checked_pow(n)).unwrap_or_else(|| panic_msg(DEC_RANGE))
}

pub(crate) fn checked(x: Option<i128>) -> i128 {
    x.unwrap_or_else(|| panic_msg(DEC_RANGE))
}

pub(crate) fn align(a: &DecObj, b: &DecObj) -> Option<(i128, i128, i64)> {
    let sc = a.scale.max(b.scale);
    let p = |n: i64| u32::try_from(n).ok().and_then(|n| 10i128.checked_pow(n));
    Some((a.units.checked_mul(p(sc - a.scale)?)?, b.units.checked_mul(p(sc - b.scale)?)?, sc))
}

/// Stops: `a op b` does not fit in 38 digits.
fn dec_over(op: &str, a: V, b: V) -> ! {
    panic_msg(&format!(
        "decimal out of range: {} {op} {} needs more than 38 digits (round with dec.round(d, places) first)",
        dec_text(a),
        dec_text(b)
    ))
}

pub(crate) fn parse_dec(x: &str) -> Option<(i128, i64)> {
    let neg = x.starts_with('-');
    let body = x.strip_prefix('-').unwrap_or(x);
    let (int, frac) = match body.split_once('.') {
        Some((i, f)) => (i, f),
        None => (body, ""),
    };
    if !is_digits(int) || (body.contains('.') && !is_digits(frac)) {
        return None;
    }
    let units: i128 = format!("{int}{frac}").parse().unwrap_or_else(|_| panic_msg(DEC_RANGE));
    Some((if neg { -units } else { units }, frac.len() as i64))
}

pub(crate) fn dec_text(p: V) -> String {
    let x = d(p);
    let neg = x.units < 0;
    let digits = format!("{:0>width$}", x.units.unsigned_abs(), width = x.scale as usize + 1);
    let cut = digits.len() - x.scale as usize;
    let frac = if x.scale > 0 { format!(".{}", &digits[cut..]) } else { String::new() };
    format!("{}{}{frac}", if neg { "-" } else { "" }, &digits[..cut])
}

#[no_mangle]
pub extern "C" fn marmot_dec_parse(a: V) -> V {
    match parse_dec(s(a)) {
        Some((u, sc)) => some(new_dec(u, sc), true),
        None => none_h(),
    }
}

#[no_mangle]
pub extern "C" fn marmot_dec_lit(a: V) -> V {
    match parse_dec(s(a)) {
        Some((u, sc)) => new_dec(u, sc),
        None => panic_msg(&format!("bad decimal literal {}", s(a))),
    }
}

#[no_mangle]
pub extern "C" fn marmot_dec_from_int(n: i64) -> V {
    new_dec(i128::from(n), 0)
}

#[no_mangle]
pub extern "C" fn marmot_dec_add(a: V, b: V) -> V {
    match align(d(a), d(b)).and_then(|(x, y, sc)| Some((x.checked_add(y)?, sc))) {
        Some((u, sc)) => new_dec(u, sc),
        None => dec_over("+", a, b),
    }
}

#[no_mangle]
pub extern "C" fn marmot_dec_sub(a: V, b: V) -> V {
    match align(d(a), d(b)).and_then(|(x, y, sc)| Some((x.checked_sub(y)?, sc))) {
        Some((u, sc)) => new_dec(u, sc),
        None => dec_over("-", a, b),
    }
}

#[no_mangle]
pub extern "C" fn marmot_dec_mul(a: V, b: V) -> V {
    let (x, y) = (d(a), d(b));
    match x.units.checked_mul(y.units) {
        Some(u) => new_dec(u, x.scale + y.scale),
        None => dec_over("*", a, b),
    }
}

/// `dec.round(d, places)`: exactly `places` decimal places (0 to 38), a half rounded away from
/// zero (2.345 → 2.35, -2.345 → -2.35); more places than `d` has pads with zeros.
#[no_mangle]
pub extern "C" fn marmot_dec_round(a: V, places: i64) -> V {
    if !(0..=38).contains(&places) {
        panic_msg(&format!("dec.round: places must be 0 to 38 (got {places})"));
    }
    let x = d(a);
    if places >= x.scale {
        return new_dec(checked(x.units.checked_mul(pow10(places - x.scale))), places);
    }
    let div = pow10(x.scale - places);
    let (q, r) = (x.units / div, x.units % div);
    // |r| >= div / 2, without overflow: |r| >= div - |r|
    let up = r.unsigned_abs() >= div.unsigned_abs() - r.unsigned_abs();
    let q = if up { q + x.units.signum() } else { q };
    new_dec(q, places)
}

#[no_mangle]
pub extern "C" fn marmot_dec_cmp(a: V, b: V) -> i64 {
    let Some((x, y, _)) = align(d(a), d(b)) else { dec_over("compared with", a, b) };
    match x.cmp(&y) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    }
}

#[no_mangle]
pub extern "C" fn marmot_dec_to_string(a: V) -> V {
    new_str(dec_text(a))
}
