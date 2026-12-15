# TS built-ins: Math

`Math` is a namespace (it cannot be stored as a value).

| Name | Status | Notes and alternatives |
|---|---|---|
| `abs` `sign` `min` `max` | supported | int with int gives int, float with float gives float. `min`/`max` take one argument or more; NaN and ±0 rules as in JS |
| `floor` `ceil` `round` `trunc` `fround` | supported | float → float. `round` follows the JS rule (`-2.5` → `-2`) |
| `sqrt` `cbrt` `exp` `expm1` `log` `log10` `log1p` `log2` | supported | float → float |
| `sin` `cos` `tan` `asin` `acos` `atan` `sinh` `cosh` `tanh` `asinh` `acosh` `atanh` | supported | the last digit is approximate (the specification allows it) |
| `pow(x, y)` `atan2(y, x)` | supported | JS rules (`pow(1, Infinity)` is NaN and so on) |
| `hypot(...x)` | supported | |
| `PI` `E` `LN2` `LN10` `LOG2E` `LOG10E` `SQRT2` `SQRT1_2` | supported | float constants |
| `random` | forbidden E300 | the `rand: Rand` capability |
| `clz32` `imul` | excluded | 32-bit integer only (marmot's int is 64-bit) |

