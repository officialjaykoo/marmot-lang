# Capabilities (the only way to side effects)

A function can do a side effect only if it receives the capability value as a parameter (or an arrow function captures it from one). Capabilities cannot be stored in records, arrays, `const` or `let`, or returned.

- `fs: Fs` (relative to the working folder; absolute paths and `..` give `OUTSIDE_ROOT`): `fs.readToString(path): Result<string, FsError>`, `fs.writeString(path, text): Result<int, FsError>` (characters written), `fs.listFiles(dir): Result<string[], FsError>` (all files below, `/`-separated relative paths, code point order). Many lines: `fs.lines(path): Result<string[], FsError>` (`\n` or `\r\n` ends a line, no empty last line; big files are memory-mapped) and a buffered writer `const w = fs.createWriter(path)` / `fs.appendWriter(path)` giving `Result<BufWriter, FsError>`, with `w.writeStr(text)` and `w.writeLine(text)` (both return the bytes added; they fill a buffer that goes to the file in 1 MiB chunks) and `w.finish(): Result<int, FsError>` (flushes, closes, bytes written; a failed write shows up here). A writer that is not ended is flushed when the program ends and before any other `fs` call. A `BufWriter` can be passed to functions but is not data (no `json.encode`, `equals`, `json.decode`, worker messages). Typical JSONL: `for (const r of rows) { w.writeLine(json.toString(json.encode(r))); }` and `for (const line of lines) { const d = json.decode<Rec>(line); … }`. `FsError = "NOT_FOUND" | "NOT_A_DIR" | "OUTSIDE_ROOT" | "IO_ERROR"`.
- `fs` additions (Rust `std::fs` names, `docs/rules/09-naming.md`): `fs.tryExists(path): Result<boolean, FsError>`, `fs.createDirAll(path)`, `fs.removeFile(path)`, `fs.removeDirAll(path)`, `fs.renameTo(from, to)` (each `Result<int, FsError>`, the value 0), `fs.metadata(path): Result<FsMetadata, FsError>` (`{ isDir: boolean; len: int; modifiedMs: int }`, `len` in bytes, `modifiedMs` 0 when unknown), `fs.readDir(path): Result<FsEntry[], FsError>` (one level, `{ isDir, name }`, sorted by name; `listFiles` stays recursive), `fs.readBytes(path): Result<Uint8Array, FsError>`, `fs.writeBytes(path, bytes): Result<int, FsError>` (bytes written; folders above are made), and `fs.jsonLines<T>(path): Result<JsonLines<T>, FsError>` whose `r.next()` gives `undefined` at the end of the file, else `Result<T, string>` for the next non-blank line (a bad line is an `err` and reading goes on). Errors are `NOT_FOUND`, `NOT_A_DIR`, `IO_ERROR`, `OUTSIDE_ROOT`. Names are not `exists`, `rename`, `readFile`: Node's functions with those names behave differently.
- `paths` (a namespace of pure text functions on `/`-separated paths, Rust `Path` semantics, no capability): `paths.joinPath(a, ...parts): string` (parts joined left to right; an absolute part replaces the path so far), `paths.fileName(p)`, `paths.extension(p)` and `paths.parent(p)`, each `string | undefined`.
- `io: Io`: standard input and output without keeping the whole output: `io.writeStr(text): int`, `io.writeLine(text): int` (stdout, buffered 64 KiB and flushed when full, on a terminal, before reading stdin, before a log line and at exit; the value is the number of bytes), `io.flush(): int`, `io.readStdin(): string` (everything left), `io.readLine(): string | undefined` (without `\n` or `\r\n`; `undefined` at the end; invalid UTF-8 becomes U+FFFD). In `marmot test` the fake `io` reads nothing and writes nowhere. What `main` returns in `Exit.stdout` is written after the streamed output.
- `clock` additions: `clock.sleepMs(ms): int` (waits; a test's clock does not wait; the value is 0) and `clock.monotonicNs(): int` (nanoseconds since the first call in the process, Rust `Instant`; never goes back; 0 in a test).
- `db: Db`: from the official package `sqlite` (`marmot add`, `docs/rules/10-packages.md`; `db.get`, `all`, `insert`, `update`, `delete`, `findBy`, `table`; the checker reports E305 without it). Effects `db.read` and `db.write`, permission `"db": true`.
- `rand: Rand`: `rand.uuidV7(clock): string` (v7, sorts by time; the v4 id is TS's global `crypto.randomUUID()`, counted as the `rand` effect and not seeded in tests) · `clock: Clock`: `clock.nowMs(): int` · `log: Log`: `log.info(s)`, `log.warn(s)`, `log.error(s)` (one line `info: s` on stderr; written as a statement, value 0).
- `net: Net`: `net.get(url): Result<NetResponse, NetError>` (one HTTP GET, follows redirects, 10 second limit). `NetResponse = { status: int; body: string }` (404 and the like are also `ok`), `NetError = "INVALID_URL" | "NETWORK_ERROR" | "TIMEOUT"` (http and https only).
- `env: Env`: `env.get(name): string | undefined` (the environment variable, like `process.env.NAME`; `undefined` when it is not set or not valid Unicode).
- `proc: Proc`: `proc.run(command, args): Result<ProcOutput, ProcError>` runs a program found on PATH with the arguments as they are (no shell; the optional third argument is text written to its standard input, `proc.run("git", ["hash-object", "--stdin"], text)`) and waits for it. `ProcOutput = { code: int; stdout: string; stderr: string }` (code -1 when a signal ended it; output as UTF-8), `ProcError = "NOT_FOUND" | "IO_ERROR"`.
- `ffi: Ffi`: calling C. `declare function strlen(ffi: Ffi, s: string): int;` (top level, no body) is the C symbol `strlen`. The first parameter is `ffi: Ffi` (calling C is a side effect; it is not passed to C). Then come the capabilities the C function uses: they **declare its effects** (the checker cannot look inside C, so this is the one place effects are written down): `declare function save(ffi: Ffi, fs: Fs, path: string): int;` may read and write any file; a declaration with only `ffi` states that C touches nothing outside (it still needs the `ffi` permission). Declared capabilities are not passed to C either. A parameter may also be a typed array: C gets a pointer to its elements (`Float64Array` = `const double*`, `Uint8Array` = `const uint8_t*` …), valid during the call; pass the length as an `int` too; C must only read (writing changes a value marmot may share between names). The other parameters and the result are only `int` (int64_t), `float` (double), `boolean` (bool) and `string` (UTF-8 `const char*`: copied when passed and freed after the call, so C must not keep it; cut at a NUL inside the text; copied when received, the C side's memory stays C's; NULL becomes `""`; bytes that are not UTF-8 become U+FFFD) (E303). A `boolean` result is `true` when not 0. Call it as `strlen(ffi, s)`. Link C libraries with `marmot build --link name [--link-dir dir]` (for `marmot run`, before the file). The checker cannot catch mistakes on the C side (memory errors) or declarations whose C types differ: `int` is 64-bit, so declaring a function that returns C `int` or Windows `long` (32-bit) directly reads -5 as 4294967291 — go through a C function that returns `int64_t`. Variadic functions (`printf`) cannot be declared.
- Workers are not a capability: starting one needs nothing, and a worker only computes unless `new Worker(url, { type: "module" }, …capabilities)` passes it the capabilities its `onmessage` takes, from ones the caller holds (`docs/rules/11-workers.md`). The database (official package `sqlite`) is an outside resource: all threads use the same one, each call serialized by a lock.

## Effects and permissions

The checker works out what every function does to the outside world, with no annotations (Koka-style inference): `marmot check --effects f.marmot.ts` prints one line per function.

```
load(fs, name): read "data/${name}"
each(xs, f): calls f
main(cli, fs, clock, log): read "data/a.json", read "data/*", clock, log
slugify(s): (pure)
```

- Effects: `read` (`fs.readToString`, `fs.listFiles`, `fs.lines`), `write` (`fs.writeString`, `fs.createWriter`, `fs.appendWriter`), `net` (`net.get`), `env` (`env.get`), `run` (`proc.run`), `ffi` (a C function), `clock` (`clock.nowMs`, `rand.uuidV7`), `rand`, `db.read` (`get`, `all`, `findBy`), `db.write` (`insert`, `update`, `delete`), `log`. A `new Worker(…)` has the effects of the module's `onmessage` (with the capabilities passed to it).
- The argument is kept as far as the checker can see it: literal text, a parameter (`"data/${name}"`, filled in where the function is called, also across files and packages), a `const` holding text, `` `…${x}` `` and `+`; `*` is a part known only at run time (`"data/*"`).
- Effects of the later additions: `fs.tryExists`, `metadata`, `readDir`, `readBytes`, `jsonLines` are `read`; `createDirAll`, `removeFile`, `removeDirAll`, `writeBytes` are `write` (`renameTo` is `write` of both paths); `proc.run` with input is the same `run`; `clock.sleepMs` and `monotonicNs` are `clock`; `io` is its own effect `io` ("uses standard input or output") that needs no permission, like `log`.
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
