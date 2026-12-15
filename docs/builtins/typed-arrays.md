# TS built-ins: Typed arrays

`Int8Array`, `Uint8Array`, `Uint8ClampedArray`, `Int16Array`, `Uint16Array`, `Int32Array`, `Uint32Array`, `Float32Array` and `Float64Array`. Elements are stored packed (1, 2, 4 or 8 bytes), as in JS. An element of an integer kind reads as `int`, of `Float32Array`/`Float64Array` as `number`. A write converts as JS does (ToInt8 … ToUint32 wrap, `Uint8ClampedArray` rounds half to even and clamps, `Float32Array` rounds like `Math.fround`, NaN becomes 0 in integer kinds). `BigInt64Array` and `BigUint64Array` are excluded (no `bigint`).

A typed array is a value like an array (copied only when one side changes it). What would make two names share memory in TS is refused: `subarray`, `buffer`, `DataView`, and changing a typed array that another name holds (E217, E106). Behaviour checks: `tests/diff/typed-arrays.marmot.ts` (Node output), `tests/native/simd`, `tests/ffi/edges`.

| Name | Status | Notes and alternatives |
|---|---|---|
| `new K(n)` | supported | `n` zeros (a `number` length is cut to its integer part, as JS ToIndex does); a negative or too large length stops the program (RangeError) |
| `new K(xs)`, `K.from(xs)` | supported | from a `number[]` (or `int[]`) or another typed array, each element converted |
| `t.length` | supported | `int` |
| `t[i]` | supported | `int` / `number` where the loops show `i` is a position, else `Option` (`undefined` outside), as for arrays |
| `t[i] = x` | supported (local variables) | outside the array nothing happens, as in JS |
| `for (const x of t)`, `[...t]` | supported | `[...t]` is a `number[]` / `int[]` |
| `at(i)` | supported | `Option`; negative positions count from the end |
| `indexOf(x, from?)` / `lastIndexOf(x, from?)` / `includes(x, from?)` | supported | `includes` finds NaN, `indexOf` does not (as in JS) |
| `join(sep?)` / `toString()` | supported | each value as JS writes it |
| `slice(a?, b?)` | supported | a copy |
| `toSorted()` / `toReversed()` / `with(i, x)` | supported | number order (-0 before +0, NaN last); `with` outside the array stops the program (RangeError) |
| `sort()` / `reverse()` / `fill(x, a?, b?)` / `set(src, offset?)` | supported (local variables, statements only) | `set` from a `number[]` or a typed array; one that does not fit stops the program (RangeError) |
| `sort(cmp)` | forbidden E205 | `t = K.from([...t].toSorted(cmp));` |
| `map` / `filter` / `reduce` / `forEach` / `some` / `every` / `find…` | forbidden E205 (not yet) | `K.from([...t].map(f))` (`K.from` converts as the typed array method does), or `for...of` |
| `subarray` / `buffer` / `byteOffset` / `byteLength` / `DataView` / `ArrayBuffer` | forbidden E205 | `slice` (a copy); bytes = `length` × element size |
| `copyWithin` / `keys` / `values` / `entries` | forbidden E205 | a `for` loop over the positions |
| `a === b` | forbidden E209 | `equals([...a], [...b])` (TS compares identity) |
| `` `${t}` ``, `JSON.stringify(t)` | forbidden E204, E108 | `` `${t.join()}` ``, `JSON.stringify([...t])` |
| `equals`, `json.encode`, Map keys | forbidden E201 | spread into an array first |

Whole-array arithmetic is the marmot namespace `simd` ([simd](simd.md)). C functions take a typed array as a pointer to its elements (rules, section 5 *capabilities*, `ffi`).
