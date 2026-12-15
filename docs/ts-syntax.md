# TS syntax in marmot

marmot reads TypeScript. **Any TS syntax marmot accepts gives the same result as TS/Node.** Syntax that would behave differently is refused at compile time with an error code and a fix (an exact edit `marmot fix` applies, or a one-line replacement). This page lists what is accepted and what it means, then what is refused and its fix. Rules and error codes: `docs/marmot-rules.md`. Standard functions: `docs/reference/`.

The table is checked: `tests/diff/*.marmot.ts` are plain TS programs that `crates/marmot-cli/tests/node_diff.rs` runs under both Node and marmot (also with the leak and reference-count checks) and whose output must be equal.

## Accepted (same meaning as TS)

| TS | In marmot |
|---|---|
| `number` | TS's number (a double). Integer literals, `.length`, indexes and `intDiv` are `int`, a number that is an integer; mixed with `number` it is the same double. `1 / 2` is `0.5`, `[1, 2.5]` is `number[]`, `let s = 0; s += 0.5;` makes `s` a `number`. |
| `NaN`, `Infinity` | the numbers |
| `a + b` with a string and a number or boolean | the text, as TS writes the number (`"n = " + 1.5`) |
| `a < b` on strings | UTF-16 order, as TS (`str.compare`) |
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
| `const { a, b: c } = r;`, `const [x, y = 0] = t;` | destructuring (also in parameters, arrow parameters and `for (const { a } of xs)`) |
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
| `xs[i] += v`, `xs[i]++` | as in TS (`xs[i] = xs[i] + v`; the position must have no calls) |
| array, string, Map and Math built-ins | as in TS, with the differences listed in the rules (section 3) |

## Refused, with the fix

| TS | Error | Fix |
|---|---|---|
| `async function`, `await x`, `Promise<T>` | E109 | `marmot fix` removes `async`, `await` and `Promise<…>`: I/O is synchronous |
| `function*`, `yield` | E109 | build and return an array |
| `import x from "lodash"` (npm) | E111 | `marmot add <git-url>@<tag>`, then `import { f } from "name/file.marmot.ts"` |
| `import { f } from "./util"` | E111 | `marmot fix`: `"./util.marmot.ts"` |
| `class B extends A` (A not an error class) | E119 | composition or a union |
| a captured variable changed in place after the closure was made (`xs.push(x)`), or changed in place inside a function value | E218, E210 | rebind the `let`: `xs = [...xs, x]` |
| a variable shared with a closure that holds a function value | E218 | return the new function instead |
| an outer `let` rebound inside an arrow function given to `map`, `filter`, `reduce` … | E210 | `forEach`, `for…of` or `reduce` |
| `s[i]` | E107 | `marmot fix`: `s.at(i)` (an Option; says so) |
| `s.charCodeAt(i)`, `s.substr(a, n)` | E205 | `marmot fix`: `s.codePointAt(i)` (an Option<int>; says so), `s.slice(a, a + n)` (non-negative literals only) |
| `x++` inside a larger expression (`f(i++)`, `xs[i++]`) | E106 | `const j = i++; f(j);` |
| `void` as a parameter or variable type | E101 | `T \| undefined` |
| `throw "text"`, `throw 1` | E201 | `marmot fix`: `throw new Error("text")` (`new Error(String(1))`; says that catch gets an Error) |
| `catch (e: unknown)` | E110 | `catch (e)` (it is an `Error`) |
| `return`/`break`/`continue` leaving a `try` that has `finally` | E102 | set a variable and act after the statement |
| an arrow function given to `map`, `filter`, `??` … that can throw | E102 | a `for…of` loop or an `if` |
| `type R = { f: (r: R) => number }` (a recursive type holding a function) | E406 | pass the function as a separate parameter |
| `(() => T) \| undefined`, `f === g` | E113, E209 | a separate flag; compare data |
| `T \| null \| undefined` | E101 | `marmot fix`: `T \| undefined` |
| `null` where `T \| undefined` is declared (and the reverse) | E201 | `marmot fix` swaps it |
| `x!` | E110 | `x ?? fallback`, or check `x !== undefined` |
| `x as T` that narrows | E110 | check the value (`x.kind === …`, `x !== undefined`) |
| `xs[i].f` (`xs[i]` may be undefined) | E206 | `marmot fix`: `xs[i]?.f` (`grid[r].length`, `grid[r][c]`, `grid[r].map(…)` on a row that may be missing stop the program like TS's `TypeError`) |
| `x.f` where `x` may be missing | E206 | `marmot fix`: `x?.f`, or check first |
| named function expressions `function f() {}` as a value, `f?.()` | E113 | an arrow function in a `const`; check `f` first |
| `a \|\| b`, `a && b` as a value with non-boolean operands | E204 | `a ?? b` or a ternary |
| `if (record)`, `"x" + record` | E204 | compare explicitly; a template of the fields |
| `==`, `!=` (other than `== null`) | E104 | `marmot fix`: `===`, `!==` |
| `any`, `unknown` | E100 | the exact type; unchecked JSON is `Json` |
| `var` | E112 | `marmot fix`: `let` |
| `typeof`, `in`, `instanceof` on values other than errors | E114 | compare a `kind` field; `m.has(k)` |
| mutual recursion | allowed | a decreasing parameter position shared by the functions of the cycle (warning E405 otherwise; `number` parameters cannot be shown to decrease: use `int`) |
