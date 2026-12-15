# simd: whole typed arrays at once (marmot)

`simd` is a marmot namespace, not a TS built-in. Each function gives exactly what the element-by-element TS loop next to it gives, so a program can be checked against Node by writing that loop. The runtime runs them as plain loops over the packed elements (no call or conversion per element where the kinds allow), which the Rust compiler can turn into vector instructions.

| Function | Result | The same as |
|---|---|---|
| `simd.add(a, b)` / `sub` / `mul` / `div` / `min` / `max` | a new typed array of `a`'s kind | `r[i] = a[i] + b[i]` (`Math.min`/`Math.max` for `min`/`max`) stored into a new `K(a.length)`, with K's conversion |
| `simd.scale(a, k)` | a new typed array of `a`'s kind | `r[i] = a[i] * k` |
| `simd.sum(a)` | `number` | the sum in four lanes (below) |
| `simd.dot(a, b)` | `number` | Σ `a[i] * b[i]`, in four lanes |
| `simd.minOf(a)` / `simd.maxOf(a)` | `number` | `Math.min(...a)` / `Math.max(...a)`: `Infinity` / `-Infinity` when empty, NaN if any is NaN |

- `a` and `b` are the same kind (E201) and the same length (else the program stops: `RangeError`).
- **Four lanes:** `sum` and `dot` add element `i` into lane `i % 4` (for the part that fills whole groups of four, then the rest in order into lanes 0, 1, …), then return `(l0 + l1) + (l2 + l3)`. Floating-point addition is not associative, so this fixed order is part of the result, the same on every machine. For integer kinds with sums below 2^53 the order does not matter.
- Integer kinds compute exactly and convert on store: `simd.add` on two `Int32Array`s wraps as ToInt32 does (`2147483647 + 1` is `-2147483648`), on `Uint8Array` modulo 256.
