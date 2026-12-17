//! The API reference (`docs/reference/`), generated from the std definitions in `std.rs`.
//!
//! Signatures come from the checker's own tables (`global_fn`, `ns_fn`, `method`, `std_type`),
//! so the reference cannot drift from what the verifier accepts. The prose here (one line, the
//! difference from TS, an example) sits next to each name; `tests/reference.rs` checks that every
//! name resolves, that every example passes the verifier, and that `docs/reference/` is up to date.

use crate::ir::{Cap, Ty};
use crate::std::{self as stdlib, Sig};

/// Where a name lives.
#[derive(Clone, Copy)]
pub enum At {
    Global,
    Ns(&'static str),
    /// `Ns.NAME` constants.
    Const(&'static str),
    Method(Recv),
    /// `.length`, `.size`: the type is given in `params`.
    Prop(Recv),
    Cap(Cap),
}

#[derive(Clone, Copy, PartialEq)]
pub enum Recv {
    Str,
    Int,
    Float,
    Regex,
    Arr,
    ArrArr,
    Map,
    TextEncoder,
    TextDecoder,
    Worker,
    WorkerScope,
}

impl Recv {
    fn ty(self) -> Ty {
        let t = || Ty::Param("T".into());
        match self {
            Recv::Str => Ty::Str,
            Recv::Int => Ty::Int,
            Recv::Float => Ty::Float,
            Recv::Regex => Ty::Regex,
            Recv::Arr => Ty::arr(t()),
            Recv::ArrArr => Ty::arr(Ty::arr(t())),
            Recv::Map => Ty::map(Ty::Param("K".into()), Ty::Param("V".into())),
            Recv::TextEncoder => Ty::TextEncoder,
            Recv::TextDecoder => Ty::TextDecoder,
            Recv::Worker => Ty::Worker(Box::new(Ty::Param("In".into())), Box::new(Ty::Param("Out".into()))),
            Recv::WorkerScope => Ty::WorkerScope(Box::new(Ty::Param("Out".into()))),
        }
    }
    fn var(self) -> &'static str {
        match self {
            Recv::Str => "s",
            Recv::Int => "n",
            Recv::Float => "x",
            Recv::Regex => "re",
            Recv::Arr => "xs",
            Recv::ArrArr => "rows",
            Recv::Map => "m",
            Recv::TextEncoder => "enc",
            Recv::TextDecoder => "dec",
            Recv::Worker => "w",
            Recv::WorkerScope => "self",
        }
    }
}

/// One documented name. `params`: parameter names, comma-separated (for `Prop`: its type).
#[derive(Clone, Copy)]
pub struct Entry {
    pub at: At,
    pub name: &'static str,
    pub params: &'static str,
    pub doc: &'static str,
    /// Difference from TS ("" = same as TS, or not in TS).
    pub ts: &'static str,
    /// An expression that passes the verifier (see `example_program`).
    pub example: &'static str,
}

const fn e(
    at: At,
    name: &'static str,
    params: &'static str,
    doc: &'static str,
    ts: &'static str,
    example: &'static str,
) -> Entry {
    Entry { at, name, params, doc, ts, example }
}

use At::{Cap as C, Const as K, Global as G, Method as M, Ns as N, Prop as P};
use Recv::{Arr, ArrArr, Float, Int, Map, Regex, Str, TextDecoder, TextEncoder};

const UTF16: &str = "Positions are UTF-16 units, as in TS. A cut inside a character past U+FFFF stops the program (TS would give a lone surrogate, a marmot string cannot hold one).";

#[rustfmt::skip]
pub const ENTRIES: &[Entry] = &[
    // ---- globals
    e(G, "some", "value", "An `Option` with a value.", "`Option<T>` instead of `null`/`undefined`.", "some(1)"),
    e(G, "none", "", "An `Option` without a value. Write the type on the variable or give it as a type argument.", "Instead of `null`/`undefined`.", "none<int>()"),
    e(G, "ok", "value", "A successful `Result`.", "`Result<T, E>` instead of `throw`.", "ok<int, string>(1)"),
    e(G, "err", "error", "A failed `Result`. The error is usually a union of string literals.", "Instead of `throw`.", "err<int, string>(\"NOT_FOUND\")"),
    e(G, "unwrapOr", "o, fallback", "The value of a `some`, or `fallback` for `none`.", "Like `o ?? fallback`.", "unwrapOr(toInt(\"12\"), 0)"),
    e(G, "equals", "a, b", "Structural comparison (records, arrays and Maps by content).", "`===` is only for primitive values.", "equals([1, 2], [1, 2])"),
    e(G, "range", "start, end", "The integers from `start` (inclusive) to `end` (exclusive), as an array.", "", "range(0, 3)"),
    e(G, "toInt", "s", "Text of the form `-?digits` as an integer. `none` for other text or a value a TS number cannot hold exactly.", "Instead of `parseInt` (no NaN).", "toInt(\"-42\")"),
    e(G, "toFloat", "n", "An integer as a float. `int` has no `-0`, so `toFloat(0 * -1)` is `0` (TS gives `-0`; the remaining difference, visible only through `1.0 / …` and `Math.atan2`).", "TS does not separate integers and floats.", "toFloat(3)"),
    e(G, "floatToInt", "x", "A float with an integer value as an integer. `none` if it has a fraction or is out of range.", "", "floatToInt(3.0)"),
    e(G, "intDiv", "a, b", "Integer division rounding toward 0, the same value as TS `Math.trunc(a / b)` (also beyond 2^53). Division by zero stops the program.", "`int / int` does not exist.", "intDiv(7, 2)"),
    e(G, "wrapAdd", "a, b", "`a + b` in 64 bits, wrapping around at the ends (Rust `wrapping_add`), where `+` stops the program. The result may be beyond 2^53: only meant for hashes and counters that stay in 64 bits.", "Not in TS (numbers there are doubles).", "wrapAdd(1, 2)"),
    e(G, "wrapMul", "a, b", "`a * b` in 64 bits, wrapping around at the ends (Rust `wrapping_mul`), where `*` stops the program. The result may be beyond 2^53.", "Not in TS (numbers there are doubles).", "wrapMul(3, 4)"),
    e(G, "assertEqual", "actual, expected", "Test: the result of comparing with `equals`.", "", "assertEqual(1 + 1, 2)"),
    e(G, "assertTrue", "condition", "Test: whether the condition is true.", "", "assertTrue(1 < 2)"),
    e(G, "decreases", "measure", "Only as the first statement of a recursive function body or of a `while`/`do…while` body: an integer that drops by at least 1 at every self-call (every round of the loop) and is at least 0 where the call is made (while the loop condition holds). Built from `int` parameters or local variables, `.length`, integer `+`, `-` and constant multiples. It is a note for when the checker cannot find the decreasing value itself, not a proof (warning E405 or E400 if it cannot be shown). It does nothing at run time. Usage: `function merge(xs: int[], ys: int[], i: int, j: int): int[] { decreases(xs.length + ys.length - i - j); … }`, `while (i < n && j < n) { decreases(2 * n - i - j); … }`", "Not in TS (Dafny's `decreases`).", ""),
    // ---- string
    e(P(Str), "length", "int", "The number of UTF-16 units (`\"😀\".length` is 2). The same unit as positions (`slice`, `indexOf` …), so use it to cut and search text. For limits on characters people see (\"title 1 to 200 characters\") use `str.charCount`.", "The same.", "\"😀\".length"),
    e(M(Str), "at", "i", "The UTF-16 unit at `i` (negative counts from the end).", "`Option` instead of `undefined`.", "\"abc\".at(-1)"),
    e(M(Str), "charAt", "i", "The UTF-16 unit at `i`; `\"\"` out of range.", UTF16, "\"abc\".charAt(1)"),
    e(M(Str), "codePointAt", "i", "The code point at position `i`.", "`Option` instead of `undefined`.", "\"abc\".codePointAt(0)"),
    e(M(Str), "charCodeAt", "i", "The UTF-16 code unit at position `i`, only where `0 <= i < s.length` is known.", "Accepted only where the checker shows the position is inside the string (TS gives NaN outside); elsewhere use `codePointAt`.", "\"abc\".charCodeAt(0)"),
    e(M(Str), "indexOf", "search, from", "The first position at or after `from` (default 0), or -1.", "", "\"banana\".indexOf(\"an\", 2)"),
    e(M(Str), "lastIndexOf", "search, from", "The last position at or before `from` (default: the end), or -1.", "", "\"banana\".lastIndexOf(\"an\", 2)"),
    e(M(Str), "includes", "search, from", "Whether it contains the text (searching from `from`, default 0).", "", "\"banana\".includes(\"nan\", 1)"),
    e(M(Str), "startsWith", "prefix, from", "Whether it starts with the text at `from` (default 0).", "", "\"banana\".startsWith(\"na\", 2)"),
    e(M(Str), "endsWith", "suffix, end", "Whether it ends with the text when the string is cut at `end` (default: the length).", "", "\"banana\".endsWith(\"an\", 4)"),
    e(M(Str), "slice", "start, end", "From `start` (inclusive) to `end` (exclusive); negative counts from the end.", UTF16, "\"héllo\".slice(1, 3)"),
    e(M(Str), "substring", "start, end", "Like `slice`, but negative is 0 and swapped bounds are swapped back.", UTF16, "\"héllo\".substring(3, 1)"),
    e(M(Str), "padStart", "length, fill", "Pads the start to the length (default: spaces).", "", "\"5\".padStart(3, \"0\")"),
    e(M(Str), "padEnd", "length, fill", "Pads the end to the length (default: spaces).", "", "\"5\".padEnd(3, \"0\")"),
    e(M(Str), "repeat", "count", "Repeats `count` times. A negative count stops the program (RangeError).", "", "\"ab\".repeat(3)"),
    e(M(Str), "concat", "parts", "Joins the texts.", "", "\"a\".concat(\"b\", \"c\")"),
    e(M(Str), "trim", "", "Removes white space (as JS defines it) at both ends.", "", "\"  a \".trim()"),
    e(M(Str), "trimStart", "", "Removes white space at the start.", "", "\"  a \".trimStart()"),
    e(M(Str), "trimEnd", "", "Removes white space at the end.", "", "\"  a \".trimEnd()"),
    e(M(Str), "toLowerCase", "", "To lower case (no locale).", "", "\"ÀB\".toLowerCase()"),
    e(M(Str), "toUpperCase", "", "To upper case (no locale; `ß` becomes `SS`).", "", "\"straße\".toUpperCase()"),
    e(M(Str), "split", "separator", "Splits the text. The separator is a string or a regular expression without flags.", "No limit argument.", "\"a,b\".split(\",\")"),
    e(M(Str), "replace", "pattern, replacement", "Replaces the first match. The pattern is a string, or a regular expression (with `$1`, `$&` in the replacement as in JS; with the `g` flag every match).", "The replacement is text only (no function). Regular expressions: no named groups; the only flag is `g`.", "\"a-b-c\".replace(\"-\", \"+\")"),
    e(M(Str), "replaceAll", "pattern, replacement", "Replaces every match. The pattern is a string, or a regular expression with the `g` flag.", "As in TS, a regular expression needs `g`.", "\"a-b-c\".replaceAll(\"-\", \"+\")"),
    e(M(Str), "toString", "", "The same text.", "", "\"a\".toString()"),
    e(M(TextEncoder), "encode", "text", "The UTF-8 bytes of the text as a `Uint8Array` (`new TextEncoder()`; without an argument, the bytes of `\"\"`). Also available: `fs.writeBytes(path, bytes)` writes them to a file.", "The same as TS. Not supported: `encodeInto` and the `encoding` property.", "new TextEncoder().encode(\"héllo\")"),
    e(M(TextDecoder), "decode", "bytes", "Reads UTF-8 bytes (a `Uint8Array`) as text. A leading byte order mark is dropped (kept with `new TextDecoder(\"utf-8\", { ignoreBOM: true })`); every maximal invalid sequence becomes one U+FFFD. Without an argument the result is `\"\"`.", "The same as TS for UTF-8. Not supported: other encodings, `{ fatal: true }` (it throws in TS), `{ stream: true }`, the properties.", "new TextDecoder().decode(new Uint8Array(2))"),
    e(M(Regex), "test", "s", "Whether the text matches. Regular expressions are literals without flags (ECMAScript syntax).", "No flags; only in `test` and `split`.", "/^[0-9]+$/.test(\"42\")"),
    e(N("str"), "charCount", "s", "The number of code points (`str.charCount(\"😀\")` is 1). Use it for limits and checks on characters people see. Characters drawn together (flags, skin tone emoji) count as several.", "A different name from `s.length` (UTF-16). TS `[...s].length`.", "str.charCount(\"😀\")"),
    e(N("str"), "chars", "s", "An array of texts, one code point each.", "Like `[...s]`.", "str.chars(\"héllo\")"),
    e(N("str"), "cmpCodePoints", "a, b", "Comparison in code point order (-1, 0, 1), Rust's `str::cmp`. It differs from `str.cmp` only for characters past U+FFFF against U+E000–U+FFFF.", "No TS equivalent (`a < b` is UTF-16 order).", "str.cmpCodePoints(\"a\", \"b\")"),
    e(N("str"), "cmp", "a, b", "Comparison in UTF-16 unit order (-1, 0, 1): the same order as TS `a < b` and `toSorted()`.", "Instead of string `<` (same result).", "str.cmp(\"a\", \"b\")"),
    e(N("str"), "stripPrefix", "s, prefix", "The rest after `prefix`, if the text starts with it.", "", "str.stripPrefix(\"/todos/7\", \"/todos/\")"),
    e(N("str"), "stripSuffix", "s, suffix", "The rest before `suffix`, if the text ends with it.", "", "str.stripSuffix(\"a.txt\", \".txt\")"),
    e(N("str"), "sliceChars", "s, start, end", "From code point `start` (inclusive) to `end` (exclusive); out-of-range bounds are clamped.", "A different name from `s.slice` (UTF-16).", "str.sliceChars(\"😀ab\", 1, 2)"),
    e(N("str"), "toFloat", "s", "Text such as `-1.5` or `2e3` as a float.", "Instead of `parseFloat`.", "str.toFloat(\"2.5\")"),
    e(N("str"), "parseNumber", "s", "`Number(s)`: white space around, then empty (0), `0x`/`0o`/`0b` digits or a signed decimal; anything else is NaN.", "Written `Number(s)`; the same result as TS.", "Number(\" 12.5 \")"),
    e(N("str"), "parseFloat", "s", "`parseFloat(s)`: the longest decimal prefix after white space; NaN when there is none.", "Written `parseFloat(s)` or `Number.parseFloat(s)`; the same result as TS.", "parseFloat(\"3.5px\")"),
    e(N("str"), "parseInt", "s, radix?", "`parseInt(s, radix)`: the digits at the start of the text; NaN when there are none or the radix is not 2 to 36.", "Written `parseInt(s)` or `Number.parseInt(s)`; the same result as TS.", "parseInt(\"ff\", 16)"),
    e(N("str"), "fromInt", "n", "An integer as text.", "", "str.fromInt(42)"),
    e(N("str"), "fromFloat", "x", "A float as text (the same form as JS).", "", "str.fromFloat(0.5)"),
    // ---- array
    e(P(Arr), "length", "int", "The length.", "Cannot be assigned.", "[1, 2].length"),
    e(M(Arr), "at", "i", "The element at `i` (negative counts from the end).", "`Option` instead of `undefined`.", "[1, 2, 3].at(-1)"),
    e(M(Arr), "map", "f", "A new array of changed values. The callback gets `(x, i)`.", "", "[1, 2].map((x, i) => x * i)"),
    e(M(Arr), "filter", "f", "Only the values that match.", "", "[1, 2, 3].filter((x) => x > 1)"),
    e(M(Arr), "some", "f", "Whether any value matches.", "", "[1, 2].some((x) => x > 1)"),
    e(M(Arr), "every", "f", "Whether all values match.", "", "[1, 2].every((x) => x > 0)"),
    e(M(Arr), "find", "f", "The first matching value.", "`Option` instead of `undefined`.", "[1, 2, 3].find((x) => x > 1)"),
    e(M(Arr), "findLast", "f", "The last matching value.", "`Option` instead of `undefined`.", "[1, 2, 3].findLast((x) => x > 1)"),
    e(M(Arr), "findIndex", "f", "The first matching position, or -1.", "", "[1, 2, 3].findIndex((x) => x > 1)"),
    e(M(Arr), "findLastIndex", "f", "The last matching position, or -1.", "", "[1, 2, 3].findLastIndex((x) => x > 1)"),
    e(M(Arr), "reduce", "f, initial", "Combines from the front.", "The initial value is required.", "[1, 2, 3].reduce((acc, x) => acc + x, 0)"),
    e(M(Arr), "reduceRight", "f, initial", "Combines from the back.", "The initial value is required.", "[\"a\", \"b\"].reduceRight((acc, x) => acc + x, \"\")"),
    e(M(Arr), "includes", "value, from", "Whether it contains the value (arrays of primitive values only), searching from `from` (default 0).", "", "[1, 2].includes(2, 1)"),
    e(M(Arr), "indexOf", "value, from", "The first position, or -1 (arrays of primitive values only).", "No start position argument.", "[1, 2, 1].indexOf(1)"),
    e(M(Arr), "lastIndexOf", "value, from", "The last position at or before `from` (default: the end), or -1 (arrays of primitive values only).", "", "[1, 2, 1].lastIndexOf(1, 1)"),
    e(M(Arr), "join", "separator", "The values joined into text (default `,`). Numbers and booleans are written as in a template.", "The same (arrays of records are refused: TS writes `[object Object]`).", "[\"a\", \"b\"].join(\"-\")"),
    e(M(Arr), "slice", "start?, end?", "A new array from `start` (inclusive) to `end` (exclusive); negative counts from the end. `xs.slice()` is a copy.", "", "[1, 2, 3].slice(1)"),
    e(M(Arr), "concat", "arrays", "A new array with the arrays joined.", "Array arguments only.", "[1].concat([2], [3, 4])"),
    e(M(ArrArr), "flat", "", "A new array flattened by one level (only for `T[][]`). `flat(n)` with a literal depth 0 to 8 is `flat()` n times.", "No `Infinity` or computed depth (the type depends on it).", "[[1], [2, 3]].flat()"),
    e(M(Arr), "flatMap", "f", "`map`, then flatten by one level. `f` returns an array.", "", "[1, 2].flatMap((x) => [x, x])"),
    e(M(Arr), "toSorted", "compare", "A new sorted array (stable sort). Without a compare function only for `string[]` (UTF-16 order). The compare function returns a number (NaN counts as 0) and is called exactly as Node calls it (V8's TimSort).", "Like `sort()`, but the original stays as it is (new array).", "[3, 1, 2].toSorted((a, b) => a - b)"),
    e(M(Arr), "toReversed", "", "A new reversed array.", "Instead of `reverse()`.", "[1, 2, 3].toReversed()"),
    e(M(Arr), "toSpliced", "start, deleteCount, items", "A new array with `deleteCount` elements removed at `start` and `items` inserted.", "Instead of `splice()`.", "[1, 2, 3].toSpliced(1, 1, 9)"),
    e(M(Arr), "with", "index, value", "A new array with only the element at `index` changed. Out of range stops the program (RangeError).", "The original stays as it is (`xs[i] = v` changes that variable).", "[1, 2, 3].with(0, 9)"),
    e(N("list"), "map", "xs, f", "The namespace form of `xs.map` (the callback takes one argument).", "", "list.map([1, 2], (x) => x + 1)"),
    e(N("list"), "filter", "xs, f", "The namespace form of `xs.filter`.", "", "list.filter([1, 2], (x) => x > 1)"),
    e(N("list"), "sortByKey", "xs, key", "A new array sorted by the key of each element (`int`, `number` or `string`; strings in UTF-16 order, numbers with -0 before +0 and NaN last). Stable: equal keys keep their order. `key` runs once per element, so it is faster than `toSorted` with a compare function.", "Not in TS: `toSorted((a, b) => key(a) - key(b))` runs the key function about n log n times.", "list.sortByKey([\"pear\", \"fig\"], (w) => w.length)"),
    e(N("list"), "fold", "xs, initial, f", "Combines from the front.", "", "list.fold([1, 2], 0, (acc, x) => acc + x)"),
    e(N("list"), "binarySearch", "xs, x", "Binary search in an array sorted by `<` (`int`, `number` or `string`; strings in UTF-16 order). `ok(i)`: `i` is the first position holding `x`; `err(i)`: `x` is not there and would go at position `i` (so `xs.slice(0, i)` are the elements below it). An array that is not sorted gives an unspecified position, and so does a `NaN`.", "Not in TS. Rust's `slice::binary_search`, except that the first of equal elements is always the one found.", "list.binarySearch([1, 3, 5, 7], 5)"),
    e(N("list"), "chunks", "xs, n", "Pieces of `n` elements in order; the last one is shorter when `n` does not divide the length. An empty array gives no pieces; `n` of 0 or less stops the program.", "Not in TS. Rust's `chunks`.", "list.chunks([1, 2, 3, 4, 5], 2)"),
    e(N("list"), "windows", "xs, n", "Every run of `n` neighbours, overlapping: `[1, 2, 3]` with `n = 2` gives `[1, 2]` and `[2, 3]`. None when the array has fewer than `n` elements; `n` of 0 or less stops the program.", "Not in TS. Rust's `windows`.", "list.windows([1, 2, 3, 4], 3)"),
    e(N("list"), "get", "xs, i", "The element at `i` (`none` out of range). The same as `xs[i]`.", "", "list.get([1, 2], 5)"),
    e(N("list"), "set", "xs, i, value", "A new array with the element at `i` changed (`none` out of range).", "The original stays as it is; does not stop out of range.", "list.set([1, 2], 0, 9)"),
    // ---- map
    e(P(Map), "size", "int", "The number of entries.", "", "map.empty<string, int>().size"),
    e(M(Map), "get", "key", "The value of the key.", "`Option` instead of `undefined`.", "map.set(map.empty<string, int>(), \"a\", 1).get(\"a\")"),
    e(M(Map), "has", "key", "Whether the key is present.", "", "map.empty<string, int>().has(\"a\")"),
    e(N("map"), "empty", "", "An empty Map. Keys are `string` or `int`.", "The same as `new Map<K, V>()`.", "map.empty<string, int>()"),
    e(N("map"), "set", "m, key, value", "A new Map with the entry added or changed (insertion order kept).", "The original stays as it is (to change a local variable use the statement `m.set(k, v)`).", "map.set(map.empty<string, int>(), \"a\", 1)"),
    e(N("map"), "get", "m, key", "The value of the key.", "", "map.get(map.empty<string, int>(), \"a\")"),
    e(N("map"), "keys", "m", "The keys as an array (insertion order).", "An array instead of an iterator.", "map.keys(map.empty<string, int>())"),
    e(N("map"), "values", "m", "The values as an array (insertion order).", "An array instead of an iterator.", "map.values(map.empty<string, int>())"),
    e(N("map"), "map", "m, f", "A new Map with changed values.", "", "map.map(map.empty<string, int>(), (k, v) => v + 1)"),
    e(N("map"), "filter", "m, f", "Only the entries that match (also the way to delete).", "Instead of `m.delete`.", "map.filter(map.empty<string, int>(), (k, v) => k !== \"a\")"),
    e(N("map"), "fold", "m, initial, f", "Combines in insertion order.", "", "map.fold(map.empty<string, int>(), 0, (acc, k, v) => acc + v)"),
    // ---- numbers
    e(M(Int), "toString", "radix", "An integer as text; `toString(radix)` with a radix from 2 to 36.", "", "(255).toString(16)"),
    e(M(Float), "toString", "radix", "A float as text (the same form as JS); `toString(radix)` with a radix from 2 to 36 (V8's digits; beyond 2^53 only radix 2, 4, 8, 16, 32).", "", "(0.1 + 0.2).toString()"),
    e(M(Float), "toPrecision", "p", "Text with `p` significant digits (1 to 100; no argument is `toString()`); exponent form when the exponent is below -6 or at least `p`.", "", "(123.456).toPrecision(4)"),
    e(M(Float), "toExponential", "digits", "Text like `1.23e+2` with `digits` fraction digits (0 to 100; no argument: as many as needed).", "", "(123.456).toExponential(2)"),
    e(M(Float), "toFixed", "digits", "Text with `digits` decimal places (0 to 100, rounded from the exact decimal value).", "", "(1.005).toFixed(2)"),
    e(N("Math"), "abs", "x", "The absolute value. `int` for `int`, `float` for `float`.", "", "Math.abs(-3)"),
    e(N("Math"), "sign", "x", "The sign (-1, 0, 1). `int` for `int`, `float` for `float`.", "", "Math.sign(-3)"),
    e(N("Math"), "min", "values", "The smallest value (one or more, all `int` or all `float`).", "Zero arguments are not allowed.", "Math.min(3, 1, 2)"),
    e(N("Math"), "max", "values", "The largest value (one or more).", "Zero arguments are not allowed.", "Math.max(3, 1, 2)"),
    e(N("Math"), "pow", "x, y", "Power (JS rules for NaN and infinity).", "", "Math.pow(2.0, 10.0)"),
    e(N("Math"), "atan2", "y, x", "Arc tangent of two arguments.", "", "Math.atan2(1.0, 1.0)"),
    e(N("Math"), "hypot", "values", "The square root of the sum of squares.", "", "Math.hypot(3.0, 4.0)"),
    e(N("Number"), "isInteger", "x", "Whether the float has an integer value.", "", "Number.isInteger(2.0)"),
    e(N("Number"), "isSafeInteger", "x", "Whether it is an integer value within ±(2^53−1).", "", "Number.isSafeInteger(9007199254740991.0)"),
    e(N("Number"), "isFinite", "x", "Whether it is finite.", "", "Number.isFinite(1.0)"),
    e(N("Number"), "isNaN", "x", "Whether it is NaN.", "", "Number.isNaN(Number.NaN)"),
    // ---- decimal
    e(N("dec"), "parse", "s", "Exact decimal text as a `decimal`.", "Not in TS.", "dec.parse(\"19.99\")"),
    e(N("dec"), "lit", "s", "A `decimal` from literal text.", "Not in TS.", "dec.lit(\"1.50\")"),
    e(N("dec"), "fromInt", "n", "An integer as a `decimal`.", "", "dec.fromInt(3)"),
    e(N("dec"), "add", "a, b", "Addition.", "`+` is not used.", "dec.add(dec.lit(\"0.1\"), dec.lit(\"0.2\"))"),
    e(N("dec"), "sub", "a, b", "Subtraction.", "", "dec.sub(dec.lit(\"1\"), dec.lit(\"0.5\"))"),
    e(N("dec"), "mul", "a, b", "Multiplication.", "", "dec.mul(dec.lit(\"1.5\"), dec.fromInt(2))"),
    e(N("dec"), "round", "d, places", "Rounds to `places` decimal places (0 to 38): halves away from zero (2.345 → 2.35, -2.345 → -2.35). More places than `d` has pads with zeros. `dec.mul` adds the places of its factors, so use it when multiplying repeatedly (beyond 38 digits the program stops).", "TS has no decimal.", "dec.round(dec.mul(dec.lit(\"19.99\"), dec.lit(\"0.075\")), 2)"),
    e(N("dec"), "cmp", "a, b", "Comparison (-1, 0, 1).", "`<` is not used.", "dec.cmp(dec.lit(\"1\"), dec.lit(\"2\"))"),
    e(N("dec"), "toString", "d", "As text (decimal places kept).", "", "dec.toString(dec.lit(\"1.50\"))"),
    // ---- json
    e(N("json"), "fromStr", "text", "JSON text as a `Json` value.", "`Result` instead of the exception of `JSON.parse`. A `\\ud800`-style escape that is not half of a pair gives an `err` (TS reads a string with a lone surrogate, a marmot string cannot hold one).", "json.fromStr(\"[1, 2]\")"),
    e(N("json"), "toString", "value", "JSON text of a `Json` value, or of any data value (records, arrays, Maps …), which is `json.encode`d first: record fields in name order. One call, written straight from the value (no `Json` tree).", "Instead of `JSON.stringify`, whose key order is the order an object was built in (known only for literals); serde_json's `to_string` also takes any value.", "json.toString({ id: \"a\", done: false })"),
    e(N("json"), "toStringPretty", "v", "A `Json` value (or any data value, `json.encode`d first) as indented text: two spaces per level, `\"key\": value`, empty arrays and objects as `[]` and `{}` (serde_json's `to_string_pretty`).", "`JSON.stringify(v, null, 2)`, for a `Json` value (whose key order is known).", "json.toStringPretty({ a: 1 })"),
    e(N("json"), "toWriter", "w, value", "Writes the JSON of any data value into a `BufWriter`'s buffer, as `json.toString(json.encode(value))` would write it (the same text, byte for byte), but from the value itself: no `Json` tree and no string. Returns the number of bytes added (no line ending: `w.writeStr(\"\\n\")` ends a JSONL line).", "serde_json's `to_writer`; not in TS.", "json.toWriter(out, { id: \"a\", done: false })"),
    e(N("json"), "asStr", "v", "The text of a string value, `undefined` for any other.", "serde_json's `Value::as_str`.", "json.asStr(json.encode(\"x\"))"),
    e(N("json"), "asF64", "v", "The number of a number value, `undefined` for any other.", "serde_json's `Value::as_f64`.", "json.asF64(json.encode(1.5))"),
    e(N("json"), "asBool", "v", "The boolean of a boolean value, `undefined` for any other.", "serde_json's `Value::as_bool`.", "json.asBool(json.encode(true))"),
    e(N("json"), "asArray", "v", "The items of an array value, `undefined` for any other.", "serde_json's `Value::as_array`.", "json.asArray(json.encode([1, 2]))"),
    e(N("json"), "asObject", "v", "The entries of an object value as a `Map<string, Json>` (insertion order), `undefined` for any other.", "serde_json's `Value::as_object`.", "json.asObject(json.encode({ a: 1 }))"),
    e(N("json"), "isNull", "v", "Whether the value is `null`.", "serde_json's `Value::is_null`.", "json.isNull(json.encode(1))"),
    e(N("json"), "encode", "value", "Any value (records, arrays, Maps …) as `Json`. `decimal` becomes a string. Record fields come **in name order** (`{ id, title, done }` → `{\"done\":…,\"id\":…,\"title\":…}`): record types have no field order (the same fields make the same type), so this rule always gives the same text. Maps and objects read with `json.fromStr` keep insertion order (as in JS).", "`JSON.stringify` uses the order the object was built in (known only for literals), so it differs; hence the name `json.encode`.", "json.encode({ id: \"a\", done: false })"),
    e(N("json"), "decode", "text", "Reads JSON text as a value of type `T` and checks it (`json.decode<T>(text)`). If it does not fit, says where and why (`$.items[2].title: expected a string, got a number`). A missing `Option` field and `null` are `none`, unknown fields are ignored, `decimal` is a string or a number. Literal types (`\"home\" | \"work\"`) are checked too. A lone-surrogate escape (`\\ud800` without its pair) is an `err`, as in `json.fromStr`.", "Instead of the unchecked assertion `JSON.parse(text) as T`.", "json.decode<Note>(\"{\\\"id\\\": \\\"n1\\\", \\\"text\\\": \\\"hi\\\"}\")"),
    e(N("json"), "get", "value, key", "A field of an object.", "", "json.get(json.encode({ a: 1 }), \"a\")"),
    // ---- capabilities
    e(C(Cap::Fs), "readToString", "path", "Reads a file inside the working folder.", "A capability parameter instead of a global `fs`.", "fs.readToString(\"notes.txt\")"),
    e(C(Cap::Fs), "writeString", "path, text", "Writes a file (creates folders). The number of characters written.", "", "fs.writeString(\"out/a.txt\", \"hi\")"),
    e(C(Cap::Fs), "lines", "path", "The lines of a text file as an array (`\\n` or `\\r\\n` ends a line; the last line needs no ending; an empty file has none). Big files are mapped, not copied through a buffer.", "Instead of `readFileSync(path, \"utf8\").split(/\\r?\\n/)` (the empty last line is not there) or `readline`.", "fs.lines(\"data.jsonl\")"),
    e(C(Cap::Fs), "createWriter", "path", "Opens a buffered writer (type `BufWriter`) on a file that it creates or empties (folders are created). `w.writeStr(text)` and `w.writeLine(text)` (adds `\\n`) return the number of bytes (UTF-8) and only fill a buffer that goes to the file in large chunks; `w.finish()` flushes and closes it and returns `ok(bytes written)` or `err`. A writer that was not ended is flushed when the program ends, before any `fs` read or write, and when `fs.createWriter` is called again on the same path. A failed write shows up in `finish()` (and as a message on stderr if `finish()` is never called).", "Not Node's `fs.createWriteStream` (no streams, callbacks or `drain`); like Rust's `BufWriter<File>`.", "fs.createWriter(\"out.jsonl\")"),
    e(C(Cap::Fs), "appendWriter", "path", "The same as `createWriter`, but the lines are added to the end of the file (flag `a`).", "Not in Node; like Rust's `OpenOptions::new().append(true)`.", "fs.appendWriter(\"log.jsonl\")"),
    e(C(Cap::Fs), "listFiles", "dir", "The `/`-separated relative paths of all files below (code point order).", "", "fs.listFiles(\"docs\")"),
    e(C(Cap::Fs), "tryExists", "path", "`ok(true)` when something is at the path (a file or a folder), `ok(false)` when not; an `err` when that cannot be told (no permission to look).", "Rust's `Path::try_exists`. Not Node's `fs.exists` (deprecated, with a callback) or `existsSync` (swallows errors).", "fs.tryExists(\"notes.txt\")"),
    e(C(Cap::Fs), "createDirAll", "path", "Makes the folder and every folder above it that is missing; nothing to do for a folder that exists. The value is 0.", "Rust's `fs::create_dir_all`; Node's `mkdir(path, { recursive: true })`.", "fs.createDirAll(\"out/reports\")"),
    e(C(Cap::Fs), "removeFile", "path", "Deletes one file (`NOT_FOUND` when it is not there; a folder is an `IO_ERROR`). The value is 0.", "Rust's `fs::remove_file`; Node's `unlink`.", "fs.removeFile(\"out/old.txt\")"),
    e(C(Cap::Fs), "removeDirAll", "path", "Deletes a folder with everything below it. The value is 0. Permission `write` for that path.", "Rust's `fs::remove_dir_all`; Node's `rm(path, { recursive: true })`.", "fs.removeDirAll(\"out/tmp\")"),
    e(C(Cap::Fs), "renameTo", "from, to", "Moves or renames a file or folder (a file that is at `to` is replaced). Both paths need the `write` permission. The value is 0.", "Rust's `fs::rename`, under another name because Node's `fs.rename` takes a callback.", "fs.renameTo(\"a.txt\", \"b.txt\")"),
    e(C(Cap::Fs), "metadata", "path", "`{ isDir, len, modifiedMs }`: whether it is a folder, the size in bytes, and the modification time in milliseconds since 1970 (0 when the system keeps none).", "Rust's `fs::metadata` (`len`, `modified`, `is_dir`); Node's `statSync`.", "fs.metadata(\"notes.txt\")"),
    e(C(Cap::Fs), "readDir", "path", "The entries of one folder (not the ones below), each `{ isDir, name }`, in code point order of the name. `listFiles` goes through the whole tree.", "Rust's `fs::read_dir`; Node's `readdir` (whose order is not defined).", "fs.readDir(\"docs\")"),
    e(C(Cap::Fs), "jsonLines", "path", "A JSON Lines file read lazily: `const r = fs.jsonLines<Row>(path)`, then `r.value.next()` gives `undefined` at the end of the file, else `{ kind: \"ok\" }` with one line decoded as `Row`, or `{ kind: \"err\" }` with the `json.decode` message for that line (reading goes on with the next line). Blank lines are skipped. The file is never in memory whole.", "Node has no lazy JSONL reader; `readFileSync` + `split` + `JSON.parse` reads everything first.", "fs.jsonLines<{ id: int }>(\"rows.jsonl\")"),
    e(C(Cap::Fs), "readBytes", "path", "A file as a `Uint8Array`.", "Node's `readFileSync(path)` gives a `Buffer`; this is the plain `Uint8Array`.", "fs.readBytes(\"image.png\")"),
    e(C(Cap::Fs), "writeBytes", "path, bytes", "Writes the elements of a `Uint8Array` as a file (creates folders). The number of bytes written.", "", "fs.writeBytes(\"out.bin\", new Uint8Array(4))"),
    e(C(Cap::Io), "readStdin", "", "Everything left on standard input as text (invalid UTF-8 becomes U+FFFD). An empty input gives `\"\"`. A test's `io` has an empty input.", "A capability instead of `fs.readFileSync(0, \"utf8\")`.", "io.readStdin()"),
    e(C(Cap::Io), "readLine", "", "The next line of standard input without its `\\n` or `\\r\\n`; `undefined` at the end of the input. Waiting for a line first sends out what `io.writeStr` kept back, so a prompt is seen before the answer is waited for.", "Rust's `stdin().read_line`; Node has no synchronous equivalent.", "io.readLine()"),
    e(C(Cap::Io), "writeStr", "text", "Writes text to standard output and returns the number of bytes (UTF-8). The output goes out in 64 KiB pieces as the program runs (at once when standard output is a terminal), before the program reads standard input or writes a `log` line, and when it ends. Not the `stdout` of the `Exit` that `main` returns, which is written at the end.", "A capability instead of `process.stdout.write`.", "io.writeStr(\"progress... \")"),
    e(C(Cap::Io), "writeLine", "text", "As `writeStr`, followed by `\\n`.", "A capability instead of `console.log`.", "io.writeLine(\"done\")"),
    e(C(Cap::Io), "flush", "", "Sends out what `writeStr` and `writeLine` still keep back. The value is 0.", "", "io.flush()"),
    e(N("paths"), "joinPath", "base, parts", "Each part after the path so far with one `/` between them, left to right (`joinPath(a, b, c)` is `joinPath(joinPath(a, b), c)`). A part that starts with `/` replaces the path so far; an empty path so far gives the part. One argument gives it back.", "Rust's `Path::join` on `/` text, applied part by part; Node's `path.join` also removes `.` and `..` (this does not).", "paths.joinPath(\"out\", \"logs\", \"a.txt\")"),
    e(N("paths"), "fileName", "path", "The last component (`a/b.txt` gives `b.txt`); `undefined` for `\"\"`, `\"/\"` and a path ending in `..`.", "Rust's `Path::file_name`; like Node's `path.basename` but with no `\"\"` result.", "paths.fileName(\"out/a.txt\")"),
    e(N("paths"), "extension", "path", "The text after the last `.` of the file name (`a.tar.gz` gives `gz`, `a.` gives `\"\"`); `undefined` when there is none or the name starts with the only `.` (`.bashrc`).", "Rust's `Path::extension`; Node's `extname` keeps the dot.", "paths.extension(\"out/a.txt\")"),
    e(N("paths"), "parent", "path", "Everything before the last component (`a/b` gives `a`, `a` gives `\"\"`); `undefined` for `\"\"` and `\"/\"`.", "Rust's `Path::parent`; like Node's `dirname` but with no `\".\"` result.", "paths.parent(\"out/a.txt\")"),
    e(N("crypto"), "randomUUID", "", "A random UUID v4 (operating-system randomness). Counts as the `rand` effect (permission `rand`).", "The same as `crypto.randomUUID()` in Node. Unlike a `rand: Rand` capability it is not seeded in tests.", "crypto.randomUUID()"),
    e(C(Cap::Rand), "uuidV7", "clock", "A UUID version 7 with the time first (RFC 9562). A later one also sorts later as text, so reading database rows in id order gives creation order (also within one millisecond).", "Not in TS (`crypto.randomUUID()` is v4); the time comes from the `clock` passed in.", "rand.uuidV7(clock)"),
    e(C(Cap::Log), "info", "message", "One line `info: message` on stderr. Write it as a statement (the returned 0 is not used).", "A capability instead of the global `console.info`.", "log.info(\"started\")"),
    e(C(Cap::Log), "warn", "message", "One line `warn: message` on stderr.", "Instead of `console.warn`.", "log.warn(\"slow\")"),
    e(C(Cap::Log), "error", "message", "One line `error: message` on stderr.", "Instead of `console.error`.", "log.error(\"failed\")"),
    e(C(Cap::Clock), "nowMs", "", "Milliseconds since 1970.", "A capability instead of `Date.now()`.", "clock.nowMs()"),
    e(C(Cap::Clock), "sleepMs", "ms", "Waits for `ms` milliseconds (a test's clock stands still, so it does not wait). The value is 0.", "A capability instead of `setTimeout`/`Atomics.wait`; blocks the thread.", "clock.sleepMs(10)"),
    e(C(Cap::Clock), "monotonicNs", "", "Nanoseconds from a clock that only moves forward (Rust's `Instant`), counted from the first call in the program: for measuring time, `clock.monotonicNs() - start`. Unlike `nowMs` it does not jump when someone sets the system time. A test's clock stands still at 0. Exact as an `int` for 104 days.", "A capability instead of `performance.now()` (which counts milliseconds as a float).", "clock.monotonicNs()"),
    e(M(Recv::Worker), "postMessage", "message, transfer", "Sends `message` to the worker (its `onmessage` gets it as `e.data`) and returns at once. The worker gets a copy (structured clone; a value the sender holds alone moves instead). As a statement, `w.postMessage(t, [t.buffer])` (or `{ transfer: [t.buffer] }`) transfers typed arrays named by local variables: the elements move without a copy and `t` is left detached (length 0). Posting to a worker that ended does nothing.", "The same as TS (only typed arrays' `.buffer` can be transferred; transferring a detached buffer stops the program with `DataCloneError`).", "w.postMessage(7)"),
    e(M(Recv::Worker), "receive", "", "The worker's next event: a `MessageEvent` (`e.type === \"message\"`, the value in `e.data`) for each `self.postMessage`, in order, or an `ErrorEvent` (`e.type === \"error\"`, `e.message`, `e.filename`, `e.lineno`, `e.colno`) when the worker stopped with an error (then it has ended). Waits while a posted message is being handled; `undefined` once every posted message has been handled and its events read, or after `terminate`, so it never waits forever.", "Not in TS: a parent has no event loop to call `w.onmessage` and `w.onerror`, so it reads events itself.", "w.receive()"),
    e(M(Recv::Worker), "terminate", "", "Ends the worker: queued messages are dropped and `receive` gives `undefined`. A message being handled runs to its end, but what it sends is dropped.", "TS stops the running message at once too.", "w.terminate()"),
    e(M(Recv::WorkerScope), "postMessage", "message, transfer", "In a worker's `onmessage`: sends `message` to the parent (an event of its `w.receive()`). Any number per message, so a worker can stream results. Transfer as for `w.postMessage`.", "The same as `self.postMessage` in a TS worker.", "self.postMessage(7)"),
    e(M(Recv::WorkerScope), "close", "", "The worker ends after the message it is handling (what it sent arrives); queued messages are dropped.", "The same as `self.close()` in a TS worker.", "self.close()"),
    e(C(Cap::Env), "get", "name", "The value of the environment variable `name`, or `undefined` when it is not set (or not valid Unicode).", "A capability instead of the global `process.env.NAME`.", "env.get(\"HOME\")"),
    e(C(Cap::Proc), "run", "command, args, input", "Runs a program and waits for it: its exit code and output (UTF-8). The command is found on PATH; `args` are passed as they are (no shell). `input` (optional text) is what the program reads on its standard input (none when left out: an empty input); a program that stops reading early is not an error.", "A capability instead of `child_process.execFileSync(command, args, { input })`; synchronous.", "proc.run(\"git\", [\"--version\"])"),
    e(C(Cap::Net), "get", "url", "One HTTP GET (follows redirects, 10 second limit). 404 and the like are also `ok`.", "A capability instead of `fetch`; synchronous.", "net.get(\"https://example.com\")"),
];

/// One-line descriptions of `Math.f(x: float): float` (names from `stdlib::MATH_F1`).
fn math_f1_doc(name: &str) -> &'static str {
    match name {
        "floor" => "Rounds down.",
        "ceil" => "Rounds up.",
        "round" => "Rounds (JS rule: `-2.5` → `-2`).",
        "trunc" => "Drops the fraction.",
        "fround" => "The nearest 32-bit float.",
        "sqrt" => "Square root.",
        "cbrt" => "Cube root.",
        "exp" => "e to the power.",
        "expm1" => "`exp(x) - 1`.",
        "log" => "Natural logarithm.",
        "log10" => "Base 10 logarithm.",
        "log1p" => "`log(1 + x)`.",
        "log2" => "Base 2 logarithm.",
        _ => "Trigonometric or hyperbolic function (last digits approximate, as the specification allows).",
    }
}

