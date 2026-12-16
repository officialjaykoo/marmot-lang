# simd: whole typed arrays at once (marmot)

`simd` is a marmot namespace, not a TS built-in. Each function gives exactly what the element-by-element TS loop next to it gives, so a program can be checked against Node by writing that loop. The runtime runs them as plain loops over the packed elements (no call or conversion per element where the kinds allow), which the Rust compiler can turn into vector instructions.

| Function | Result | The same as |
|---|---|---|
| `simd.add(a, b)` / `sub` / `mul` / `div` / `minimum` / `maximum` | a new typed array of `a`'s kind | `r[i] = a[i] + b[i]` (`Math.min`/`Math.max` for `minimum`/`maximum`) stored into a new `K(a.length)`, with K's conversion |
| `simd.scale(a, k)` | a new typed array of `a`'s kind | `r[i] = a[i] * k` |
| `simd.sum(a)` | `number` | the sum in four lanes (below) |
| `simd.sumFast(a)` | `number` | the sum with the CPU's vector width (1.4x faster than `sum` on a 200k-element `Float64Array`); **the last digits depend on the CPU**, so it is not what the TS loop or `simd.sum` gives. Exact for integer-valued data below 2^53. |
| `simd.dot(a, b)` | `number` | Σ `a[i] * b[i]`, in four lanes |
| `simd.matmul(a, b, m, k, n)` | a new typed array of `a`'s kind with `m * n` elements | the triple loop below, bit for bit |
| `simd.matmulFast(a, b, m, k, n)` | the same shape of result | (official package `tensor`) the same product, **not** bit-identical (below) |
| `simd.amin(a)` / `simd.amax(a)` | `number` | `Math.min(...a)` / `Math.max(...a)`: `Infinity` / `-Infinity` when empty, NaN if any is NaN |

- `a` and `b` are the same kind (E201) and the same length (else the program stops: `RangeError`).
- **Four lanes:** `sum` and `dot` add element `i` into lane `i % 4` (for the part that fills whole groups of four, then the rest in order into lanes 0, 1, …), then return `(l0 + l1) + (l2 + l3)`. Floating-point addition is not associative, so this fixed order is part of the result, the same on every machine. For integer kinds with sums below 2^53 the order does not matter.
- Integer kinds compute exactly and convert on store: `simd.add` on two `Int32Array`s wraps as ToInt32 does (`2147483647 + 1` is `-2147483648`), on `Uint8Array` modulo 256.

## Matrix product: `matmul` and `matmulFast`

Matrices are row-major typed arrays: `a` is `m`×`k` (`a.length === m * k`), `b` is `k`×`n`, the result is `m`×`n`. Both must be `Float64Array`, or both `Float32Array` (E201 for the integer kinds: make a `Float64Array` first). A length that does not match the sizes stops the program (`RangeError`). For matrices whose sizes the checker verifies, see [tensor](tensor.md).

`simd.matmul(a, b, m, k, n)` is **exactly** this TS, on every machine:

```ts
const c = new Float64Array(m * n); // the kind of a
for (let i = 0; i < m; i++)
  for (let j = 0; j < n; j++) {
    let s = 0;
    for (let p = 0; p < k; p++) s += a[i * k + p] * b[p * n + j];
    c[i * n + j] = s;
  }
```

Every element is a left-to-right sum of products in doubles (one multiply, one add; never a fused multiply-add), converted once when stored (`Float32Array` rounds like `Math.fround`). The kernel computes a 4x8 block of outputs at once and uses the widest vector unit of the CPU (`pulp`); neither changes any result. Timings: `tests/perf/README.md` (*Batch 5b*).

`simd.matmulFast(a, b, m, k, n)` uses the `gemm` crate (blocked, fused multiply-add, CPU dispatch; `Float32Array` sums in single precision). It is faster than `matmul` but **its last bits depend on the CPU**, so it is not what the TS loop gives, and a program using it can print different digits on another machine. Use it where a tiny rounding difference does not matter (training loops), and `matmul` where the output must be reproducible or compared with Node.
