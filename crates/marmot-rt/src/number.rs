use super::*;

// ---------- Number and Math ----------

pub(crate) fn fl(x: i64) -> f64 {
    f64::from_bits(x as u64)
}

pub(crate) fn bits(x: f64) -> i64 {
    x.to_bits() as i64
}

#[no_mangle]
pub extern "C" fn marmot_int_abs(x: i64) -> i64 {
    if x == i64::MIN {
        panic_msg("int overflow: Math.abs(-9223372036854775808) does not fit in a 64-bit int");
    }
    x.abs()
}

#[no_mangle]
pub extern "C" fn marmot_int_sign(x: i64) -> i64 {
    x.signum()
}

/// `Math.f(x)`: `code` is the position in the compiler's `MATH_F1` list, 100 `abs`, 101 `sign`.
#[no_mangle]
pub extern "C" fn marmot_math1(code: i64, x: i64) -> i64 {
    let x = fl(x);
    bits(match code {
        0 => x.acos(),
        1 => x.acosh(),
        2 => x.asin(),
        3 => x.asinh(),
        4 => x.atan(),
        5 => x.atanh(),
        6 => x.cbrt(),
        7 => x.ceil(),
        8 => x.cos(),
        9 => x.cosh(),
        10 => x.exp(),
        11 => x.exp_m1(),
        12 => x.floor(),
        13 => f64::from(x as f32),
        14 => x.ln(),
        15 => x.log10(),
        16 => x.ln_1p(),
        17 => x.log2(),
        18 => js_round(x),
        19 => x.sin(),
        20 => x.sinh(),
        21 => x.sqrt(),
        22 => x.tan(),
        23 => x.tanh(),
        24 => x.trunc(),
        100 => x.abs(),
        _ => {
            if x.is_nan() || x == 0.0 {
                x
            } else {
                x.signum()
            }
        }
    })
}

/// `Math.round`: halves go up (toward +∞), and the sign of zero stays.
pub(crate) fn js_round(x: f64) -> f64 {
    if !x.is_finite() || x == 0.0 {
        return x;
    }
    let f = x.floor();
    let r = if x - f >= 0.5 { f + 1.0 } else { f };
    if r == 0.0 && x < 0.0 {
        -0.0
    } else {
        r
    }
}

/// `Math.pow` (0), `Math.atan2` (1), `Math.min` (2), `Math.max` (3) of two values.
#[no_mangle]
pub extern "C" fn marmot_math2(code: i64, a: i64, b: i64) -> i64 {
    let (x, y) = (fl(a), fl(b));
    bits(match code {
        0 => {
            if y.is_nan() || (x.abs() == 1.0 && y.is_infinite()) {
                f64::NAN
            } else {
                x.powf(y)
            }
        }
        1 => x.atan2(y),
        _ if x.is_nan() || y.is_nan() => f64::NAN,
        2 if x == 0.0 && y == 0.0 => {
            if x.is_sign_negative() || y.is_sign_negative() {
                -0.0
            } else {
                0.0
            }
        }
        3 if x == 0.0 && y == 0.0 => {
            if x.is_sign_positive() || y.is_sign_positive() {
                0.0
            } else {
                -0.0
            }
        }
        2 => x.min(y),
        _ => x.max(y),
    })
}

#[no_mangle]
pub extern "C" fn marmot_math_hypot(a: V) -> i64 {
    let xs: Vec<f64> = arr(a).v.iter().map(|x| fl(*x)).collect();
    if xs.iter().any(|x| x.is_infinite()) {
        return bits(f64::INFINITY);
    }
    bits(xs.iter().fold(0.0f64, |acc, x| acc.hypot(*x)))
}

/// `Number.isInteger` (0), `isSafeInteger` (1), `isFinite` (2), `isNaN` (3).
#[no_mangle]
pub extern "C" fn marmot_num_is(code: i64, x: i64) -> i64 {
    let x = fl(x);
    let int = x.is_finite() && x.trunc() == x;
    i64::from(match code {
        0 => int,
        1 => int && x.abs() <= 9_007_199_254_740_991.0,
        2 => x.is_finite(),
        _ => x.is_nan(),
    })
}