/// One-line descriptions of the std types.
fn type_doc(name: &str) -> (&'static str, &'static str) {
    match name {
        "Option" => (
            "{ kind: \"some\"; value: T } | { kind: \"none\" }",
            "A value that may be missing: TS's `T | undefined` (what `Map.get`, `find`, `xs[i]` and `a?: T` give). Check it with `o !== undefined` (then `o` is the value), or `o ?? fallback`, `o?.field`; `o.kind === \"some\"` and `o.value` work too.",
        ),
        "Result" => ("{ kind: \"ok\"; value: T } | { kind: \"err\"; error: E }", "A result that may fail. Discarding it is an error."),
        "Table" => ("Table<T>", "A database table (`table<T>(name)`). `T` needs `id: string`."),
        "BufWriter" => ("", "A buffered file writer (made only by `fs.createWriter` or `fs.appendWriter`): `w.writeStr(text): int`, `w.writeLine(text): int` and `w.finish(): Result<int, FsError>`. It can be passed to functions; it is not data (no `json.encode`, `equals` or worker messages)."),
        "FsEntry" => ("", "One entry of `fs.readDir`: its `name` (not a path) and whether it is a folder."),
        "FsMetadata" => ("", "What `fs.metadata` gives: `isDir`, `len` (bytes) and `modifiedMs` (milliseconds since 1970, 0 when unknown)."),
        "TextEncoder" => ("", "`new TextEncoder()`: `enc.encode(text): Uint8Array` (UTF-8). A TS built-in."),
        "TextDecoder" => ("", "`new TextDecoder(label?, { ignoreBOM? })`: `dec.decode(bytes): string` (UTF-8, as the WHATWG decoder). A TS built-in."),
        "VecDeque" => ("", "A double-ended queue (marmot extra, Rust's `VecDeque`): `new VecDeque<T>()`, `d.length`, the statements `d.pushBack(x)`, `d.pushFront(x)`, `d.popBack()`, `d.popFront()` and `d.clear()`, and the reads `d.front()`, `d.back()` and `d.get(i)` (`T | undefined`), `d.toVec(): T[]` and `d.clone()`. `const x = d.popFront();` reads and removes. Array `shift` copies the array; this does not. A value like an array (E217); not data."),
        "BinaryHeap" => ("", "A priority queue (marmot extra, Rust's `BinaryHeap`): `new BinaryHeap<T>()`, `h.length`, the statement `h.push(key, item)` (`key` is a number), `h.peek()` and `const top = h.pop();` give `[key, item] | undefined` for the largest key (equal keys come out in the order pushed; push `-key` for the smallest first), and `h.clone()`. A value like an array (E217); not data."),
        "BTreeMap" => ("", "A map sorted by key (marmot extra, Rust's `BTreeMap`): `new BTreeMap<K, V>()` with `K` a `string` (UTF-16 order, as `<` on strings), `int` or `number`. `m.length`, the statements `m.set(k, v)`, `m.delete(k)`, `m.popFirst()`, `m.popLast()` and `m.clear()`, and the reads `m.get(k)`, `m.has(k)`, `m.firstEntry()`, `m.lastEntry()` (`[K, V] | undefined`), `m.keys()`, `m.values()`, `m.entries()`, `m.range(lo, hi)` (`lo <= key < hi`) and `m.clone()`. A value like an array (E217); not data."),
        "JsonLines" => ("JsonLines<T>", "A lazy JSON Lines reader (made only by `fs.jsonLines<T>(path)`): `r.next()` gives `undefined` at the end, else `Result<T, string>` for the next non-blank line. Not data."),
        "BitSet" => ("", "A fixed number of bits, one bit per element (marmot extra): `new BitSet(n, initial?)`, `bs.length`, `bs.get(i): boolean`, the statement `bs.set(i, b)`, `bs.countOnes(): int` and `bs.clone()`. A position outside stops the program. A value like an array (E217); not data (no `json.encode`, `equals` or worker messages)."),
        "Worker" => ("Worker<In, Out>", "A worker (made only by `new Worker`): takes messages `In` and sends `Out` (`workers.md`)."),
        "DedicatedWorkerGlobalScope" => ("DedicatedWorkerGlobalScope<Out>", "A worker's `self` (the second parameter of its module's `onmessage`): `self.postMessage(out)` and `self.close()`."),
        "MessageEvent" => ("{ data: T; type: \"message\" }", "A message: what a worker's `onmessage` gets, and what `w.receive()` gives for each `self.postMessage`. `MessageEvent<T>` in a type."),
        "ErrorEvent" => ("", "A worker's error as its parent receives it: `{ colno: int; filename: string; lineno: int; message: string; type: \"error\" }` (`message` is `Uncaught Error: …` for an exception)."),
        "Json" => ("", "A JSON value."),
        "Cli" => ("", "The command line arguments and `--name value` flags that `main` receives."),
        "Exit" => ("", "The exit code and output that `main` returns."),
        "Check" => ("", "The result of `assertEqual` and `assertTrue`."),
        "FsError" => ("", "An `fs` error."),
        "NetError" => ("", "A `net` error."),
        "NetResponse" => ("", "The response of `net.get` (the body is UTF-8)."),
        "ProcOutput" => ("", "What `proc.run` gives back: the exit code (-1 when a signal ended it) and the output as UTF-8."),
        "ProcError" => ("", "A `proc.run` error: the command was not found, or it could not be started."),
        _ => ("", ""),
    }
}

