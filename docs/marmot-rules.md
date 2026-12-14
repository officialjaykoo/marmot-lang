# MarmotLang rules on one page

marmot is a subset of TypeScript syntax. Write it like TS; only the rules below differ. **A rule that is not here is not in the checker either.** Design reference: `docs/spec/08-redesign.md` (Korean).

## 1. Files and commands

- Sources are `.marmot.ts` files. Import from another file with `import { a, B } from "./x.marmot.ts";`: paths start with `./` or `../` and end in `.marmot.ts`; renaming (`as`), default and `* as` imports do not exist. Only exported top-level `type`, `function` and `const` can be imported, and imports flow in one direction (no cycles). Standard functions and types are visible without import.
- Packages: `marmot add <git url>@<tag> [--as name]` records the package in `marmot.json` (`dependencies`: name → `{ git, tag }`) and `marmot.lock` (commit and content hash `sha256-…`) and downloads it to the cache (`MARMOT_CACHE`, default `~/.marmot/cache`). Import with `import { f } from "name/dir/file.marmot.ts";` (names use lowercase letters, digits, `-` and `_`). Every build checks the cache content against the lock hash and stops if it differs (`marmot fetch` downloads again). `./` and `../` inside a package cannot leave the package. Dependencies in a package's own `marmot.json` are locked too. There is no registry.
- `marmot doc` generates the API reference (`docs/reference/`) from the standard function definitions. `marmot lsp` is the language server (standard input/output; started by the VS Code extension `editors/vscode`): checker errors, hover types, go to definition, completion.
- `marmot check f.marmot.ts [--format json] [--effects]` checks only · `marmot fix f.marmot.ts…` applies the errors' "fix (marmot fix)" edits (exact replacement text) to the file and checks again (reports how many edits; imported files are not changed): `==`→`===`, `var`→`let` (`const` at module top level), `T | null`→`Option<T>`, `a / b` (int)→`toFloat(a) / toFloat(b)`, int mixed with float→`toFloat(…)` on the int side, `String(x)`→`` `${x}` ``, `xs.forEach((x) => …);`→`for (const x of xs) …` (when the body has no `return` and takes no index), `q.p.x = v`→`q.p = { ...q.p, x: v }`, the initial value of a variable that changes a shared value→a copy (`[...a]`, `{ ...p }`, `new Map(m)`), an integer literal TS would round→the value TS reads, string `a < b`→`str.compare(a, b) < 0`. Edits never change what the program means in TS, except the ones marked "this fix changes what the program does in TS" (they pick marmot's meaning; `marmot fix` names them) · `marmot ir f.marmot.ts` Marmot IR dump · `marmot build f.marmot.ts [--out dir]` executable (Cranelift; needs a C linker — the runtime library sits next to `marmot`) · `marmot test [files or dirs]` tests · `marmot run f.marmot.ts [args] [--name value]` builds, then runs: `main` gets the arguments and flags; without `main`, `marmot run f.marmot.ts function '{"arg": value}'` calls one exported function.
- Diagnostics: every error has a stable code (`MARMOT-E…`, section 8), a source span, the message, and where possible "in TS" (what a TS author expects), "in marmot" (how it works here) and a fix. `--format json` prints `{ "ok", "diagnostics": [{ "code", "severity", "file", "line", "column", "end_line", "end_column", "message", "ts_habit"?, "hint"?, "fix"?, "edit"? }] }`; lines and columns are 1-based, columns count code points. `edit` is a machine-applicable replacement (`line`, `column`, `end_line`, `end_column`, `text`, `applicability`: `"machine-applicable"` or `"changes-ts-behavior"` with a `note`) — what `marmot fix` applies.
- At module top level only `type`, `function`, `class` and `const`. Functions always declare parameter and return types.

## 2. Types

`int` (integer, stored in 64 bits but only values a TS number (double) holds exactly — every integer up to 2^53, above that only doubles such as `2 ** 60`; a result TS would round stops the program, and above 2^53 it prints as TS does (`1152921504606847000`)) · `float` · `decimal` (exact decimal) · `boolean` · `string` · string literal `"A"` · `T[]` · `Map<K, V>` (K is string or int) · record `{ a: T; b: U }` · union `A | B` · `Option<T>` · `Result<T, E>` · `Json` · capabilities `Fs`, `Db`, `Net`, `Rand`, `Clock`, `Log`, `Ffi`, `Workers` · `Table<T>` · `Worker<In, Out>`.

