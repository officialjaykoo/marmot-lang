use super::*;

// ---------- `TextEncoder` and `TextDecoder` (UTF-8 only) ----------
//
// Both are plain numbers (no state): an encoder is 0, a decoder is 0, or 1 when it was made
// with `{ ignoreBOM: true }`. A marmot string is always valid Unicode, so `encode` is its UTF-8
// bytes (as `TextEncoder` does, a lone surrogate would already have become U+FFFD).

/// `new TextEncoder().encode(text)`: the UTF-8 bytes as a `Uint8Array`. Borrows `text`.
#[no_mangle]
pub extern "C" fn marmot_text_encode(_enc: V, text: V) -> V {
    u8_array(s(text).as_bytes())
}

/// `new TextDecoder().decode(bytes)`: UTF-8 to text. A leading byte order mark (EF BB BF) is
/// dropped unless the decoder was made with `ignoreBOM`; every maximal invalid sequence becomes
/// one U+FFFD (the WHATWG decoder's rule, which `String::from_utf8_lossy` follows too). `bytes`
/// is any typed array (its raw bytes are decoded); 0 stands for the argument left out (`""`).
/// Borrows `bytes`.
#[no_mangle]
pub extern "C" fn marmot_text_decode(dec: V, bytes: V) -> V {
    if bytes == 0 {
        return new_str(String::new());
    }
    let b = ta_bytes(bytes);
    let b = match b {
        [0xEF, 0xBB, 0xBF, rest @ ..] if dec & 1 == 0 => rest,
        _ => b,
    };
    new_str(String::from_utf8_lossy(b).into_owned())
}