/// Every entry, with the generated `Math` and constant entries.
fn all_entries() -> Vec<Entry> {
    let mut out: Vec<Entry> = ENTRIES.to_vec();
    for f in stdlib::MATH_F1 {
        out.push(e(N("Math"), f, "x", math_f1_doc(f), "", ""));
    }
    for (ns, names) in [
        ("Math", &["E", "LN10", "LN2", "LOG10E", "LOG2E", "PI", "SQRT1_2", "SQRT2"][..]),
        (
            "Number",
            &[
                "EPSILON",
                "MAX_SAFE_INTEGER",
                "MAX_VALUE",
                "MIN_SAFE_INTEGER",
                "MIN_VALUE",
                "NEGATIVE_INFINITY",
                "NaN",
                "POSITIVE_INFINITY",
            ][..],
        ),
    ] {
        for n in names {
            out.push(e(K(ns), n, "", "Constant.", "", ""));
        }
    }
    out
}

/// The page an entry belongs to.
fn page_of(at: At) -> &'static str {
    match at {
        At::Global => "globals",
        At::Ns("str")
        | At::Method(Recv::Str | Recv::Regex | Recv::TextEncoder | Recv::TextDecoder)
        | At::Prop(Recv::Str) => "string",
        At::Ns("list") | At::Method(Recv::Arr | Recv::ArrArr) | At::Prop(Recv::Arr) => "array",
        At::Ns("map") | At::Method(Recv::Map) | At::Prop(Recv::Map) => "map",
        At::Ns("dec") => "decimal",
        At::Ns("json") => "json",
        At::Ns("paths") => "paths",
        At::Cap(_) => "capabilities",
        At::Method(Recv::Worker | Recv::WorkerScope) => "workers",
        _ => "number",
    }
}

