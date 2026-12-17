# TS syntax: Accepted (same meaning as TS)

| TS | In marmot |
|---|---|
| `number` | TS's number (a double). Integer literals, `.length`, indexes and `intDiv` are `int`, a number that is an integer; mixed with `number` it is the same double. `1 / 2` is `0.5`, `[1, 2.5]` is `number[]`, `let s = 0; s += 0.5;` makes `s` a `number`. |
| `NaN`, `Infinity` | the numbers |
| `-0`, `-(0)`, `0 * -1`, `-4 % 2`, `[-0, 1]` | TS's negative zero, as a `number` (an `int` has no `-0`, so such a literal or constant expression is never an `int`): `1 / -0` is `-Infinity`, `JSON.stringify(-0)` and `` `${-0}` `` are `"0"`, an array mixing it with integers is a `number[]` (`tests/diff/negative-zero.marmot.ts`). An `int` that is 0 at run time is `+0` (`docs/rules/07-guarantees.md`) |
| `s.charAt(i)`, `s.at(i)`, `s.slice(a, b)`, `s.substring(a, b)`, `padStart`/`padEnd` at a position inside a character past U+FFFF | the program stops with the call and the position (TS gives a lone surrogate; a marmot string is UTF-8 and never turns it into U+FFFD). Cuts at character boundaries are as in TS; `s.codePointAt(i)` still gives the number (`tests/native/loneSurrogate`, `docs/errors/E213.md`) |
| `"\ud800"` (an unpaired surrogate escape in a string, template or type literal) | E213, see the page; `"\ud83d\ude00"` (both halves) is the character |
| `a + b` with a string and a number or boolean | the text, as TS writes the number (`"n = " + 1.5`) |
| `a < b` on strings | UTF-16 order, as TS (`str.cmp`); code point order is `str.cmpCodePoints(a, b)` |
| `&`, `\|`, `^`, `~`, `<<`, `>>`, `>>>`, `**` (and `&=`, `\|=`, `**=` …) | ECMAScript ToInt32 / ToUint32 semantics; `**` is `Math.pow` |
| `xs.join(",")` on `number[]`, `int[]`, `boolean[]` | each value as TS writes it |
| `T \| null`, `T \| undefined` | two different "maybe missing" types (`Option<T>` is `T \| undefined`). A present value goes where one may be missing. |
| `null`, `undefined` | the missing value of a declared type (`let best: Item \| null = null;`) |
| `x === null`, `x !== undefined`, `x == null`, `x != null` | presence tests; afterwards `x` is the value (also `if (x)`, an early `return`, `&&`, `\|\|`, `?:`, and a `let` after `x = value`) |
| `a ?? b`, `x ??= v` | `b` is evaluated only when `a` is missing |
| `a?.b`, `a?.m(x)`, `a?.[i]`, chains `a?.b.c?.d` | undefined when `a` is missing, the rest is skipped |
| `if (x)`, `while (n)`, `!s`, `a && b` in conditions | TS truthiness: `false`, `0`, `NaN`, `""`, `null`, `undefined` are false |
| `a?: T` property | may be left out of a record literal (it is `undefined`) |
| `f(x?: T)`, `f(x: T = v)`, `f(x = 10)` | may be left out of a call; a default is used when the argument is `undefined` |
| `interface A { … }`, `interface B extends A { … }` | a record type; B has A's fields too |
| passing a record with more fields where fewer are expected | TS structural typing (the value is copied; values are never shared, so the result is the same) |
| `enum Dir { Up = "UP", Down = "DOWN" }` | `Dir` is `"UP" \| "DOWN"`; `Dir.Up` is `"UP"`; `case Dir.Up:` |
| `enum Level { Low, Mid, High = 10 }` | integer members counting from 0; `Level` is `int` |
| `Level[n]`, `Dir["Up"]` | the member's name, or `undefined` (TS's reverse mapping; `n` is a name or a number literal) / the member |
| `switch (n) { case 1: … case -1: … case Level.High: … }` | a numeric `switch` compares with `===` (NaN matches nothing) |
| `String(x)`, `"n = " + n`, `"a" + maybe` | as in TS (`undefined`, `null`, `true`, numbers as JS writes them) |
| `Number(s)`, `parseInt(s, radix?)`, `parseFloat(s)`, `Number.parseInt/parseFloat` | `s` is a `string`; the result is a `number` exactly as in Node (white space, `0x`/`0o`/`0b`, `Infinity`, prefixes, `-0`, NaN; `parseInt` radix 2–36, `0x` stripped for 0 or 16) |
| `[A, B]` tuple types | `t[0]` (literal index) is an `A`; `[a, b]` is a tuple where one is expected |
| `x as T` (widening), `as const`, `satisfies T` | checked; no change at run time |
| `const { a, b: c } = r;`, `const [x, y = 0] = t;` | destructuring (also in parameters, arrow parameters, `for (const { a } of xs)` and `for (const [a, b] of pairs)` over an array of 2-tuples) |
| `[a, b] = [b, a];` | all right-hand values are read first |
| `const f = (x: T): R => …;` at top level | a function |
| `function` or `const f = (…): R => …` inside a function | a function value; it may use the variables around it (a closure) |
| `let count = 0; const inc = () => count++;` | a closure that rebinds a captured `let`: the variable is shared, as in TS (it is not narrowed by `x !== undefined`) |
| `function log(s: string): void { … }`, `(x: T) => void`, `return;` | `void` return type; the value is `undefined` |
| `return x++;`, `const id = next++;`, `() => count++`, `() => (total += x)` | the value TS gives (old value for `x++`, new for `++x` and `x += v`) |
| `xs.forEach((x, i) => { … });`, `m.forEach((v, k) => { … });` | the loop `for (const x of xs)`; `return` goes on with the next element; the body may change outer variables |
| `xs.sort((a, b) => a.price - b.price)`, `toSorted(cmp)` | the comparison may return any number; it is called in exactly the order Node's TimSort calls it (counting calls or an inconsistent comparison gives Node's result) |
| `` `${m.get(k)}` ``, `` `${x}` `` with `x: T \| null` | `undefined` / `null` when missing, as in TS |
| arrow functions, `function (x: T): R { … }`, function types `(x: A) => R` | function values: stored, passed, returned and called (`f(x)`, `o.f(x)`, `make()(x)`) |
| `xs.map(f)` with a named function or a variable | `xs.map((x, i) => f(x))`: `f` gets the arguments it takes |
| `throw new Error("…")`, `try { … } catch (e) { … } finally { … }` | exceptions; `e` is an `Error` (`message`, `name`) |
| `class X extends Error { constructor(…) { super(…); … } }`, `e instanceof X` | error classes; `instanceof` narrows `e` |
| an exception nothing catches | exit code 1, `marmot: uncaught exception: …` on stderr |
| `while`, `do … while`, `break`, `continue`, `switch`, `for…of`, `for (init; test; update)` (`i <= n`, `i--`, `i += k`, `i *= 2`, `i = i + 1`, `for (let i = 0, j = n; i < j; i++, j--)`) | as in TS (termination is checked; see the rules) |
| `xs[i]` in a condition, a comparison or arithmetic (`if (xs[i])`, `!xs[i]`, `xs[i] > 3`, `xs[i + 1] + 1`, `xs[i] === 5`) | the TS result, `undefined` outside the array (`NaN`, false …); `xs[i]` is the element itself where the loops show `i` is a position; `grid[r][c]` with a missing row stops the program like TS's `TypeError` |
| `if (xs.length > 0) { xs[0] }`, `xs.length === 0 ? d : xs[0]`, `if (xs.length === 0) return …; xs[xs.length - 1]`, `if (i >= 0 && i < xs.length) xs[i]` (`int` `i`, names the function never changes) | `xs[i]` is the element itself, as the guard shows the position exists; `xs[i] ?? d` and `unwrapOr(xs[i], d)` on such an element give the element |
| `c === "A"` with `c: string \| null` or `string \| undefined` (also `!==`, numbers, booleans, literal unions) | as in TS: false when `c` is missing |
| `for (const c of s)`, `[...s]` with a string `s` | code points, as in TS (`str.chars(s)`) |
| `[...m.keys()]`, `[...m.values()]`, `for (const k of m.keys())`, `for (const [k, v] of m.entries())` | the keys, values and entries in insertion order |
| `[...xs].sort(cmp)`, `xs.slice().sort(cmp)`, `xs.slice().reverse()`, `xs.slice()` | a fresh copy that is sorted or reversed: runs as `toSorted(cmp)` / `toReversed()` |
| `s.replace(/re/, t)`, `s.replace(/re/g, t)`, `s.replaceAll(/re/g, t)` | as in TS for text replacements (`$1`, `$&`); no function replacement, no named groups, no flag but `g` |
| `xs[i] += v`, `xs[i]++` | as in TS (`xs[i] = xs[i] + v`; the position must have no calls) |
| array, string, Map and Math built-ins | as in TS, with the differences listed in the rules (section 3) |
| `Int8Array` … `Float64Array` (`new K(n)`, `new K(xs)`, `K.from`, `t[i]`, `t[i] = x`, `for...of`, `slice`, `sort()`, `fill`, `set` …) | as in TS: packed elements, JS conversions on write, nothing happens on a write outside (`docs/builtins/typed-arrays.md`) |
| `Tensor<[784, N, number]>`, `tensor.*` (official package `tensor`) and `simd.matmul(a, b, m, k, n)` | marmot names in TS shape: `simd.matmul` is in the core; `Tensor` and `tensor.*` come from the package `tensor` (`docs/rules/10-packages.md`), whose shape mismatches are compile errors (E220) |

| `new Worker(new URL("./w.marmot.ts", import.meta.url), { type: "module" })` (also `.href`) | a worker running the module's exported `onmessage(e: MessageEvent<In>, self: DedicatedWorkerGlobalScope<Out>)` on its own thread (`docs/rules/11-workers.md`); capabilities the handler takes follow the options |
| `w.postMessage(msg)`, `self.postMessage(msg)` | structured clone: the other side gets its own copy (a value the sender holds alone moves; nobody can tell) |
| `w.postMessage(t, [t.buffer])`, `postMessage(t, { transfer: [t.buffer] })` as a statement | typed arrays move without a copy; `t` is left detached (length 0) |
| `self.close()`, `w.terminate()` | as in TS: queued messages are dropped (a message being handled runs to its end) |
| `MessageEvent<T>`, `ErrorEvent`, `DedicatedWorkerGlobalScope<T>` | `{ data: T; type: "message" }`, `{ colno; filename; lineno; message; type: "error" }`, the worker's `self` |
