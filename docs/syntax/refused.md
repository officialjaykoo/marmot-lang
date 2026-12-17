# TS syntax: Refused, with the fix

| TS | Error | Fix |
|---|---|---|
| `async function`, `await x`, `Promise<T>` | E109 | `marmot fix` removes `async`, `await` and `Promise<…>`: I/O is synchronous |
| `w.onmessage = …`, `w.onerror = …`, `w.addEventListener("message", …)` | E109, E205 | no event loop: `while (true) { const e = w.receive(); if (e === undefined) break; … }` |
| `new Worker("./w.js")`, `new Worker(url)` without options | E113 | `marmot fix`: `new Worker(new URL("./w.marmot.ts", import.meta.url), { type: "module" })` |
| `SharedArrayBuffer`, `Atomics` | E108 | no shared memory: send messages, or transfer typed arrays with `postMessage(t, [t.buffer])` |
| `f(w.postMessage(t, [t.buffer]))` (a transfer inside an expression) | E106 | a statement of its own: `w.postMessage(t, [t.buffer]);` |
| `function*`, `yield` | E109 | build and return an array |
| `import x from "lodash"` (npm) | E111 | `marmot add <git-url>@<tag>`, then `import { f } from "name/file.marmot.ts"` |
| `import { f } from "./util"` | E111 | `marmot fix`: `"./util.marmot.ts"` |
| `class B extends A` (A not an error class) | E119 | composition or a union |
| a captured variable changed in place after the closure was made (`xs.push(x)`), or changed in place inside a function value | E218, E210 | rebind the `let`: `xs = [...xs, x]` |
| a variable shared with a closure that holds a function value | E218 | return the new function instead |
| an outer `let` rebound inside an arrow function given to `map`, `filter`, `reduce` … | E210 | `forEach`, `for…of` or `reduce` |
| `t.subarray(a, b)`, `t.buffer`, `DataView` (typed arrays sharing memory) | E205 | `t.slice(a, b)` (a copy) |
| `t.map(f)` and other callbacks on a typed array, `t.sort(cmp)` | E205 | `K.from([...t].map(f))`, `t = K.from([...t].toSorted(cmp));` |
| `a === b`, `` `${t}` ``, `JSON.stringify(t)` on typed arrays | E209, E204, E108 | `equals([...a], [...b])`, `` `${t.join()}` ``, `JSON.stringify([...t])` |
| `s[i]` | E107 | `marmot fix`: `s.at(i)` (an Option; says so) |
| `s.charCodeAt(i)` where `0 <= i < s.length` is not known, `s.substr(a, n)` | E205 | `marmot fix`: `s.codePointAt(i)` (an Option<int>; says so), `s.slice(a, a + n)` (non-negative literals only). `charCodeAt` itself is accepted where the position is known to be inside the string |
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