/// The checker's signature of an entry (`None`: the name does not exist — a reference bug).
pub fn sig_of(x: &Entry) -> Option<Sig> {
    match x.at {
        At::Global => stdlib::global_fn(x.name),
        At::Ns(ns) => stdlib::ns_fn(ns, x.name),
        At::Method(r) => stdlib::method(&r.ty(), x.name),
        At::Cap(c) => stdlib::method(&Ty::Cap(c), x.name),
        At::Const(_) | At::Prop(_) => None,
    }
}

/// Type variable names: array methods already use `T` for the element type.
fn var_names(at: At) -> &'static [&'static str] {
    match at {
        At::Method(Recv::Arr | Recv::ArrArr) => &["U", "V", "W"],
        At::Ns("map") => &["K", "V", "U"],
        _ => &["T", "U", "V"],
    }
}

fn show(t: &Ty, vars: &[&str]) -> String {
    let mut s = t.show();
    for (i, v) in vars.iter().enumerate() {
        s = s.replace(&format!("T{i}"), v);
    }
    s
}

fn receiver(at: At) -> String {
    match at {
        At::Global => String::new(),
        At::Ns(ns) | At::Const(ns) => format!("{ns}."),
        At::Method(r) | At::Prop(r) => format!("{}.", r.var()),
        At::Cap(c) => format!("{}.", c.name().to_lowercase()),
    }
}

