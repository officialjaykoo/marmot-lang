# TS built-ins: Array

Methods that return a new array are in the table below; methods that change a local variable (`push`, `sort` …) are in the table above. Pass callbacks as arrow functions written in place.

| Name | Status | Notes and alternatives |
|---|---|---|
| `length` | supported | |
| `at(i)` | supported | `Option<T>` |
| `xs[i]` | supported | `T` where the loops show `i` is a position, else `Option<T>` (TS's `T \| undefined`) that works in conditions, comparisons and arithmetic as in TS (rules, *Reading `xs[i]`*) |
| `map` / `filter` / `some` / `every` | supported | the callback takes `(x, i)` |
| `find` / `findLast` | supported | `Option<T>` |
| `findIndex` / `findLastIndex` | supported | -1 when not found |
| `reduce` / `reduceRight` | supported | the initial value is required (so an empty array never gives a TypeError) |
| `includes(x, from?)` / `indexOf(x, from?)` / `lastIndexOf(x, from?)` | supported | arrays of primitive values (numbers, strings, booleans) only |
| `join(sep?)` | supported | `string[]`, `number[]`, `int[]`, `boolean[]` (each value as TS writes it) |
| `slice(a?, b?)` | supported | `xs.slice()` is a copy; `xs.slice().sort(cmp)` and `[...xs].reverse()` change that copy (they run as `toSorted` / `toReversed`) |
| `concat(...arrays)` | supported | array arguments only |
| `flat(depth?)` | supported | `T[][]`; a literal depth 0 to 8 is `flat()` repeated (the type needs a known depth) |
| `flatMap(f)` | supported | `f` returns an array |
| `toSorted(cmp?)` | supported | Without a compare function `string[]` only (UTF-16 order, the same as the JS default — this avoids the trap of sorting numbers as text). With one, the compare function returns any number (NaN counts as 0) and is called exactly as Node calls it: the runtime runs V8's TimSort (`array-sort.tq`, after CPython's `listsort`), so a compare function that counts its calls or is not a consistent order gives Node's result (`tests/diff/sort-order`) |
| `toReversed()` / `toSpliced(...)` / `with(i, x)` | supported | ES2023 |
| `push` `pop` `shift` `unshift` `splice` `sort` `reverse` | supported (local variables, statements only) | the table above |
| `fill` `copyWithin` | forbidden E106 | the table above |
| `forEach` | supported | as a statement with an arrow function written in place (`(x)`, `(x, i)`): it runs as `for (const x of xs)` (`return` goes on with the next element). Other forms are E205 |
| `keys` / `values` / `entries` | forbidden E205 | `for...of`, `for (let i = 0; i < xs.length; i++)` |
| `Array.from` / `Array.of` / `Array.isArray` / `new Array` | forbidden E108 | `range(a, b)`, `[...]`; the checker knows the type |

