# TS built-ins: Number

| Name | Status | Notes and alternatives |
|---|---|---|
| `Number.isInteger` `isSafeInteger` `isFinite` `isNaN` | supported | float argument |
| `MAX_SAFE_INTEGER` `MIN_SAFE_INTEGER` | supported | int constants |
| `EPSILON` `MAX_VALUE` `MIN_VALUE` `POSITIVE_INFINITY` `NEGATIVE_INFINITY` `NaN` | supported | float constants |
| `x.toFixed(d)` | supported | `d` from 0 to 100, rounded on the exact decimal value (`(1.005).toFixed(2)` → `"1.00"`) |
| `x.toString(radix?)` / `n.toString(radix?)` | supported | radix 2 to 36 with V8's digit algorithm (`tests/diff/number-format`); a float beyond 2^53 only in radix 2, 4, 8, 16, 32 (else the program stops: V8 fills the digits it cannot tell apart in a way not worth copying) |
| `x.toPrecision(p?)` / `x.toExponential(d?)` | supported | float receivers; exact decimal value rounded half up |
| `Number(s)`, `parseInt(s, radix?)`, `parseFloat(s)`, `Number.parseInt`, `Number.parseFloat` (`s` is a `string`) | supported | exactly as in Node (NaN on failure). `toInt(s)` and `str.toFloat(s)` return an `Option` instead |
| `isNaN(x)` / `isFinite(x)` | supported | for a number: `Number.isNaN` / `Number.isFinite` (JS first converts the argument; a string or boolean argument is E201) |
| `Number(x)` with a non-string | forbidden E201 | `toInt`, `toFloat` (`NaN` and `Infinity` themselves are supported) |