/// `name<T>(a: A, b?: B, ...c: C[]): R` for one entry.
pub fn signature(x: &Entry) -> Result<String, String> {
    let head = format!("{}{}", receiver(x.at), x.name);
    match x.at {
        At::Prop(_) => return Ok(format!("{head}: {}", x.params)),
        At::Const(ns) => {
            let t = stdlib::ns_const(ns, x.name).ok_or_else(|| format!("{head}: unknown constant"))?;
            return Ok(format!("{head}: {}", t.show()));
        }
        _ => {}
    }
    let sig = sig_of(x).ok_or_else(|| format!("{head}: not in the standard function definitions"))?;
    let names: Vec<&str> = if x.params.is_empty() { Vec::new() } else { x.params.split(", ").collect() };
    if names.len() != sig.params.len() {
        return Err(format!("{head}: {} parameter names, but the definition has {}", names.len(), sig.params.len()));
    }
    let vars = var_names(x.at);
    let k = sig.params.len();
    let ps: Vec<String> = names
        .iter()
        .zip(&sig.params)
        .enumerate()
        .map(|(i, (n, t))| {
            if sig.rest && i + 1 == k {
                let t = show(t, vars);
                let t = if t.contains(' ') { format!("({t})[]") } else { format!("{t}[]") };
                format!("...{n}: {t}")
            } else if i >= sig.min {
                format!("{n}?: {}", show(t, vars))
            } else {
                format!("{n}: {}", show(t, vars))
            }
        })
        .collect();
    let generics = if sig.vars > 0 { format!("<{}>", vars[..sig.vars as usize].join(", ")) } else { String::new() };
    let ret = show(&sig.ret, vars);
    Ok(format!("{head}{generics}({}): {ret}", ps.join(", ")))
}

