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
| `[A, B]` tuple types | `t[0]` (literal index) is an `A`; `[a, b]` is a tuple where one is expected |
| `x as T` (widening), `as const`, `satisfies T` | checked; no change at run time |
| `const { a, b: c } = r;`, `const [x, y = 0] = t;` | destructuring (also in parameters, arrow parameters and `for (const { a } of xs)`) |
| `[a, b] = [b, a];` | all right-hand values are read first |
| `const f = (x: T): R => …;` at top level | a function |
| `function` or `const f = (…): R => …` inside a top-level function | a function that uses only its parameters and module-level names |
| `while`, `do … while`, `break`, `continue`, `switch`, `for…of`, `for (let i = …; i < n; i++)` | as in TS (termination is checked; see the rules) |
| array, string, Map and Math built-ins | as in TS, with the differences listed in the rules (section 3) |

## Refused, with the fix

| TS | Error | Fix |
|---|---|---|
| `async function`, `await x`, `Promise<T>` | E109 | `marmot fix` removes `async`, `await` and `Promise<…>`: I/O is synchronous |
| `function*`, `yield` | E109 | build and return an array |
| `import x from "lodash"` (npm) | E111 | `marmot add <git-url>@<tag>`, then `import { f } from "name/file.marmot.ts"` |
| `import { f } from "./util"` | E111 | `marmot fix`: `"./util.marmot.ts"` |
| `class B extends A` | E119 | composition or a union (`extends Error` comes with exceptions) |
| `T \| null \| undefined` | E101 | `marmot fix`: `T \| undefined` |
| `null` where `T \| undefined` is declared (and the reverse) | E201 | `marmot fix` swaps it |
| `x!` | E110 | `x ?? fallback`, or check `x !== undefined` |
| `x as T` that narrows | E110 | check the value (`x.kind === …`, `x !== undefined`) |
| `xs[i].f` (`xs[i]` may be undefined) | E206 | `marmot fix`: `xs[i]?.f` |
| `x.f` where `x` may be missing | E206 | `marmot fix`: `x?.f`, or check first |
| a function inside a function using the outer function's variables (a closure) | E113 | pass the value as a parameter |
| function expressions, `f?.()` | E113 | a named function |
| `a \|\| b`, `a && b` as a value with non-boolean operands | E204 | `a ?? b` or a ternary |
| `if (record)`, `"x" + record` | E204 | compare explicitly; a template of the fields |
| `==`, `!=` (other than `== null`) | E104 | `marmot fix`: `===`, `!==` |
| `any`, `unknown` | E100 | the exact type; unchecked JSON is `Json` |
| `throw`, `try` | E102 | `Result<T, E>` |
| `var` | E112 | `marmot fix`: `let` |
| `typeof`, `instanceof`, `in` | E114 | compare a `kind` field; `m.has(k)` |
| mutual recursion | E401 | one self-recursive function |