- `Option<T> = { kind: "some"; value: T } | { kind: "none" }`, `Result<T, E> = { kind: "ok"; value: T } | { kind: "err"; error: E }`.
- `Json = { kind: "null" } | { kind: "bool"; value: boolean } | { kind: "number"; value: float } | { kind: "string"; value: string } | { kind: "array"; items: Json[] } | { kind: "object"; fields: Map<string, Json> }`.
- String literals and their unions (`type Mode = "on" | "off"`) are `string`: string methods and `.length` work on them.
- Discriminated unions are split by a string literal field such as `kind`. Inside `if (x.kind === "some")` and `switch (x.kind)`, `x` is narrowed to that case. Field paths narrow too: `if (r.value.kind === "string") r.value.value`, `w.box.mode === "on"` (when the root is a `const`, a parameter or a loop variable; values do not change, so this is the same as TS path narrowing).
- An empty value whose type cannot be inferred (`[]`, `none()`, `map.empty()`) gets a type on the variable or a type argument: `const xs: string[] = [];`, `map.empty<string, int>()`.
- Generics: top-level `type Box<T> = { value: T }`, `function first<T>(xs: T[]): Option<T>`. Type parameters have no constraints (`extends`) or defaults, and inside the function `T` is opaque (pass it, store it, `equals`). At a call the type is inferred or given: `first<int>(xs)`. `json.encode`, `json.decode` and `table` do not take types that contain `T`.

### 2.1 class (no inheritance)

```ts
class Counter implements Sized {          // implements: the fields must equal that record type exactly
  readonly label: string = "n";           // fields have types and are all read-only
  constructor(readonly count: int) {}     // readonly and public parameters are fields
  inc(): Counter { return new Counter(this.count + 1); }   // a changed value is a new instance
}
```

- The fields become the record type `Counter`; methods are plain functions taking `this` as the first argument (the callee is known at compile time, so effect and recursion checks work as usual). Generic classes (`class Stack<T>`) and generic methods work too.
- Values of a class type are made only with `new`: a record literal or a record of the same shape cannot go where the class type is expected (in TS that object has no methods). `json.decode<Counter>` is not allowed either. The other way round, a class value can go where a record type with exactly the same fields is expected (`json.encode` sees only the fields).
- Constructor order: field initializers → `readonly` parameters → body. `this.field = value;` at the top level of the body sets a field once; after that, read it as `this.field`. Every field must be set.
- `this.field = …` inside a method is E106. Instead of inheritance, hold another class as a field (composition) or use a discriminated union of classes (`type Mark = Dot | Line`, with a `kind` field) — methods can still be called after narrowing.

## 3. Differences from TS