/// A program in which every example is checked: capabilities and a `notes` table are in scope.
pub fn example_program(example: &str) -> String {
    format!(
        "type Note = {{ id: string; text: string }};\n\
         function square(n: int): int {{\n  return n * n;\n}}\n\
         export function ex(fs: Fs, net: Net, rand: Rand, clock: Clock, log: Log, w: Worker<int, int>, self: DedicatedWorkerGlobalScope<int>, env: Env, proc: Proc, io: Io, out: BufWriter): int {{\n  \
         const v = {example};\n  return 0;\n}}\n"
    )
}

pub const PAGES: &[(&str, &str, &str)] = &[
    ("globals", "Global functions", "Functions called by name, without import."),
    ("string", "Strings", "String methods (positions and lengths in UTF-16 units, as in TS), regular expressions, and `str.*` in code points."),
    ("array", "Arrays", "Array methods and `list.*`. In local variables also the statements `xs.push(…)`, `unshift`, `pop()`, `shift()`, `splice`, `sort(cmp)`, `reverse()` and `xs[i] = v` (only that variable changes, `../builtins.md`)."),
    ("map", "Map", "`Map<K, V>` (K is `string` or `int`, insertion order kept) and `map.*`. In local variables also `new Map<K, V>()`, `new Map(m)` (a copy) and the statements `m.set(k, v)`, `m.delete(k)` and `m.clear()` (only that variable changes, `../builtins.md`)."),
    ("number", "Numbers", "`int` and `float` methods, `Math`, `Number`."),
    ("decimal", "decimal", "Exact decimals `decimal` and `dec.*`."),
    ("json", "JSON", "`Json` values and `json.*`."),
    ("paths", "Paths", "`paths.*`: text operations on `/`-separated paths (no access to the file system; no capability)."),
    ("capabilities", "Capabilities", "Side effects happen only through capability values a function receives as parameters (`fs: Fs`, `net: Net`, `rand: Rand`, `clock: Clock`, `log: Log`, `env: Env`, `proc: Proc`, `io: Io`, `ffi: Ffi`). `ffi: Ffi` has no methods; it is passed as the first argument to C functions declared with `declare function`. The `Db` capability comes from the official package `sqlite` (`marmot add`, docs/rules/10-packages.md)."),
    ("workers", "Workers", "`new Worker(new URL(\"./w.marmot.ts\", import.meta.url), { type: \"module\" }, …capabilities)` runs a module on its own thread; the module exports `function onmessage(e: MessageEvent<In>, self: DedicatedWorkerGlobalScope<Out>, …capabilities): void`, called once per message. Nothing is shared: messages are copied or moved (`../rules/11-workers.md`)."),
    ("types", "Standard types", "Types used without import."),
];

