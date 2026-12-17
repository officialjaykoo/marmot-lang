# TS built-ins: String

Positions and lengths are UTF-16 units, as in TS. To count code points use the different names `str.charCount`, `str.chars`, `str.sliceChars`.

| Name | Status | Notes and alternatives |
|---|---|---|
| `length` | supported | number of UTF-16 units |
| `at(i)` | supported | `Option<string>` (JS `undefined` → `none`). Stops the program when `i` is half of a character past U+FFFF (E213 page) |
| `charAt(i)` | supported | out of range gives `""`. Stops the program when `i` is half of a character past U+FFFF (JS gives a lone surrogate; `s.codePointAt(i)` gives its number) |
| `codePointAt(i)` | supported | `Option<int>` |
| `indexOf(s, from?)` / `lastIndexOf(s, from?)` | supported | UTF-16 positions as in JS (`tests/diff/search-positions`) |
| `includes(s, from?)` / `startsWith(s, from?)` / `endsWith(s, end?)` | supported | |
| `slice(a, b?)` / `substring(a, b?)` | supported | negative and reversed ranges as in JS. A cut inside a character past U+FFFF stops the program (the message names the call and the position) |
| `padStart(n, s?)` / `padEnd(n, s?)` | supported | stops the program when the fill is cut inside a character past U+FFFF |
| `repeat(n)` | supported | a negative count stops the program |
| `concat(...s)` | supported | |
| `trim` / `trimStart` / `trimEnd` | supported | JS's definition of white space (Unicode spaces and line breaks) |
| `toLowerCase` / `toUpperCase` | supported | Unicode rules without a locale (`"ß"` → `"SS"`) |
| `split(sep)` | supported | the separator is a string or a regular expression without flags (a `g` flag is E115). `split("")` and regular expressions work in UTF-16 units like JS; cutting a character beyond U+FFFF (an emoji) in half stops the program (JS gives a lone surrogate; for whole characters use `str.chars(s)`) |
| `replace(a, b)` / `replaceAll(a, b)` | supported | the pattern is a string. The replacement patterns `$&`, `` $` ``, `$'`, `$$` are as in JS |
| `toString()` | supported | |
| `s[i]` | forbidden E107 | `s.at(i)`, `s.charAt(i)` |
| `charCodeAt(i)` | supported where `0 <= i < s.length` is known (a counted loop `for (let i = 0; i < n; i++)` whose bound is `s.length`, or where `i < s.length && ...` / `if (i < s.length)` is tested inside it; the same facts as `xs[i]`; a `while` or `i <= n` loop is not enough); elsewhere E205 | the UTF-16 code unit as an `int` (the same as TS); otherwise `codePointAt(i)` (`none` instead of NaN out of range; the whole character instead of half of a pair) |
| `substr` | forbidden E205 | `slice`, `substring` (a legacy method from Annex B of the specification) |
| `match` / `matchAll` / `search` | forbidden E205 | `re.test(s)`, `s.split(re)`, `indexOf` + `slice` |
| `localeCompare` / `normalize` / `toLocale*Case` | forbidden E205 | `str.cmp(a, b)` (UTF-16 order, the same as TS `<`); `str.cmpCodePoints(a, b)` for code point order |
| `replace(re, t)` / `replaceAll(re, t)` with a regular expression | supported | the replacement is text (`$1`, `$&`, `` $` ``, `$'`, `$$` as in JS), not a function; the only flag is `g` (`replaceAll` needs it, as in TS); no named groups (E115). Matching runs in UTF-16 units; a match that would cut a character beyond U+FFFF stops the program (exit code 101) |
| `String(x)` | supported | numbers, booleans, strings and values that may be missing; the same text as a template `` `${x}` `` |
| `"a" + x` | supported | `x` a number, boolean or a value that may be missing (`"aundefined"`); other values are E204 (use a template) |

