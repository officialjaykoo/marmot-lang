## How the hidden tests call your code (TypeScript on Node 24)

Write your solution in `index.ts` in this folder (more `.ts` files next to it are fine; import them with relative paths ending in `.ts`). The tests load `index.ts` with Node 24 (`node --experimental-transform-types`).

| Task kind | What `index.ts` exports |
|-----------|-------------------------|
| Library function | `export function <name>(args: { ... })` (may be `async`). The tests call it with one `args` object whose fields are the inputs named in the task. |
| CLI command | `export function <command_id>(input: { args: Record<string, unknown>; flags: Record<string, unknown>; workspaceDir: string }): { exitCode: number; stdout: string; stderr: string }` (may be `async`). `args` and `flags` hold the task's arguments and flags by name. |
| HTTP API | `export function createApp(db: DatabaseSync): { fetch(req: Request): Response \| Promise<Response> }` where `DatabaseSync` is from `node:sqlite`. Every test gets a fresh, empty in-memory database: create your own tables. A Hono app satisfies this type. |

- A domain error in a library function is a thrown `Error` with a string `code` property.
- CLI commands never throw. Failures return exit code 1 (input or domain error) or 2 (missing or wrongly typed args/flags, code `INVALID_ARGUMENTS`), empty stdout, and one JSON line `{"error":{"code":"...","message":"..."}}` on stderr. On success print the result as one JSON line on stdout and exit 0.
- Files: CLI paths are relative to `workspaceDir`. Reject absolute paths and paths containing `..` with `PATH_OUTSIDE_WORKSPACE` (exit code 1).
- HTTP errors are JSON `{"error":{"code":"...","message":"..."}}` with the status the task asks for.
- Libraries you may use (already installed in `node_modules`): `decimal.js`, `zod`, `hono`, and Node built-ins (`node:fs`, `node:path`, `node:crypto`, `node:sqlite`, ...). Nothing else. Never use JavaScript `number` arithmetic for money or decimal values.
- Not allowed: the `any` type, `as unknown as`, `@ts-ignore`, `@ts-expect-error`.

The tests first run `tsc --noEmit` with the strict `tsconfig.json` in this folder (`strict`, `noUncheckedIndexedAccess`, `exactOptionalPropertyTypes`, `noImplicitReturns`) and search for the banned patterns; only if that passes do the behaviour tests run. You can type-check yourself with `npx tsc -p .`.
