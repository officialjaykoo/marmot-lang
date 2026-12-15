## How the hidden tests call your code (marmot)

Write your solution in `main.marmot.ts` in this folder (more `.marmot.ts` files next to it are fine; import them as `./x.marmot.ts`). The tests run `marmot check main.marmot.ts`, then `marmot build main.marmot.ts`, and call the executable.

| Task kind | What `main.marmot.ts` exports |
|-----------|-------------------------------|
| Library function | `export function <name>(<one parameter per input, named as in the task>): Result<Output, "CODE_A" \| "CODE_B">`. The file must not export `main`. The tests call it like `marmot run main.marmot.ts <name> '{"input": value, ...}'` and read `{"ok":true,"value":...}` or `{"ok":false,"code":"..."}`. |
| CLI command | `export function main(cli: Cli, fs: Fs): Exit`. The task's arguments arrive in `cli.args` in the order the task lists them (a missing argument is simply absent); flags arrive as `--name value` in `cli.flags`. The tests run the program with the test's workspace folder as the working folder, so `fs` paths are relative to it. |
| HTTP API | `export function handle(req: HttpRequest, ...capabilities): HttpResponse`. Every test starts a fresh server (`--port 0`) with an empty in-memory database for `db: Db`. |

- A domain error in a library function is `err("CODE")`; `decimal` inputs arrive as strings and `decimal` outputs are printed as strings; `int` is an integer.
- CLI failures return exit code 1 (input or domain error) or 2 (missing arguments, code `INVALID_ARGUMENTS`), empty stdout, and one JSON line `{"error":{"code":"...","message":"..."}}` on stderr. On success print the result as one JSON line on stdout and exit 0.
- Files: absolute paths and paths containing `..` are outside the workspace: `PATH_OUTSIDE_WORKSPACE` (exit code 1).
- HTTP errors are JSON `{"error":{"code":"...","message":"..."}}` with the status the task asks for.

The tests first run `marmot check` (errors fail the run; warnings do not); only if that passes and the program builds do the behaviour tests run.