const NOTE: &str = "> Generated by `marmot doc` from the compiler's standard function definitions (`crates/marmot/src/std.rs`, `reference.rs`). Do not edit by hand.\n";

fn code_span(s: &str) -> String {
    if s.contains('`') {
        format!("`` {s} ``")
    } else {
        format!("`{s}`")
    }
}

/// The reference pages: (file name, markdown). `Err` lists names that do not resolve.
pub fn pages() -> Result<Vec<(String, String)>, String> {
    let entries = all_entries();
    let mut errors = Vec::new();
    let mut out = Vec::new();
    for (page, title, intro) in PAGES {
        let mut md = format!("# {title}\n\n{NOTE}\n{intro}\n");
        if *page == "types" {
            for name in stdlib::STD_TYPE_NAMES.iter().filter(|n| crate::official::feature_of_type(n).is_none()) {
                let (def, doc) = type_doc(name);
                let def = match stdlib::std_type(name) {
                    Some(t) => t.show(),
                    None => def.to_string(),
                };
                let lhs = match *name {
                    "Option" => "Option<T>",
                    "Result" => "Result<T, E>",
                    _ => name,
                };
                let line = if def == lhs { lhs.to_string() } else { format!("type {lhs} = {def}") };
                md.push_str(&format!("\n## {name}\n\n```ts\n{line}\n```\n\n{doc}\n"));
            }
            out.push((format!("{page}.md"), md));
            continue;
        }
        for x in entries.iter().filter(|x| page_of(x.at) == *page) {
            let sig = match signature(x) {
                Ok(s) => s,
                Err(e) => {
                    errors.push(e);
                    continue;
                }
            };
            md.push_str(&format!("\n## {}{}\n\n```ts\n{sig}\n```\n\n{}\n", receiver(x.at), x.name, x.doc));
            if !x.ts.is_empty() {
                md.push_str(&format!("\n- Differs from TS: {}\n", x.ts));
            }
            if !x.example.is_empty() {
                md.push_str(&format!(
                    "{}- Example: {}\n",
                    if x.ts.is_empty() { "\n" } else { "" },
                    code_span(x.example)
                ));
            }
        }
        out.push((format!("{page}.md"), md));
    }
    let mut summary = format!("# Summary\n\n{NOTE}\n- [API reference](README.md)\n");
    let mut readme = format!(
        "# API reference\n\n{NOTE}\nSignatures, one-line descriptions, differences from TS and examples of the standard functions, methods, capabilities and types. \
         For supported, forbidden and excluded status and alternatives see the [TS built-ins table](../builtins.md); for the language rules see the [one-page rules](../marmot-rules.md).\n\n"
    );
    for (page, title, intro) in PAGES {
        summary.push_str(&format!("  - [{title}]({page}.md)\n"));
        readme.push_str(&format!("- [{title}]({page}.md) — {intro}\n"));
    }
    out.push(("SUMMARY.md".into(), summary));
    out.push(("README.md".into(), readme));
    if errors.is_empty() {
        Ok(out)
    } else {
        Err(errors.join("\n"))
    }
}

