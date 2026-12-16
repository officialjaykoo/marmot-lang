# BitSet (marmot)

`BitSet` is a marmot type, not a TS built-in (TS has no bit set, so no TS name changes meaning). It holds a fixed number of bits packed 64 to a word: one bit per number instead of one byte (`boolean[]`) or eight (`number[]`). A sieve to 200M needs 25 MB instead of 200 MB, and it is faster too (`tests/perf/README.md`, *BitSet*).

It is a value, like an array: `bs.set(i, b)` changes the local variable `bs` (a statement of its own), and storing `bs` under a second name and then changing it is E217 (`bs.clone()` makes a copy). It is not data: no `json.encode`, `equals`, `===`, template string or worker message.

| Use | Result | Meaning |
|---|---|---|
| `new BitSet(n)` / `new BitSet(n, initial)` | `BitSet` | `n` bits, all `false` (or all `initial`); `n` is an `int` from 0 to 2^40 |
| `bs.length` | `int` | the number of bits (never changes) |
| `bs.get(i)` | `boolean` | bit `i`; a position outside `0..length` stops the program (`RangeError: BitSet position 130 outside 0..130`, exit 101) |
| `bs.set(i, b);` | statement | sets bit `i` to `b`; same stop outside |
| `bs.countOnes()` | `int` | how many bits are `true` (a popcount per word) |
| `bs.clone()` | `BitSet` | a copy that shares nothing |

```ts
function countPrimes(n: int): int {
  let flags = new BitSet(n + 1, true);
  let count = 0;
  for (let i = 2; i <= n; i++) {
    if (flags.get(i)) {
      count++;
      for (let j = i * 2; j <= n; j += i) flags.set(j, false);
    }
  }
  return count;
}
```

Names follow `docs/rules/09-naming.md`: `get`, `set`, `countOnes` and `clone` are Rust's (`BitVec`, `FixedBitSet`), `length` is the TS name for "how many". A position that is not known to be inside is a stop, not an `Option` like `xs[i]` (a bit has no "missing" value); test `i < bs.length` first where `i` may be outside.

Node: `tests/diff/driver.mjs` has a small `BitSet` class with the same methods, so a program that uses `BitSet` also runs under Node (`tests/diff/bitset.marmot.ts`).