/// `x.toFixed(digits)`: the exact value rounded half up (as ECMAScript picks the larger n).
#[no_mangle]
pub extern "C" fn marmot_float_to_fixed(x: i64, digits: i64) -> V {
    if !(0..=100).contains(&digits) {
        panic_msg(&format!("RangeError: toFixed() digits argument must be between 0 and 100 (got {digits})"));
    }
    let x = fl(x);
    if !x.is_finite() || x.abs() >= 1e21 {
        return new_str(js_num(x));
    }
    let d = digits as usize;
    // every finite double has an exact decimal expansion of at most 1074 fraction digits
    let exact = format!("{:.1074}", x.abs());
    let (int, frac) = exact.split_once('.').unwrap_or((&exact, ""));
    let mut digs: Vec<u8> = int.bytes().chain(frac.bytes().take(d)).collect();
    if frac.as_bytes().get(d).is_some_and(|c| *c >= b'5') {
        let mut i = digs.len();
        loop {
            if i == 0 {
                digs.insert(0, b'1');
                break;
            }
            i -= 1;
            if digs[i] == b'9' {
                digs[i] = b'0';
            } else {
                digs[i] += 1;
                break;
            }
        }
    }
    let k = digs.len() - d;
    let mut out = String::from(if x < 0.0 { "-" } else { "" });
    out.push_str(std::str::from_utf8(&digs[..k]).unwrap_or("0"));
    if d > 0 {
        out.push('.');
        out.push_str(std::str::from_utf8(&digs[k..]).unwrap_or(""));
    }
    new_str(out)
}

/// The first `n` significant decimal digits of a finite positive `x` (rounded half up on the
/// exact value, as ECMAScript picks the larger candidate) and the decimal exponent `e` of the
/// first digit (`x` is about `d.ddd × 10^e`).
pub(crate) fn sig_digits(x: f64, n: usize) -> (Vec<u8>, i32) {
    // `{:e}` with a long precision is the exact expansion (at most 767 significant digits)
    let exact = format!("{:.800e}", x);
    let (mant, exp) = exact.split_once('e').unwrap_or((&exact, "0"));
    let mut e: i32 = exp.parse().unwrap_or(0);
    let all: Vec<u8> = mant.bytes().filter(u8::is_ascii_digit).collect();
    let mut digs: Vec<u8> = all.iter().copied().take(n).collect();
    digs.resize(n, b'0');
    if all.get(n).is_some_and(|c| *c >= b'5') {
        let mut i = n;
        loop {
            if i == 0 {
                // 99.9 → 100: one more digit before the point
                digs.insert(0, b'1');
                digs.pop();
                e += 1;
                break;
            }
            i -= 1;
            if digs[i] == b'9' {
                digs[i] = b'0';
            } else {
                digs[i] += 1;
                break;
            }
        }
    }
    (digs, e)
}

pub(crate) fn exp_text(digs: &[u8], e: i32) -> String {
    let d = std::str::from_utf8(digs).unwrap_or("0");
    let sign = if e < 0 { '-' } else { '+' };
    if d.len() == 1 {
        format!("{d}e{sign}{}", e.abs())
    } else {
        format!("{}.{}e{sign}{}", &d[..1], &d[1..], e.abs())
    }
}

/// `x.toExponential(digits)`; `digits` is -1 when left out (as many digits as it takes).
#[no_mangle]
pub extern "C" fn marmot_float_to_exponential(x: i64, digits: i64) -> V {
    let x = fl(x);
    if !(-1..=100).contains(&digits) {
        panic_msg(&format!("RangeError: toExponential() argument must be between 0 and 100 (got {digits})"));
    }
    if !x.is_finite() {
        return new_str(js_num(x));
    }
    let sign = if x < 0.0 { "-" } else { "" };
    let a = x.abs();
    let body = if a == 0.0 {
        exp_text(&vec![b'0'; if digits < 0 { 1 } else { digits as usize + 1 }], 0)
    } else if digits < 0 {
        // the shortest digits that read back as the same number
        let short = format!("{a:e}");
        let (mant, exp) = short.split_once('e').unwrap_or((&short, "0"));
        let digs: Vec<u8> = mant.bytes().filter(u8::is_ascii_digit).collect();
        exp_text(&digs, exp.parse().unwrap_or(0))
    } else {
        let (digs, e) = sig_digits(a, digits as usize + 1);
        exp_text(&digs, e)
    };
    new_str(format!("{sign}{body}"))
}