/// Every example with its entry name, for the verifier test.
pub fn examples() -> Vec<(String, String)> {
    all_entries()
        .iter()
        .filter(|x| !x.example.is_empty())
        .map(|x| (format!("{}{}", receiver(x.at), x.name), x.example.to_string()))
        .collect()
}

/// The documented name closest to `name` (one or two letters off, or the same in another case):
/// for "did you mean" in an unknown-method or unknown-function error. `recv` picks the methods
/// of that receiver type; `None` picks globals and namespace functions.
pub fn similar(recv: Option<Recv>, name: &str) -> Option<&'static str> {
    fn dist(a: &str, b: &str) -> usize {
        let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
        let mut prev: Vec<usize> = (0..=b.len()).collect();
        for i in 1..=a.len() {
            let mut cur = vec![i];
            for j in 1..=b.len() {
                let sub = prev[j - 1] + usize::from(a[i - 1] != b[j - 1]);
                cur.push(sub.min(prev[j] + 1).min(cur[j - 1] + 1));
            }
            prev = cur;
        }
        prev[b.len()]
    }
    let all = all_entries();
    let mut best: Option<(usize, &'static str)> = None;
    for x in ENTRIES.iter().chain(all.iter()) {
        let hit = match (x.at, recv) {
            (At::Method(r) | At::Prop(r), Some(want)) => r == want,
            (At::Global | At::Ns(_), None) => true,
            _ => false,
        };
        if !hit || x.name == name {
            continue;
        }
        let d = dist(&x.name.to_lowercase(), &name.to_lowercase());
        if d <= 2 && d < name.chars().count() && best.is_none_or(|(b, n)| (d, x.name) < (b, n)) {
            best = Some((d, x.name));
        }
    }
    best.map(|(_, n)| n)
}