| In TS | In marmot |
|---|---|
| `any`, `unknown`, `number` | exact types: `int`, `float`, `decimal` |
| `null`, `undefined`, `?.`, `??`, `a?: T` | `Option<T>`, `unwrapOr(o, fallback)` |
| `throw`, `try/catch` | `Result<T, E>`: `return err("CODE")`; the caller checks `r.kind` |
| `interface`, `extends` (inheritance), `enum`, `new` for records | `type` records and literal unions plus functions. `class` without inheritance (section 2.1) |
| `==`, `!=` | `===`, `!==` (primitive values only). Records, arrays and Maps: `equals(a, b)` |
| changes (`arr.push(x)`, `o.f = x`, `m.set(k, v)` …) also change other variables holding the same value | Write them as in TS on local variables (*changing values* below). Only that variable changes, and the checker accepts it only where the result equals TS. Parameters, loop variables, module values and `class` values cannot be changed (copy: `const ys = [...xs];`). `fill` and `copyWithin` do not exist |
| `s[i]` | `s.at(i)` (Option), `s.charAt(i)`. Positions and lengths are UTF-16 units as in TS (`s.length`, `s.slice(a, b)`). To count code points use the different names `str.len(s)`, `str.chars(s)`, `str.slice(s, a, b)`. Which to pick: `.length` to cut and search, `str.len` for limits on characters people see ("1 to 200 characters") |
| `arr[i]` → `T \| undefined` | `arr[i]` → `Option<T>`, `m.get(k)` → `Option<V>` |
| `"a" + 1`, `if (str)`, `+s` | template `` `a${n}` ``, conditions are `boolean` only, `toInt(s)` |
| `a < b` (strings) | `str.compare(a, b) < 0` (the same UTF-16 order as TS `<` and `toSorted()`; `marmot fix` rewrites it) |
| `int / int`, `int + float` | `intDiv(a, b)`, `toFloat(n)` |
| `decimal + decimal` | `dec.add(a, b)` and the like |
| `parseInt`, `parseFloat`, `JSON.parse`/`stringify`, `String(x)`, `Set`, `Object.keys` | `toInt`, `str.toFloat`, `json.parse`/`json.stringify`, a template or `x.toString()`, `Map<K, boolean>`, `map.keys(m)` (full table: `docs/builtins.md`, Korean) |
| `console`, `process`, `fetch`, `Date.now`, `Math.random` | capability parameters (section 5) |
| `async`/`await`, `Promise` | none. I/O is written synchronously |
| `while`, `do`, `for...in` | `for (const x of array, Map or range(a, b))`, `for (let i = a; i < b; i++)` |
| recursion not shown to end, mutual recursion | self-recursion where one argument gets smaller every time (below) |
| arrow functions in variables, functions inside functions | arrow functions only as arguments of standard functions; functions at top level |
| `case` falling through, `default` on a closed union | every `case` ends with `return` or `break`; no `default` on a closed union; `default` required on an open `string` |
| `T extends U`, default type arguments, generic arrow functions, `as`, `!`, tuples, `&` | none (plain generics only) |
| regular expression `/x/g` | regular expressions without flags, only in `re.test(s)` and `s.split(re)` |

