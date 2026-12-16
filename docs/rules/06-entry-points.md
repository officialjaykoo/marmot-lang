# Entry points

- Function: `export function name(...): Result<T, E>` — failure codes are `E` (a union of string literals). In a file without `main`, `marmot run f.marmot.ts name '{"arg": value}'`: arguments come as a JSON object by name (`decimal` as a string or a number, `Option` as `null` or a value); the result is one line `{"ok":true,"value":…}` or `{"ok":false,"code":"E"}` (exit code 1).
- CLI: `export function main(cli: Cli, fs: Fs): Exit` (only the capabilities you need; `db: Db` is the `--db` file, in memory without it) — `Cli = { args: string[]; flags: Map<string, string> }`, `Exit = { code: int; stdout: string; stderr: string }`.
- HTTP server: `export function handle(req: HttpRequest, db: Db): HttpResponse` comes from the official package `http-server` (`docs/rules/10-packages.md`; E305 without it); its rules are in that package.

- One value: `export function main(): int` (or `boolean`) — computes a value without parameters and prints it on one line.
- Stopping at run time (int overflow, division by zero, a `decimal` beyond the i128 range) writes `marmot: <reason>` (with the values involved) and the call chain `    at function (file:line:col)` to stderr and exits with code 101; an uncaught exception does the same with `marmot: uncaught exception: Name: message` and exit code 1 ([reading them](08-runtime-errors.md)).
- Tests: top-level functions whose names start with `test` in `*.test.marmot.ts` files, `function testName(): Check[]` (parameters only `db: Db` — a fresh in-memory database per test —, `clock: Clock` — fixed at 1767225600000, 2026-01-01T00:00:00Z, like Jest's fake timers with a fixed `now` — and `rand: Rand` — seeded, so `rand.uuidV7(clock)` gives the same ids every run (`crypto.randomUUID()` is a global and is not seeded), the v7 ids in making order). `marmot test` finds and runs them and shows the line of every failed Check. Stopping at run time (int overflow and the like) is a failure too.

