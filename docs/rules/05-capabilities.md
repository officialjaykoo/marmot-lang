# Capabilities (the only way to side effects)

A function can do a side effect only if it receives the capability value as a parameter (or an arrow function captures it from one). Capabilities cannot be stored in records, arrays, `const` or `let`, or returned.

- `fs: Fs` (relative to the working folder; absolute paths and `..` give `OUTSIDE_ROOT`): `fs.readToString(path): Result<string, FsError>`, `fs.writeString(path, text): Result<int, FsError>` (characters written), `fs.listFiles(dir): Result<string[], FsError>` (all files below, `/`-separated relative paths, code point order). Many lines: `fs.lines(path): Result<string[], FsError>` (`\n` or `\r\n` ends a line, no empty last line; big files are memory-mapped) and a buffered writer `const w = fs.createWriter(path)` / `fs.appendWriter(path)` giving `Result<BufWriter, FsError>`, with `w.writeStr(text)` and `w.writeLine(text)` (both return the bytes added; they fill a buffer that goes to the file in 1 MiB chunks) and `w.finish(): Result<int, FsError>` (flushes, closes, bytes written; a failed write shows up here). A writer that is not ended is flushed when the program ends and before any other `fs` call. A `BufWriter` can be passed to functions but is not data (no `json.encode`, `equals`, `json.decode`, worker messages). Typical JSONL: `for (const r of rows) { w.writeLine(json.toString(json.encode(r))); }` and `for (const line of lines) { const d = json.decode<Rec>(line); … }`. `FsError = "NOT_FOUND" | "NOT_A_DIR" | "OUTSIDE_ROOT" | "IO_ERROR"`.
- `db: Db`: `db.get(t, id): Option<T>`, `db.all(t): T[]` (id order), `db.insert(t, row): Result<T, DbError>`, `db.update(t, row): Result<T, DbError>`, `db.delete(t, id): Result<T, DbError>` (the deleted row), `db.findBy(t, "field", value): T[]` (the field name is a literal; int, float, boolean or string fields; the value type must match; id order). `DbError = "DUPLICATE_ID" | "NOT_FOUND"`.
- `rand: Rand`: `rand.uuidV7(clock): string` (v7, sorts by time; the v4 id is TS's global `crypto.randomUUID()`, counted as the `rand` effect and not seeded in tests) · `clock: Clock`: `clock.nowMs(): int` · `log: Log`: `log.info(s)`, `log.warn(s)`, `log.error(s)` (one line `info: s` on stderr; written as a statement, value 0).
- `net: Net`: `net.get(url): Result<NetResponse, NetError>` (one HTTP GET, follows redirects, 10 second limit). `NetResponse = { status: int; body: string }` (404 and the like are also `ok`), `NetError = "INVALID_URL" | "NETWORK_ERROR" | "TIMEOUT"` (http and https only).
- `env: Env`: `env.get(name): string | undefined` (the environment variable, like `process.env.NAME`; `undefined` when it is not set or not valid Unicode).
- `proc: Proc`: `proc.run(command, args): Result<ProcOutput, ProcError>` runs a program found on PATH with the arguments as they are (no shell, no input) and waits for it. `ProcOutput = { code: int; stdout: string; stderr: string }` (code -1 when a signal ended it; output as UTF-8), `ProcError = "NOT_FOUND" | "IO_ERROR"`.
- `ffi: Ffi`: calling C. `declare function strlen(ffi: Ffi, s: string): int;` (top level, no body) is the C symbol `strlen`. The first parameter is `ffi: Ffi` (calling C is a side effect; it is not passed to C). Then come the capabilities the C function uses: they **declare its effects** (the checker cannot look inside C, so this is the one place effects are written down): `declare function save(ffi: Ffi, fs: Fs, path: string): int;` may read and write any file; a declaration with only `ffi` states that C touches nothing outside (it still needs the `ffi` permission). Declared capabilities are not passed to C either. A parameter may also be a typed array: C gets a pointer to its elements (`Float64Array` = `const double*`, `Uint8Array` = `const uint8_t*` …), valid during the call; pass the length as an `int` too; C must only read (writing changes a value marmot may share between names). The other parameters and the result are only `int` (int64_t), `float` (double), `boolean` (bool) and `string` (UTF-8 `const char*`: copied when passed and freed after the call, so C must not keep it; cut at a NUL inside the text; copied when received, the C side's memory stays C's; NULL becomes `""`; bytes that are not UTF-8 become U+FFFD) (E303). A `boolean` result is `true` when not 0. Call it as `strlen(ffi, s)`. Link C libraries with `marmot build --link name [--link-dir dir]` (for `marmot run`, before the file). The checker cannot catch mistakes on the C side (memory errors) or declarations whose C types differ: `int` is 64-bit, so declaring a function that returns C `int` or Windows `long` (32-bit) directly reads -5 as 4294967291 — go through a C function that returns `int64_t`. Variadic functions (`printf`) cannot be declared.
- `workers: Workers`: message passing without sharing (values are copied, like `postMessage` of web workers). `workers.start(f, …capabilities): Worker<In, Out>` — `f` names a top-level function `f(msg: In, …capabilities): Out` (not generic); pass the capabilities `f` uses to start as well. A worker calls `f` once per message on its own thread with its own heap. `workers.postMessage(w, msg)` sends a copy of `msg` and returns at once (value 0). `workers.receive(w): Result<Out, string>` waits for the reply to the oldest message not yet received (replies of one worker come in sending order). With no message waiting it returns `err` at once (so it never waits forever); if `f` stops (overflow, division by zero …) only that worker stops and later replies are `err("worker crashed: …")`. `In` and `Out` are data types only (no capabilities, workers, classes or tables — for the same reason class instances lose their methods in the web's structured clone). `Worker` values come only from `start`. Workers share no memory. `db` is an outside resource, so all use the same database, and each call is serialized by a lock. When the program ends, remaining messages are processed first.

## Effects and permissions

The checker works out what every function does to the outside world, with no annotations (Koka-style inference): `marmot check --effects f.marmot.ts` prints one line per function.

```
load(fs, name): read "data/${name}"
each(xs, f): calls f
main(cli, fs, clock, log): read "data/a.json", read "data/*", clock, log
slugify(s): (pure)
```

- Effects: `read` (`fs.readToString`, `fs.listFiles`, `fs.lines`), `write` (`fs.writeString`, `fs.createWriter`, `fs.appendWriter`), `net` (`net.get`), `env` (`env.get`), `run` (`proc.run`), `ffi` (a C function), `clock` (`clock.nowMs`, `rand.uuidV7`), `rand`, `db.read` (`get`, `all`, `findBy`), `db.write` (`insert`, `update`, `delete`), `log`. Workers have the effects of the function they run.
- The argument is kept as far as the checker can see it: literal text, a parameter (`"data/${name}"`, filled in where the function is called, also across files and packages), a `const` holding text, `` `…${x}` `` and `+`; `*` is a part known only at run time (`"data/*"`).
- Effects flow through closures and higher-order functions. An arrow function may capture capabilities (`(msg: string) => log.info(msg)`); creating it does nothing, calling it does what it does. A function-typed parameter is an effect variable: `each(xs, f): calls f`, and `each(files, (p) => fs.readToString(p))` has the read. A function value the checker cannot follow (taken from a record or array, or returned) may be any function value with that many parameters in the program (the whole program is compiled together).
- A function with no effects is `(pure)`. Holding a capability is not an effect: `main(cli, fs)` that never uses `fs` is pure.

**Permissions** (when the program has a `marmot.json`; the nearest one at or above the entry file's folder). `"permissions"` says what the project may do, with Deno's names; `true` allows everything of that kind, a list narrows it (like `--allow-read=data`), missing or `false` allows nothing (as Deno without flags). Checked at compile time, against the inferred effects; there is no run-time sandbox.

```json
{
  "name": "app",
  "permissions": {
    "read": ["data"],
    "write": ["out"],
    "net": ["api.example.com"],
    "env": ["HOME"],
    "run": ["git"],
    "ffi": ["strlen"],
    "clock": true,
    "rand": true,
    "db": true,
    "packages": { "csv": { "read": true } }
  }
}
```

- `read`/`write`: folders or files relative to the working folder; `"data"` covers `data/a/b.txt` but not `database.txt`. A path whose start is known (`` `data/${name}` ``) is covered by its known folders, because `fs` refuses `..` and absolute paths (`OUTSIDE_ROOT`). A path known only at run time needs `true`.
- `net`: `host` (any port) or `host:port`; the URL's scheme and host must be known (`"https://api.example.com/" + path`). Redirects are followed by the server's choice and are not checked.
- `env`, `run`, `ffi`: exact names (variable, program as written, C function). `clock`, `rand`, `db`: only `true`. `log` needs no permission (it writes the program's own stderr, like Deno's console).
- Packages: `"packages": { "name": { … } }` in the project's `marmot.json` (a package's own `marmot.json` cannot grant itself anything). An effect needs the permission of the project and of every package whose code it passes through before its argument is known: a package function `readAll(fs, path)` needs `read` in that package's entry too. A callback a package calls is the caller's effect, not the package's (`each(xs, f)` needs nothing).
- A missing permission is MARMOT-E304 at the place that does it; its edit adds every missing permission to `marmot.json` at once (`marmot fix`), as narrow as the checker sees the value. Review that change: it is the declaration of what the program may touch.
- Test files (`*.test.marmot.ts`) need no permissions: their capabilities are fakes (section 6). Exported functions of the entry file are called from outside, so their string parameters count as unknown there.