/// `x.toPrecision(p)`; `p` is -1 when left out (the same as `toString()`).
#[no_mangle]
pub extern "C" fn marmot_float_to_precision(x: i64, p: i64) -> V {
    let x = fl(x);
    if p == -1 || !x.is_finite() {
        return new_str(js_num(x));
    }
    if !(1..=100).contains(&p) {
        panic_msg(&format!("RangeError: toPrecision() argument must be between 1 and 100 (got {p})"));
    }
    let n = p as usize;
    let sign = if x < 0.0 { "-" } else { "" };
    let a = x.abs();
    if a == 0.0 {
        return new_str(if n == 1 { "0".to_string() } else { format!("0.{}", "0".repeat(n - 1)) });
    }
    let (digs, e) = sig_digits(a, n);
    let d = std::str::from_utf8(&digs).unwrap_or("0");
    let body = if e < -6 || e >= p as i32 {
        exp_text(&digs, e)
    } else if e == p as i32 - 1 {
        d.to_string()
    } else if e >= 0 {
        format!("{}.{}", &d[..e as usize + 1], &d[e as usize + 1..])
    } else {
        format!("0.{}{d}", "0".repeat((-(e + 1)) as usize))
    };
    new_str(format!("{sign}{body}"))
}

/// `x.toString(radix)` on a number, exactly V8's algorithm (`DoubleToRadixCString`): fraction
/// digits only as far as the double's precision, rounded to even.
pub(crate) fn to_radix(value: f64, radix: i64) -> String {
    if !(2..=36).contains(&radix) {
        panic_msg(&format!("RangeError: toString() radix must be between 2 and 36 (got {radix})"));
    }
    if radix == 10 || !value.is_finite() || value == 0.0 {
        return js_num(value);
    }
    let radix = radix as u32;
    const CHARS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let negative = value < 0.0;
    let value = value.abs();
    let mut integer = value.floor();
    let mut fraction = value - integer;
    // only the digits the double can tell apart
    let mut delta = 0.5 * (f64::from_bits(value.to_bits() + 1) - value);
    delta = delta.max(f64::from_bits(1));
    let mut frac_digits: Vec<u8> = Vec::new();
    if fraction >= delta {
        loop {
            fraction *= f64::from(radix);
            delta *= f64::from(radix);
            let digit = fraction as u32;
            frac_digits.push(CHARS[digit as usize]);
            fraction -= f64::from(digit);
            if (fraction > 0.5 || (fraction == 0.5 && digit & 1 == 1)) && fraction + delta > 1.0 {
                // round up, carrying back through the digits already written
                loop {
                    let Some(c) = frac_digits.pop() else {
                        integer += 1.0;
                        break;
                    };
                    let dv = if c > b'9' { u32::from(c - b'a') + 10 } else { u32::from(c - b'0') };
                    if dv + 1 < radix {
                        frac_digits.push(CHARS[dv as usize + 1]);
                        break;
                    }
                }
                break;
            }
            if fraction < delta {
                break;
            }
        }
    }
    // integer digits; digits beyond the double's precision are zeros
    let mut int_digits: Vec<u8> = Vec::new();
    // V8 fills digits beyond the double's precision in a way a power-of-two radix does not
    // meet (it is exact there); for other radixes stop instead of printing a different text
    if integer >= 9007199254740992.0 && !radix.is_power_of_two() {
        panic_msg(&format!(
            "RangeError: toString({radix}) of {value} (beyond 2^53) is supported only for radix 2, 4, 8, 16 and 32"
        ));
    }
    loop {
        let rem = integer % f64::from(radix);
        int_digits.push(CHARS[rem as usize]);
        integer = (integer - rem) / f64::from(radix);
        if integer <= 0.0 {
            break;
        }
    }
    let mut out = String::new();
    if negative {
        out.push('-');
    }
    out.extend(int_digits.iter().rev().map(|c| *c as char));
    if !frac_digits.is_empty() {
        out.push('.');
        out.extend(frac_digits.iter().map(|c| *c as char));
    }
    out
}

#[no_mangle]
pub extern "C" fn marmot_float_to_radix(x: i64, radix: i64) -> V {
    new_str(to_radix(fl(x), radix))
}

#[no_mangle]
pub extern "C" fn marmot_int_to_radix(x: i64, radix: i64) -> V {
    new_str(to_radix(x as f64, radix))
}

/// TS `s.length`: UTF-16 code units.
#[no_mangle]
pub extern "C" fn marmot_str_utf16_len(a: V) -> i64 {
    len16(a) as i64
}

