# Writing a task in TypeScript (Bun)

You will implement a task as **TypeScript for Bun**: an `index.ts` file (you may add more `.ts` files next to it and import them with relative paths ending in `.ts`).

## 1. What to read

1. This guide.
2. The worked example in `benchmarks/ai-authoring/context/ts/example/` — a complete solution for the example task described in `benchmarks/ai-authoring/tasks/e0_example/task.md`. It shows a library function, a CLI command and an HTTP API that pass all checks.

## 2. Entry points (how your code is called)

| Task kind | What to export from `index.ts` |
|-----------|-------------------------------|
| Library function | `export async function <name>(args: { ... }): Promise<...>` — tests call it with one `args` object. |
| CLI command | `export async function <command_id>(input: { args: Record<string, unknown>; flags: Record<string, unknown>; workspaceDir: string }): Promise<{ exitCode: number; stdout: string; stderr: string }>` |
| HTTP API | `export function createApp(db: Database): { fetch(req: Request): Response \| Promise<Response> }` where `Database` is from `bun:sqlite`. You receive an empty in-memory database: create your own tables. A Hono app satisfies this type. |

- A domain error in a library function is a thrown `Error` that has a string `code` property (e.g. `class DomainError extends Error { constructor(readonly code: string, message: string) { … } }`).
- CLI commands never throw. Failures return exit code 1 (input or domain error) or 2 (missing or wrongly typed args/flags, code `INVALID_ARGUMENTS`), empty stdout, and one JSON line `{"error":{"code","message"}}` on stderr. Validate `args`/`flags` yourself — they arrive as untyped values. On success, print the result as one JSON line on stdout and exit 0.
- Files: CLI paths are relative to `workspaceDir`. Reject empty paths, absolute paths and paths containing `..` with `PATH_OUTSIDE_WORKSPACE` (exit code 1).
- HTTP errors are JSON `{"error":{"code","message"}}` with the status the task asks for; an invalid request body is 400 with code `VALIDATION_ERROR`.

## 3. Rules for this benchmark

- Runtime is Bun. Allowed libraries: `zod`, `hono`, `decimal.js`, `drizzle-orm`, `bun:sqlite`, and Node built-ins (`node:fs`, `node:path`, `node:crypto`, …). Nothing else.
- Never use JavaScript `number` arithmetic for money/decimal values; use `decimal.js`.
- Not allowed: the `any` type, `as unknown as`, `@ts-ignore`, `@ts-expect-error`.
- Do not run any command. Your files are checked after you finish.

## 4. How your submission is checked

1. `tsc --noEmit` with this strict configuration:
   ```json
   {
     "target": "ESNext", "module": "ESNext", "moduleResolution": "bundler",
     "moduleDetection": "force", "allowImportingTsExtensions": true, "verbatimModuleSyntax": true,
     "noEmit": true, "strict": true, "noUncheckedIndexedAccess": true,
     "exactOptionalPropertyTypes": true, "noImplicitReturns": true,
     "noFallthroughCasesInSwitch": true, "skipLibCheck": true, "types": ["bun"]
   }
   ```
   plus a search for the banned patterns above.
2. Hidden behaviour tests written from the task's requirement text.
