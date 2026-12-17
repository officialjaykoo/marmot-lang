# TS built-ins: JSON · Map · Set · Object · Date

| Name | Status | Notes and alternatives |
|---|---|---|
| `JSON.parse` | forbidden E108 | `json.fromStr(text): Result<Json, string>` |
| `JSON.stringify(v, null, space?)` | as in Node (literal key order; E108 where the order is unknown) | for other records `json.toString(value)` (keys in name order) |
| `Map`: `get` `has` `size` | supported | `get` gives `Option<V>` |
| `Map`: `for (const [k, v] of m)` | supported | insertion order |
| `Map`: `set` `delete` `clear` | supported (local variables, statements only) | the table above |
| `Map`: `forEach((v, k) => …)` | supported | as for arrays |
| `Map`: `keys` `values` `entries` | `[...m.keys()]`, `[...m.values()]`, `for (const k of m.keys())`, `for (const [k, v] of m.entries())` supported; elsewhere E205 | `map.keys(m)`, `map.values(m)`, `for...of` |
| `new Map<K, V>()` / `new Map(m)` | supported | an empty Map / a copy. `map.empty<K, V>()` works too |
| `Set` | supported | `new Set<T>()`, `new Set(xs)`, `add` `has` `delete` `clear` `size`, insertion order, SameValueZero, and the ES2025 `union` `intersection` `difference` `symmetricDifference` `isSubsetOf` `isSupersetOf` `isDisjointFrom` (`tests/diff/set-methods.marmot.ts`) |
| `TextEncoder` / `TextDecoder` | supported (UTF-8 only) | `encode`; `decode` of a `Uint8Array` with `ignoreBOM`. `fatal: true`, `stream`, `encodeInto`, other labels: E205 (`tests/diff/text-codec.marmot.ts`) |
| `Object.keys` / `values` / `entries` / `assign` | forbidden E108 | records have a fixed shape and do not need them; for Maps `map.keys(m)` and the like; copy with `{ ...o }` |
| `Date` / `Date.now()` | forbidden E300 | `clock.nowMs()` of the `clock: Clock` capability. Date arithmetic and formatting are excluded |