#[no_mangle]
pub extern "C" fn marmot_str_len(a: V) -> i64 {
    s(a).chars().count() as i64
}

#[no_mangle]
pub extern "C" fn marmot_str_chars(a: V) -> V {
    str_array(s(a).chars().map(String::from).collect())
}

/// `str.cmp(a, b)`: UTF-16 unit order, the order of TS's `a < b` and of `toSorted()`
/// (it differs from code point order only for characters past U+FFFF against U+E000–U+FFFF).
#[no_mangle]
pub extern "C" fn marmot_str_compare(a: V, b: V) -> i64 {
    match s(a).encode_utf16().cmp(s(b).encode_utf16()) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    }
}

/// `str.cmpCodePoints(a, b)`: code point order (Rust's `str::cmp`, UTF-8 byte order).
#[no_mangle]
pub extern "C" fn marmot_str_compare_code_points(a: V, b: V) -> i64 {
    match s(a).cmp(s(b)) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    }
}

#[no_mangle]
pub extern "C" fn marmot_str_strip_prefix(a: V, p: V) -> V {
    match s(a).strip_prefix(s(p)) {
        Some(r) => some(new_str(r.to_string()), true),
        None => none_h(),
    }
}

#[no_mangle]
pub extern "C" fn marmot_str_strip_suffix(a: V, p: V) -> V {
    match s(a).strip_suffix(s(p)) {
        Some(r) => some(new_str(r.to_string()), true),
        None => none_h(),
    }
}

#[no_mangle]
pub extern "C" fn marmot_str_slice(a: V, start: i64, end: i64) -> V {
    let cs: Vec<char> = s(a).chars().collect();
    let n = cs.len() as i64;
    let from = start.clamp(0, n);
    let to = end.clamp(from, n);
    new_str(cs[from as usize..to as usize].iter().collect())
}

pub(crate) fn is_digits(x: &str) -> bool {
    !x.is_empty() && x.bytes().all(|b| b.is_ascii_digit())
}

#[no_mangle]
pub extern "C" fn marmot_to_int(a: V) -> V {
    let x = s(a);
    if !is_digits(x.strip_prefix('-').unwrap_or(x)) {
        return none();
    }
    match x.parse::<i64>() {
        Ok(n) if exact_int(n) => some(n, false),
        _ => none(),
    }
}

// ---------- Number(s), parseFloat, parseInt (ECMAScript, with V8's choices where it may choose) ----------

/// The value of the digits `ds` (each below `radix`, a power of two), rounded to nearest, ties to
/// even, as the specification asks for radix 2, 4, 8, 16 and 32.
pub(crate) fn pow2_digits(ds: &[u32], radix: u32) -> f64 {
    let bits = radix.trailing_zeros();
    let ds = &ds[ds.iter().position(|d| *d != 0).unwrap_or(ds.len())..];
    // the first 128 bits exactly; a sticky last bit for whatever follows
    let (mut top, mut used, mut sticky, mut rest) = (0u128, 0u32, false, 0i32);
    for d in ds {
        for b in (0..bits).rev() {
            let bit = (d >> b) & 1;
            if used == 0 && bit == 0 {
                continue;
            }
            if used < 127 {
                top = (top << 1) | u128::from(bit);
                used += 1;
            } else {
                sticky |= bit == 1;
                rest += 1;
            }
        }
    }
    if sticky {
        top = (top << 1) | 1;
        rest -= 1;
    }
    (top as f64) * 2f64.powi(rest)
}

/// V8's loop for other radixes (parts of at most 32 bits, joined with doubles; the
/// specification allows an approximation there).
pub(crate) fn generic_digits(ds: &[u32], radix: u32) -> f64 {
    const MAX_MULTIPLIER: u32 = 0xFFFF_FFFF / 36;
    let (mut result, mut i) = (0f64, 0);
    while i < ds.len() {
        let (mut part, mut multiplier) = (0u32, 1u32);
        while i < ds.len() {
            let m = multiplier * radix;
            if m > MAX_MULTIPLIER {
                break;
            }
            part = part * radix + ds[i];
            multiplier = m;
            i += 1;
        }
        result = result * f64::from(multiplier) + f64::from(part);
    }
    result
}

