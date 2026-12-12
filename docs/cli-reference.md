# MarmotLang (`mmx`) CLI Reference (`v0.1.0`)

> **⚠ Legacy reference (v0.4 TypeScript implementation).** Superseded by the redesign in [`docs/spec/08-redesign.md`](spec/08-redesign.md) (2026-12-12). The new `mmx` (Rust) will have different commands (`mmx check`, `test`, `build`, `run`). Kept only to read the existing `src/` code.
>
> **이전 설계 참고용.** 기존 TS 구현(`src/`)의 명령 레퍼런스다. 새 `mmx`의 명령은 08 문서 3.3.8절을 따른다.

`mmx` is an offline standalone CLI toolchain (`Zero-API / Zero-MCP`) that statically verifies `.mmx.json` IR modules and deterministically transpiles them to **Bun + Hono + Drizzle ORM + Zod + Biome** TypeScript: HTTP servers, batch jobs, reusable function libraries, CLI programs, and (via `mmx compile`) standalone executables.

---

## Global Options

- `-v, --version`: Output current version (`0.1.0`)
- `-h, --help`: Display command help

---

## Commands

### `mmx init [dir]`

Initializes a MarmotLang project workspace and strict code guardrails.

- **Options**:
  - `--name <name>`: Project name (defaults to directory basename)
- **Files Created (if absent)**:
  - `ir/models/`, `ir/endpoints/`, `ir/jobs/`, `ir/fns/`, `ir/commands/`, `custom/`, `generated/`
  - `marmot.config.json` (`schema_version: "0.1"`, target stack config)
  - `package.json` (`hono`, `drizzle-orm`, `zod`, `decimal.js`, `@biomejs/biome`, `typescript`, `@types/bun`)
  - `.gitignore` (`node_modules/`, `dist/`, `*.db`, `*.sqlite`, `.env`, `.env.*`)
  - `tsconfig.json` (`strict`, `noUncheckedIndexedAccess`, `exactOptionalPropertyTypes`, `noImplicitReturns`)
  - `biome.json` (strict `noExplicitAny`, restricted I/O and `drizzle-orm` imports inside `custom/**/*.ts`)
  - `custom/sample.ts` (pure Escape Hatch helper example)
  - `AGENTS.md` & `.agents/skills/marmot-author/SKILL.md` (agent-neutral guardrails & authoring guide; `AGENTS.md` links the guide by path so any coding agent reaches it)
  - `mmx.lock.json`

### `mmx prompt --scope <file>`