- A local `let` can be rebound (`x = x + 1`, `x += 1`, `x++`). `const`, parameters and loop variables cannot. Inside an arrow function only a `let` declared in it can be rebound (outer variables: E210; collect with `reduce` or `for...of`).
- **Changing values (Swift-style value semantics):** a local variable (`const` too) can be changed by statements: arrays `xs.push(…)`, `unshift(…)`, `pop()`, `shift()`, `splice(…)`, `sort(cmp)`, `reverse()`, `xs[i] = v` (`i` equal to the length appends; out of range stops the program — TS would make a hole), records `p.f = v`, `p.f += v`, `p.f++` (one level only; `q.p.x = …` is E106, write `q = { ...q, p: { ...q.p, x: … } }`), Maps `new Map<K, V>()`, `new Map(m)` (a copy), `m.set(k, v)`, `m.delete(k)`, `m.clear()`. `const x = xs.pop();` and `xs.shift()` give `Option<T>`. Changing methods are statements only (as a value: E106; use `toSorted` and the like). Only that variable changes: if the value has one holder it is changed in place, otherwise copied first (Perceus). In TS other names holding the same value change too, so the checker accepts a change only when no such name exists (E217): the variable's initial value must be new (a literal, `[...a]`, `{ ...o }`, a method returning a new array such as `map`, `filter`, `slice`, `concat` or `toSorted`, a standard function, or a function that always returns a new value — every `return` is such a value or a local variable holding only such values), and it cannot be changed after it was stored elsewhere (a variable, record, array, function argument, a returned arrow function, the result of `some`, `ok`, `unwrapOr` and other standard or user functions whose result type can hold it, the result of a method after putting it in a literal such as `[xs].filter(…)`; storing and changing in the same loop is E217 too). Changing a value inside `for (… of xs)` over it, or a value the loop range reads, is E403; changing an outer variable inside an arrow function is E210.
- Discarding the result of a call that returns `Result` is an error.
- Every path of a function must `return`.
- **Recursion:** a function may call itself, but the same measure must decrease at every self-call (E405). The checker finds by itself: (1) a part of a parameter — a field, a field of a union narrowed by `switch` or `if`, `.value` of an `Option`, the element an arrow function of `for...of` or an array method (`map`, `filter`, `reduce` …) receives (values never change and have no cycles, so a part is always smaller); (2) an integer measure — an `int` parameter `n`, `xs.length`, or a bound minus a value such as `hi - i`: at least 0 where the call is made (shown by earlier conditions `if (n <= 0) return …;`, `n > 0 ? … : …`, `&&`, `||`, `s === ""`, `xs.length === 0`) and at least 1 smaller after the call. As arguments it understands `n - 1`, `i + 1`, `xs.slice(1)`, `slice(0, -1)`, `substring(1)` (after a length check), `intDiv(n, 2)` (when `n >= 1`), `a % b` (when `b >= 1`) and `const mid = lo + intDiv(hi - lo, 2)`. If it cannot find the measure, write `decreases(measure);` as the first statement of the body (Dafny's `decreases`; the measure uses `int` parameters, `.length`, integer `+`, `-` and constant multiples; no proofs): `function merge(xs: int[], ys: int[], i: int, j: int): int[] { decreases(xs.length + ys.length - i - j); … }`. `decreases` does nothing at run time. Errors name the argument that does not decrease. Mutual recursion (`a → b → a`) and starting oneself as a worker do not exist (E401). Deep recursion runs on a large stack (256 MiB); deeper than that, Windows prints `marmot: stack overflow (recursion too deep)` and exits with code 101.

## 4. Standard functions (argument order as written)

- Globals: `decreases(measure)` (first statement of a recursive function body, section 3), `some(v)`, `none()`, `ok(v)`, `err(e)`, `unwrapOr(o, d)`, `equals(a, b)`, `range(a, b): int[]` (from a inclusive to b exclusive), `toInt(s): Option<int>` (only `-?digits`; `none` if a TS number cannot hold it exactly), `toFloat(n: int): float`, `floatToInt(x): Option<int>`, `intDiv(a, b): int` (the same value as TS `Math.trunc(a / b)`), `table(name): Table<T>` (write `Table<T>` on the variable; T needs `id: string`).
- `str.len(s)`, `str.chars(s): string[]`, `str.compare(a, b): int` (-1, 0, 1, UTF-16 order), `str.stripPrefix(s, p): Option<string>`, `str.stripSuffix(s, p): Option<string>`, `str.slice(s, a, b)` (code points from a inclusive to b exclusive, clamped), `str.toFloat(s): Option<float>` (only forms like `-1.5`, `2e3`), `str.fromInt(n)`, `str.fromFloat(x)`.
- TS built-ins with **the same name behave the same** (ECMAScript specification). The full table of supported, forbidden and excluded built-ins is `docs/builtins.md` (Korean). Cases that are a RangeError in JS (`repeat(-1)`, `with` out of range, `toFixed(101)`) stop the program (exit code 101).
- String methods (positions in UTF-16 units): `length`, `at(i): Option<string>`, `charAt(i)`, `codePointAt(i): Option<int>`, `indexOf(s)`, `lastIndexOf(s)`, `includes(s)`, `startsWith(s)`, `endsWith(s)`, `slice(a, b?)`, `substring(a, b?)`, `padStart(n, s?)`, `padEnd(n, s?)`, `repeat(n)`, `concat(...s)`, `trim()`, `trimStart()`, `trimEnd()`, `toLowerCase()`, `toUpperCase()`, `split(separator or regular expression)`, `replace(a, b)` (first match only; replacement patterns such as `$&` as in JS), `replaceAll(a, b)`, `toString()`. A character cut to half a surrogate pair becomes U+FFFD (the only difference from JS). But `split("")`, `replaceAll("", t)` and a regular expression `split` that would cut a character beyond U+FFFF (emoji and the like) in half stop the program (exit code 101; for whole characters use `str.chars(s)`). Regular expressions match UTF-16 units like JS without flags (`/^.$/.test("😀")` is false).
- Numbers: `n.toString()`, `x.toString()`, `x.toFixed(d)` (0 to 100). `Math.abs`, `sign`, `min`, `max` (int with int gives int, float with float gives float), `Math.floor`, `ceil`, `round`, `trunc`, `sqrt`, `cbrt`, `exp`, `expm1`, `log`, `log10`, `log1p`, `log2`, `sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `sinh`, `cosh`, `tanh`, `asinh`, `acosh`, `atanh`, `fround` (float → float), `Math.pow`, `atan2` (two floats), `Math.hypot(...float)`, constants `Math.PI`, `E`, `LN2`, `LN10`, `LOG2E`, `LOG10E`, `SQRT2`, `SQRT1_2`. `Number.isInteger`, `isSafeInteger`, `isFinite`, `isNaN` (float), constants `Number.MAX_SAFE_INTEGER`, `MIN_SAFE_INTEGER` (int), `EPSILON`, `MAX_VALUE`, `MIN_VALUE`, `POSITIVE_INFINITY`, `NEGATIVE_INFINITY`, `NaN` (float). `Math.random` is the `rand` capability (E300).
- Regular expressions: `/^\d+$/.test(s)`.
- Array-changing statements `push`, `unshift`, `pop`, `shift`, `splice`, `sort`, `reverse` and `xs[i] = v`: section 3 *changing values*. Value-returning: `.length`, `map((x, i) => ...)`, `filter(...)`, `some(...)`, `every(...)`, `find(...)` and `findLast(...)`: `Option<T>`, `findIndex(...)` and `findLastIndex(...)` (-1 if none), `reduce((acc, x, i) => acc, initial)` and `reduceRight(...)` (initial value required), `includes(x)`, `indexOf(x)`, `lastIndexOf(x)` (arrays of primitive values), `at(i): Option<T>`, `join(sep?)` (string[]), `slice(a?, b?)`, `concat(...arrays)`, `flat()` (T[][], one level), `flatMap((x, i) => U[])`, `toSorted((a, b) => int)` (without a compare function string[] only, UTF-16 order), `toReversed()`, `toSpliced(start, count?, ...items)`, `with(i, x)`.
- Lists (arrays as values): `list.map(xs, (x) => y)`, `list.filter(xs, (x) => boolean)`, `list.fold(xs, initial, (acc, x) => acc)`, `list.get(xs, i): Option<T>`, `list.set(xs, i, x): Option<T[]>` (a new array, `none()` out of range).
- Map: `new Map<K, V>()`, `new Map(m)` (a copy), `m.get(k): Option<V>`, `m.has(k)`, `m.size`, the statements `m.set(k, v)`, `m.delete(k)`, `m.clear()` (section 3), `map.empty()`, `map.get(m, k): Option<V>`, `map.set(m, k, v): Map`, `map.keys(m): K[]`, `map.values(m): V[]`, `map.map(m, (k, v) => u)`, `map.filter(m, (k, v) => boolean)`, `map.fold(m, initial, (acc, k, v) => acc)` (all in insertion order).
- Namespace names (`str`, `list`, `map`, `dec`, `json`, `http`, `Math`, `Number`) may also be used as function names. `list.map(...)` is always the standard function. A local variable shadows a namespace.
- decimal: `dec.parse(s): Option<decimal>`, `dec.lit("1.50")` (literals only), `dec.fromInt(n)`, `dec.add(a, b)`, `dec.sub(a, b)`, `dec.mul(a, b)`, `dec.cmp(a, b): int` (-1, 0, 1), `dec.round(d, places)` (`places` decimal places, 0 to 38, halves away from zero; `dec.mul` adds decimal places, so repeated multiplication passes 38 digits and stops — round after multiplying), `dec.toString(d)` (decimal places kept).
- JSON: `json.parse(text): Result<Json, string>`, `json.stringify(v: Json): string`, `json.encode(value): Json` (record fields in name order — record types have no field order; objects from `Map` and `json.parse` in insertion order; decimal as a string; a Json number is a `float`, so an `int` beyond ±2^53 becomes the nearest float), `json.get(v, key): Option<Json>`, `json.decode<T>(text): Result<T, string>` (reads and checks by type `T`, literal types included; a number in an `int` place that TS cannot hold exactly is an error; errors name the place, e.g. `$.items[2].title: expected a string, got a number`; a missing `Option` field and `null` are `none`; unknown fields are ignored; `T` is a data type only).
- HTTP: `http.match(req, "GET", "/todos/:id"): Option<{ id: string }>` (when the method and the segments that are not `:name` match, a record of the `:name` segments, percent-decoded; the pattern is a string literal and the fields come from it), `http.json(status, v)`, `http.text(status, s)`, `http.empty(status)`: `HttpResponse`.
- Tests: `assertEqual(actual, expected): Check` (compared with `equals`), `assertTrue(condition): Check`. `Check = { ok: boolean; message: string; at: string }`.

## 5. Capabilities (the only way to side effects)

A function can do a side effect only if it receives the capability value as a parameter. Capabilities cannot be stored in records, arrays, `const` or `let`, or returned.

- `fs: Fs` (relative to the working folder; absolute paths and `..` give `OUTSIDE_ROOT`): `fs.readText(path): Result<string, FsError>`, `fs.writeText(path, text): Result<int, FsError>` (characters written), `fs.listFiles(dir): Result<string[], FsError>` (all files below, `/`-separated relative paths, code point order). `FsError = "NOT_FOUND" | "NOT_A_DIR" | "OUTSIDE_ROOT" | "IO_ERROR"`.
- `db: Db`: `db.get(t, id): Option<T>`, `db.all(t): T[]` (id order), `db.insert(t, row): Result<T, DbError>`, `db.update(t, row): Result<T, DbError>`, `db.delete(t, id): Result<T, DbError>` (the deleted row), `db.findBy(t, "field", value): T[]` (the field name is a literal; int, float, boolean or string fields; the value type must match; id order). `DbError = "DUPLICATE_ID" | "NOT_FOUND"`.
- `rand: Rand`: `rand.uuid(): string` (v4), `rand.uuidV7(clock): string` (v7, sorts by time) · `clock: Clock`: `clock.nowMs(): int` · `log: Log`: `log.info(s)`, `log.warn(s)`, `log.error(s)` (one line `info: s` on stderr; written as a statement, value 0).
- `net: Net`: `net.get(url): Result<NetResponse, NetError>` (one HTTP GET, follows redirects, 10 second limit). `NetResponse = { status: int; body: string }` (404 and the like are also `ok`), `NetError = "INVALID_URL" | "NETWORK_ERROR" | "TIMEOUT"` (http and https only).
- `ffi: Ffi`: calling C. `declare function strlen(ffi: Ffi, s: string): int;` (top level, no body) is the C symbol `strlen`. The first parameter is `ffi: Ffi` (calling C is a side effect; it is not passed to C); the other parameters and the result are only `int` (int64_t), `float` (double), `boolean` (bool) and `string` (UTF-8 `const char*`: copied when passed and freed after the call, so C must not keep it; cut at a NUL inside the text; copied when received, the C side's memory stays C's; NULL becomes `""`; bytes that are not UTF-8 become U+FFFD) (E303). A `boolean` result is `true` when not 0. Call it as `strlen(ffi, s)`. Link C libraries with `marmot build --link name [--link-dir dir]` (for `marmot run`, before the file). The checker cannot catch mistakes on the C side (memory errors) or declarations whose C types differ: `int` is 64-bit, so declaring a function that returns C `int` or Windows `long` (32-bit) directly reads -5 as 4294967291 — go through a C function that returns `int64_t`. Variadic functions (`printf`) cannot be declared.
- `workers: Workers`: message passing without sharing (values are copied, like `postMessage` of web workers). `workers.start(f, …capabilities): Worker<In, Out>` — `f` names a top-level function `f(msg: In, …capabilities): Out` (not generic); pass the capabilities `f` uses to start as well. A worker calls `f` once per message on its own thread with its own heap. `workers.postMessage(w, msg)` sends a copy of `msg` and returns at once (value 0). `workers.receive(w): Result<Out, string>` waits for the reply to the oldest message not yet received (replies of one worker come in sending order). With no message waiting it returns `err` at once (so it never waits forever); if `f` stops (overflow, division by zero …) only that worker stops and later replies are `err("worker crashed: …")`. `In` and `Out` are data types only (no capabilities, workers, classes or tables — for the same reason class instances lose their methods in the web's structured clone). `Worker` values come only from `start`. Workers share no memory. `db` is an outside resource, so all use the same database, and each call is serialized by a lock. When the program ends, remaining messages are processed first.

## 6. Entry points

- Function: `export function name(...): Result<T, E>` — failure codes are `E` (a union of string literals). In a file without `main`, `marmot run f.marmot.ts name '{"arg": value}'`: arguments come as a JSON object by name (`decimal` as a string or a number, `Option` as `null` or a value); the result is one line `{"ok":true,"value":…}` or `{"ok":false,"code":"E"}` (exit code 1).
- CLI: `export function main(cli: Cli, fs: Fs): Exit` (only the capabilities you need; `db: Db` is the `--db` file, in memory without it) — `Cli = { args: string[]; flags: Map<string, string> }`, `Exit = { code: int; stdout: string; stderr: string }`.
- HTTP server: `export function handle(req: HttpRequest, db: Db): HttpResponse` (only the capabilities you need) — `HttpRequest = { method: string; path: string; query: Map<string, string>; headers: Map<string, string>; body: string }` (header names in lower case), `HttpResponse = { status: int; headers: Map<string, string>; body: string }` (the names of the web standard `Response`; sent as is). Build responses with `http.json(status, v: Json)`, `http.text(status, s)` and `http.empty(status)`; add headers with `{ ...res, headers: map.set(res.headers, "location", url) }`. A status outside 100 to 599 or a bad header name or value (line breaks and the like) is not sent; the response is 500. `marmot run f.marmot.ts --port 8080 --db file` (`--port 0` picks a free port, `--host` defaults to 127.0.0.1) prints `listening on http://…` first. Several requests are handled at once (`--threads n`, default the number of CPUs clamped to 2 to 16; each thread has its own heap, the program stays sequential code). The `db` work of one request is one transaction: the first `db` call takes the database lock and the end of the request commits, so a `get` followed by an `update` is never overwritten by another request (requests that use the database run one after another; only requests that do not use it run together). If a request stops (overflow, division by zero and the like), only that request gets 500, its database changes are rolled back, the reason goes to stderr, and the server keeps serving. One worker message is the same unit. Waiting in `workers.receive` commits what was done so far and releases the lock (so the worker can use the database).

- One value: `export function main(): int` (or `boolean`) — computes a value without parameters and prints it on one line.
- Stopping at run time (int overflow, division by zero, a `decimal` beyond the i128 range) writes `marmot: <reason>` to stderr and exits with code 101.
- Tests: top-level functions whose names start with `test` in `*.test.marmot.ts` files, `function testName(): Check[]` (no parameters, or a single `db: Db` — a fresh in-memory database per test). `marmot test` finds and runs them and shows the line of every failed Check. Stopping at run time (int overflow and the like) is a failure too.

## 7. What is guaranteed and what is not

- Guaranteed: types match, no null or undefined, no unhandled `Result`, no missing `switch` case, side effects only through the capabilities in the signature, every function ends (no `while`, `for` has a fixed range, recursion only with an argument that gets smaller every time, no mutual recursion).
- Not guaranteed (the program stops at run time): an `int` result TS would round (beyond 2^53; also values made by `i++` in `for` and by `range`) or beyond 64 bits, division or remainder by zero (`intDiv`, `%`), running out of memory, recursion deeper than the stack, logic that differs from the requirements. "Ends" means it ends eventually, not quickly (exponential recursion such as `fib(90)` is accepted).
- The one remaining difference from TS: `int` has no `-0`. `toFloat(0 * -1)` is `0`, so `1.0 / toFloat(0 * -1)` is `Infinity` (TS `-Infinity`) and `Math.atan2(0.0, toFloat(0 * -1))` is `0` (TS `π`); it shows only in the sign of a float zero.

## 8. Error codes

| Code | Meaning |
|---|---|
| MARMOT-E100 | no `any`, `unknown`, `never` or `object` type |
| MARMOT-E101 | no `null`, `undefined`, `?.`, `??`, optional properties or optional parameters |
| MARMOT-E102 | no `throw` or `try` |
| MARMOT-E103 | no `interface`; no `this` or `new` outside classes (`new` only for the classes of this program) |
| MARMOT-E104 | no `==` or `!=` |
| MARMOT-E105 | no `number` type |
| MARMOT-E106 | value cannot be changed here (changing parameters, loop variables, module values or `class` values, assigning a field two levels down, using a changing method as a value, `xs[i] += …`, `fill`, module-level `let`) |
| MARMOT-E107 | no string indexing `s[i]` (`s.at(i)`, `s.charAt(i)`) |
| MARMOT-E108 | no TS global functions (`parseInt`, `JSON`, `String`, `Object` ...); `Math` and `Number` only as namespaces |
| MARMOT-E109 | no `async`, `await`, `Promise` or generators |
| MARMOT-E110 | unsupported type syntax (`enum`, `as`, `!`, tuples, `&`, conditional and mapped types ...) |
| MARMOT-E111 | restricted `import` and `export` forms (no `export default`, `export { }` ...) |
| MARMOT-E112 | no `var` |
| MARMOT-E113 | restricted function values (arrow functions only as call arguments; no functions inside functions, default or rest parameters) |
| MARMOT-E114 | other unsupported syntax (destructuring, bit operators, `typeof`, `in`, the comma operator ...) |
| MARMOT-E115 | restricted regular expressions (no flags; only in `test` and `split`) |
| MARMOT-E116 | no type parameter constraints or defaults, no generic arrow functions |
| MARMOT-E117 | circular import |
| MARMOT-E118 | imported file or name not found or not exported |
| MARMOT-E119 | class restrictions: no `extends`, `abstract`, `static`, `private`/`protected`, `#fields`, `get`/`set`, `override` or class expressions; every field set once at the top level of the constructor (no `this` as a value, no `return`); field initializers cannot see constructor parameters |
| MARMOT-E199 | TS syntax error |
| MARMOT-E200 | unknown name |
| MARMOT-E201 | type mismatch |
| MARMOT-E202 | `int` and `float` mixed, `int / int` |
| MARMOT-E203 | operator on `decimal` |
| MARMOT-E204 | implicit conversion (string + another value, a condition that is not `boolean`, string `<`) |
| MARMOT-E205 | unknown field, method or standard function |
| MARMOT-E206 | `.value` or `.error` of an `Option` or `Result` used without checking `kind` |
| MARMOT-E207 | `Result` discarded |
| MARMOT-E208 | `switch` case problem (missing, falling through, duplicate, `default` rules) |
| MARMOT-E209 | `===` on records, arrays or Maps |
| MARMOT-E210 | name cannot be reassigned (`const`, parameters, variables outside the arrow function) |
| MARMOT-E211 | type cannot be inferred (write the type) |
| MARMOT-E212 | wrong number of arguments |
| MARMOT-E213 | invalid literal (including a large `int` that TS would round) |
| MARMOT-E214 | duplicate or reserved name |
| MARMOT-E215 | shape of an entry function (`main`, `handle`, test functions) |
| MARMOT-E217 | changed value is also held elsewhere (TS would change both): the initial value is not new, or it is changed after being stored elsewhere |
| MARMOT-E300 | no global I/O (`console`, `process`, `fetch`, `Date` ...) |
| MARMOT-E301 | capability value escapes (stored, returned, rebound) |
| MARMOT-E302 | capability types only as function parameter types |
| MARMOT-E303 | C function declaration (`declare function`): first parameter `ffi: Ffi`; values only int, float, boolean and string |
| MARMOT-E400 | no `while` or `do` |
| MARMOT-E401 | no mutual recursion |
| MARMOT-E402 | restricted `for` form |
| MARMOT-E403 | the loop variable, the loop range, or the value `for...of` iterates over is changed in the body |
| MARMOT-E404 | not all paths `return` |
| MARMOT-E405 | recursive call without a decreasing argument; `decreases(…)` not the first statement or unreadable |