/// The digits of `s` from the start that are below `radix`.
pub(crate) fn radix_digits(s: &str, radix: u32) -> Vec<u32> {
    s.chars().map_while(|c| c.to_digit(36).filter(|d| *d < radix)).collect()
}

pub(crate) fn int_value(text: &str, ds: &[u32], radix: u32) -> f64 {
    match radix {
        // V8 reads at most 310 decimal digits (more is Infinity anyway) and rounds correctly
        10 => text[..ds.len().min(310)].parse::<f64>().unwrap_or(f64::NAN),
        2 | 4 | 8 | 16 | 32 => pow2_digits(ds, radix),
        _ => generic_digits(ds, radix),
    }
}

/// The longest prefix of `s` that is a StrDecimalLiteral without sign: its length.
pub(crate) fn decimal_prefix(s: &str) -> usize {
    if s.starts_with("Infinity") {
        return 8;
    }
    let b = s.as_bytes();
    let digits = |mut i: usize| {
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        i
    };
    let int_end = digits(0);
    let mut end = int_end;
    if end < b.len() && b[end] == b'.' {
        let frac_end = digits(end + 1);
        if int_end > 0 || frac_end > end + 1 {
            end = frac_end;
        }
    }
    if end == 0 || (end == 1 && b[0] == b'.') {
        return 0;
    }
    if end < b.len() && (b[end] == b'e' || b[end] == b'E') {
        let mut j = end + 1;
        if j < b.len() && (b[j] == b'+' || b[j] == b'-') {
            j += 1;
        }
        let k = digits(j);
        if k > j {
            end = k;
        }
    }
    end
}

/// A StrDecimalLiteral read as Rust does (correctly rounded); "Infinity" by name.
pub(crate) fn decimal_value(t: &str) -> f64 {
    if t == "Infinity" {
        f64::INFINITY
    } else {
        t.parse::<f64>().unwrap_or(f64::NAN)
    }
}

/// `Number(s)` (StringToNumber): white space around, then empty (0), `0x`/`0o`/`0b` digits, or a
/// signed decimal literal; anything else is NaN.
#[no_mangle]
pub extern "C" fn marmot_str_to_number(a: V) -> i64 {
    let t = s(a).trim_matches(js_space);
    let x = if t.is_empty() {
        0.0
    } else if let Some((radix, body)) = [("0x", 16), ("0X", 16), ("0o", 8), ("0O", 8), ("0b", 2), ("0B", 2)]
        .iter()
        .find_map(|(p, r)| t.strip_prefix(p).map(|b| (*r, b)))
    {
        let ds = radix_digits(body, radix);
        if ds.is_empty() || ds.len() != body.len() {
            f64::NAN
        } else {
            pow2_digits(&ds, radix)
        }
    } else {
        let (neg, body) = match t.as_bytes()[0] {
            b'-' => (true, &t[1..]),
            b'+' => (false, &t[1..]),
            _ => (false, t),
        };
        if decimal_prefix(body) != body.len() || body.is_empty() {
            f64::NAN
        } else {
            let v = decimal_value(body);
            if neg {
                -v
            } else {
                v
            }
        }
    };
    x.to_bits() as i64
}

/// `parseFloat(s)`: white space before, then the longest decimal literal prefix; else NaN.
#[no_mangle]
pub extern "C" fn marmot_parse_float(a: V) -> i64 {
    let t = s(a).trim_start_matches(js_space);
    let (neg, body) = match t.as_bytes().first() {
        Some(b'-') => (true, &t[1..]),
        Some(b'+') => (false, &t[1..]),
        _ => (false, t),
    };
    let n = decimal_prefix(body);
    let x = if n == 0 { f64::NAN } else { decimal_value(&body[..n]) };
    (if neg { -x } else { x }).to_bits() as i64
}

/// `parseInt(s, radix)`: `radix` is the double the program gave (NaN when it gave none).
#[no_mangle]
pub extern "C" fn marmot_parse_int(a: V, radix: i64) -> i64 {
    let t = s(a).trim_start_matches(js_space);
    let (neg, mut body) = match t.as_bytes().first() {
        Some(b'-') => (true, &t[1..]),
        Some(b'+') => (false, &t[1..]),
        _ => (false, t),
    };
    let r = i64::from(to_int32(radix));
    let mut strip = true;
    let mut r = if r != 0 {
        if !(2..=36).contains(&r) {
            return f64::NAN.to_bits() as i64;
        }
        strip = r == 16;
        r as u32
    } else {
        10
    };
    if strip {
        if let Some(b) = body.strip_prefix("0x").or_else(|| body.strip_prefix("0X")) {
            body = b;
            r = 16;
        }
    }
    let ds = radix_digits(body, r);
    if ds.is_empty() {
        return f64::NAN.to_bits() as i64;
    }
    let x = int_value(body, &ds, r);
    (if neg { -x } else { x }).to_bits() as i64
}