Bundles a minimal, deduplicated JSON Schema for the target kind (`model` / `endpoint` / `job` / `fn` / `command` / `type` with `$defs`), linked model summaries, callable fn signatures (`id(param: type, ...) -> type`, qualified names such as `text/norm`; another namespace's `export: false` fns are left out), current target IR, and optional error diagnostics to `stdout` for Zero-API interactive editing. Estimated token count (`~chars/4`) is printed to `stderr`. Step ops the project cannot use are pruned from the schema: `fs_read`/`fs_write`/`fs_list`/`fs_exists`/`fs_delete` without an `fs` capability, and `call` when no `kind: "fn"` module other than the target exists (a fn calling itself is recursion, `MMX-E013`); the `ref` TypeRef when the project has no `kind: "type"` document, and both `ref` and `json_any` for a `model` target. The kind comes from the file's `kind` field, or from its folder (`ir/fns/`, `ir/commands/`, ...) for a file that does not exist yet.

- **Options**:
  - `--scope <file>` (required): Target `.mmx.json` file relative to project root
  - `--project <dir>`: Project root directory (defaults to `.`)
  - `--error-log <file>`: Optional previous verify/test JSON diagnostic file
  - `--task <text>`: Optional natural-language authoring goal to append
  - `--with-examples`: Include canonical `Expr` / `dec.*` / `$env` authoring rules and the closing-step rule for the target kind
  - `--changed`: Include `git`-changed file impact scope

### `mmx verify [dir]`

Runs L3 static semantic, security, and dependency impact checks across all `.mmx.json` files in `[dir]`.

- **Options**:
  - `--changed`: Analyze `git`-changed files and list impacted endpoints
  - `--format <format>`: `text` (default) or `json`

### `mmx build [dir]`

Verifies IR, checks lockfile consistency, deterministically transpiles TypeScript sources into `generated/` (including `generated/openapi.json`, `generated/openapi.ts`, and `generated/server.ts`), updates `mmx.lock.json`, and runs `bunx tsc --noEmit` + `bunx biome check .`.

- **Options**:
  - `--scope <target>`: Transpile only the specified endpoint ID or relative IR path
  - `--frozen-lockfile`: Fail with exit code `5` if `mmx.lock.json` drifts from expected hashes or toolchain version

### `mmx dev [dir]`

Builds (unless `--no-build`) and serves the generated Hono application locally via `Bun.serve`, exposing all routes, CORS headers (`CORS_ORIGIN`, defaulting to `*`), `GET /openapi.json`, and static assets (including `.html`, `.js`, `.css`, `.wasm` with `application/wasm`) from `public/` if present.

- **Options**:
  - `--port <port>`: Port number (defaults to `PORT` env var or `3000`)
  - `--no-build`: Serve existing `generated/` artifacts without rebuilding

### `mmx run <job_id> [dir]`

Builds (unless `--no-build`) and executes a declared MMX-IR batch job from the CLI (`csv_stream`, `json_stream`, or `db_cursor`), printing row counts and `input_sha256` summary JSON.

- **Options**:
  - `--source <file>`: Override source CSV/JSONL file path
  - `--dlq <file>`: Override DLQ JSONL output path
  - `--manifest <file>`: Write SHA-256 run manifest JSON file
  - `--db <url>`: SQLite URL (e.g., `sqlite://ledger.sqlite`)
  - `--no-build`: Run existing generated job without rebuilding

### `mmx exec <command_id> [dir]`

Builds (unless `--no-build`) and runs a declared `kind: "command"` program (`ir/commands/<command_id>.mmx.json`), printing its stdout and exiting with the command's own `exit_code`. On an expected failure it prints one JSON line `{"error":{"code","message"}}` to stderr and exits `1` (declared domain error, `INVALID_INPUT`, or `PATH_OUTSIDE_WORKSPACE`) or `2` (invalid args/flags, `INVALID_ARGUMENTS`).

- **Options**:
  - `--args <json>`: Positional arguments as a JSON object (e.g. `'{"spec_path":"input/spec.json"}'`)
  - `--flags <json>`: Named flags as a JSON object (e.g. `'{"out_dir":"out"}'`)
  - `--db <url>`: SQLite URL (e.g., `sqlite://app.sqlite`)
  - `--no-build`: Run the existing generated command without rebuilding

### `mmx compile [dir]`

Verifies, builds (unless `--no-build`), and compiles the generated entrypoint into a single native executable with `bun build --compile`.

- **Options**:
  - `--target <server|cli>`: `server` compiles `generated/server.ts` (default); `cli` compiles `generated/cli.ts` (requires at least one `command` document)
  - `--outfile <path>`: Output path (defaults to `dist/app-server` or `dist/app-cli`)
  - `--no-build`: Compile existing `generated/` artifacts without rebuilding

### `mmx test [dir]`

Runs generated contract and integration tests (`generated/tests`) from declared endpoint, `fn`, and `command` `tests[]` cases.

- **Options**:
  - `--pg`: Run tests against PostgreSQL instead of in-memory SQLite (`TEST_DATABASE_URL`, `DATABASE_URL`, or Docker `postgres:16-alpine`)

---

## Exit Codes

| Exit Code | Meaning |
| --- | --- |
| `0` | Success |
| `1` | General CLI / runtime configuration failure (e.g., missing `generated/tests` or unavailable Docker/`TEST_DATABASE_URL` under `--pg`) |
| `2` | L3 static verification failed (`MMX-E*` errors) |
| `3` | Transpiled TypeScript (`tsc --noEmit`) or Biome check failed during `mmx build` |
| `4` | Generated contract/integration test failure during `mmx test` |
| `5` | Lockfile drift detected (`mmx.lock.json` mismatch under `--frozen-lockfile`) |

---

## Static Diagnostic Codes (`MMX-E001` – `MMX-E015`)

| Code | Severity | Meaning |
| --- | --- | --- |
| `MMX-E001` | `ERROR` | JSON parse error or top-level schema validation error (including `schema_version !== "0.1"`), a `type` document that is not exactly one of `fields` / `tag` + `variants`, or a table column typed `ref` / `json_any` |
| `MMX-E002` | `ERROR` | Invalid identifier format (`^[a-z][a-z0-9_]{1,48}$`) or duplicate node/file ID |
| `MMX-E003` | `ERROR` | Broken cross-file or model symbol reference (`uses` target, table, column, capability, error code, or a `ref` type name) |
| `MMX-E004` | `ERROR` | Unresolved expression reference (`input.*`, `steps.*`, `auth.*`, `env.*`) or incompatible field/output type |
| `MMX-E005` | `ERROR` | Plaintext secret literal (`postgres://`, `sk-...`, `Bearer ...`, etc.) outside `{ "$env": "..." }` |
| `MMX-E006` | `ERROR` | Undeclared environment variable referenced via `$env` or `env.<NAME>` |
| `MMX-E007` | `ERROR` | Forbidden syntax/identifier/assignment inside `Expr` expression (`eval`, `fetch`, `process`, `;`, `{`, `=`, etc.), or an expression that does not follow the grammar (`Syntax error in expression at position N: …`) |
| `MMX-E008` | `ERROR` | Nested `transaction` or `parallel` container step inside another `transaction` or `parallel` block |
| `MMX-E009` | `ERROR` | Network/external side-effect step (`http_call`) placed inside a database `transaction` block |
| `MMX-E010` | `ERROR` | Row-level lock (`lock: "for_update"`) used outside a `transaction` block |
| `MMX-E011` | `ERROR` | Floating-point arithmetic or literal used on a `decimal` field instead of `dec.*` helpers |
| `MMX-E012` | `ERROR` | Missing `custom/<module>.ts` file or exported function referenced by `custom_call` |
| `MMX-E013` | `ERROR` | Circular dependency detected across `.mmx.json` `uses` graph, fn references (`call` / `map` / `reduce`), or `ref`s between `type` documents |
| `MMX-E014` | `WARN` | Multiple `for_update` locks on the same table inside a transaction (canonical PK ordering is emitted automatically) |
| `MMX-E015` | `ERROR` | Endpoint step pipeline does not terminate with a `return` step |