/// `str.toFloat`: `-?\d+(\.\d+)?([eE][+-]?\d+)?` only.
#[no_mangle]
pub extern "C" fn marmot_str_to_float(a: V) -> V {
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
pub extern "C" fn marmot_str_from_int(n: i64) -> V {
    new_str(int_text(n))
}

#[no_mangle]
pub extern "C" fn marmot_str_from_float(x: i64) -> V {
    new_str(js_num(f64::from_bits(x as u64)))
}

#[no_mangle]
pub extern "C" fn marmot_float_to_int(x: i64) -> V {
    let f = f64::from_bits(x as u64);
    if f.fract() == 0.0 && (-INT_LIMIT..INT_LIMIT).contains(&f) {
        some(f as i64, false)
    } else {
        none()
    }
}

/// ECMAScript ToIntegerOrInfinity of a number for an integer position of a built-in method
/// (`s.slice(1.7)`): NaN is 0, fractions go toward 0, the infinities saturate.
#[no_mangle]
pub extern "C" fn marmot_num_to_integer(x: i64) -> i64 {
    let f = f64::from_bits(x as u64);
    if f.is_nan() {
        0
    } else {
        f.trunc() as i64
    }
}

/// A number used as an array index (`xs[i]`): the index when it is an integer from 0 up
/// (`-0` is `0`), else -1 (no element: TS reads a property that is not there, `undefined`).
#[no_mangle]
pub extern "C" fn marmot_num_index(x: i64) -> i64 {
    let f = f64::from_bits(x as u64);
    if f.fract() == 0.0 && (0.0..INT_LIMIT).contains(&f) {
        f as i64
    } else {
        -1
    }
}

/// The integer bound of `for (let i = a; i < x; i++)` with a number `x`: the loop runs while
/// `i < ceil(x)`; NaN runs no round, +Infinity runs until `i` leaves the exact integers.
#[no_mangle]
pub extern "C" fn marmot_num_ceil(x: i64) -> i64 {
    let f = f64::from_bits(x as u64);
    if f.is_nan() {
        i64::MIN
    } else {
        f.ceil() as i64
    }
}

/// ECMAScript ToInt32 of a number (bits of an f64).
pub(crate) fn to_int32(x: i64) -> i32 {
    let f = f64::from_bits(x as u64);
    if !f.is_finite() {
        return 0;
    }
    // the integer part modulo 2^32 (|f| < 2^63 fits i64 exactly; larger ones are multiples of 2^32)
    let t = f.trunc();
    if t.abs() >= 9.2e18 {
        return 0;
    }
    (t as i64) as i32
}

/// `a & b`, `a | b`, `a ^ b`, `a << b`, `a >> b`, `a >>> b` (op 0..5) and `~a` (op 6) on numbers.
#[no_mangle]
pub extern "C" fn marmot_bit(op: i64, a: i64, b: i64) -> i64 {
    let (x, y) = (to_int32(a), to_int32(b));
    let s = (y as u32) & 31;
    match op {
        0 => i64::from(x & y),
        1 => i64::from(x | y),
        2 => i64::from(x ^ y),
        3 => i64::from(x.wrapping_shl(s)),
        4 => i64::from(x >> s),
        5 => i64::from((x as u32) >> s),
        _ => i64::from(!x),
    }
}

/// JS truthiness of a number: not 0 and not NaN.
#[no_mangle]
pub extern "C" fn marmot_num_truthy(x: i64) -> i64 {
    let f = f64::from_bits(x as u64);
    i64::from(f != 0.0 && !f.is_nan())
}

/// JS `%` on numbers.
#[no_mangle]
pub extern "C" fn marmot_fmod(a: i64, b: i64) -> i64 {
    (f64::from_bits(a as u64) % f64::from_bits(b as u64)).to_bits() as i64
}

#[no_mangle]
pub extern "C" fn marmot_note_reuse() {
    REUSED.fetch_add(1, Ordering::Relaxed);
}
