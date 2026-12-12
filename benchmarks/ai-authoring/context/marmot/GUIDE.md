# Writing a task in MarmotLang (MMX-IR)

You will implement a task as a **MarmotLang project**: JSON documents (`.mmx.json`) under `ir/`. The `mmx` toolchain verifies them and compiles them to TypeScript. You write only IR; you never write TypeScript.

## 1. What to read

1. This guide.
2. `docs/mmx-ir-reference.md` — the full language reference (document kinds, types, the 21 step ops, expression helpers).
3. The worked example in `benchmarks/ai-authoring/context/marmot/example/` — a complete project for the example task described in `benchmarks/ai-authoring/tasks/e0_example/task.md`. It shows a `model`, a `fn`, a `command` and `endpoint`s that pass all checks.

## 2. Entry points (how your project is called)

| Task kind | What to write |
|-----------|---------------|
| Library function | A `kind: "fn"` document in `ir/fns/` whose `id` is the function name. Tests call it with an `args` object whose keys are your `input` fields. |
| CLI command | A `kind: "command"` document in `ir/commands/` whose `id` is the command id and `cli.name` the command name. Tests call it with `args` and `flags` objects. |
| HTTP API | `kind: "endpoint"` documents in `ir/endpoints/` plus a `model` with a `sqlite` capability whose URL is `{ "$env": "DATABASE_URL" }`. |

- Every project needs a `kind: "model"` document in `ir/models/` that declares the `errors` (code, http_status, message) your steps raise, the `env` variables and the `capabilities` you use.
- Files: declare an `fs` capability whose URL is `{ "$env": "WORKSPACE_DIR" }`. Paths in `fs_*` steps are relative to that root; absolute paths and `..` are rejected automatically with `PATH_OUTSIDE_WORKSPACE` (exit code 1).
- A domain error is raised with `guard` (or `not_found_error` / `conflict_error` on ops that support them). In a `fn` it becomes a thrown error carrying the code; in a `command` it becomes exit code 1 with `{"error":{"code","message"}}` on stderr; in an `endpoint` it becomes the declared `http_status` with that JSON body.
- Commands: missing or wrongly typed args/flags exit 2 with `INVALID_ARGUMENTS` automatically. On success, the `return` step's `body` is printed to stdout as JSON.
- Endpoints: an invalid request body returns 400 with error code `VALIDATION_ERROR` automatically.

## 3. Rules for this benchmark

- Write everything in IR. **Do not create `custom/`** (no TypeScript escape hatch).
- Use `schema_version: "0.1"` in every document and snake_case ids.
- Tests in the IR (`tests[]`) are optional; they are not used for grading.
- Do not run any command. Your files are checked after you finish.

## 4. How your submission is checked

1. `mmx verify` — static checks `MMX-E001`…`MMX-E015` (schema, references, expression grammar, types, decimal safety, …).
2. `mmx build` — generates TypeScript and checks it with `tsc` (strict) and Biome.
3. Hidden behaviour tests written from the task's requirement text.

## 5. Language summary

- Document kinds: `model` (ir/models), `endpoint` (ir/endpoints, HTTP API), `job` (ir/jobs, batch), `fn` (ir/fns, reusable typed function), `command` (ir/commands, CLI program), `type` (ir/types, a named record `fields` or a tagged sum type `tag` + `variants`; use it as `{ "type": "ref", "name": "<id>" }`, no cycles).
- Data & control step ops: `guard`, `db_get`, `db_query`, `db_insert`, `db_update`, `db_delete`, `http_call`, `custom_call`, `call` (invoke an `fn`), `transaction`, `parallel`, `return`.
- Value step ops (flat, no nested loops): `let` (add `type` to validate e.g. `json.parse` output), `map` (filter + transform an array), `reduce` (fold an array; `returns` required; `stop_when` ends early), `select` (first true case of `cases`, else `default`). A `map`/`reduce` body is either one `expr` or a separate `fn` (`fn` + `args`) for multi-step bodies.
- File step ops (need an `fs` capability): `fs_read`, `fs_write`, `fs_list`, `fs_exists` (boolean), `fs_delete`.
- Standard library inside expressions: `str.*`, `arr.*`, `json.*`, `math.*`, `dec.*`, `bint.*`, `sec.*`, `ver.*`, `time.*`, `path.*`, `re.*` (`test`, `matchAll`), `map.*` (string-keyed dictionaries, type `{ "type": "map", "values": ... }`), `set.*` (sorted unique string arrays). Sorts use code point order. Unvalidated JSON is `{ "type": "json_any" }`: inspect it with `json.tryParse`, `json.kind`, `json.get(v, [path])`, `json.has`, `json.flatten`.
- Never nest `transaction` or `parallel`; never put `http_call` inside `transaction`.
- Every `endpoint`, `fn` and `command` ends with a `return` step; `fn` calls must not form cycles.
- For `decimal` values always use `dec.add/sub/mul/div/gt/gte/lt/lte/eq`; raw `+ - * /` on decimals is an error (`MMX-E011`).

### Expression grammar (summary)

An expression is one pure JS-like expression: literals (numbers without exponents, `'…'`/`"…"` strings, `` `…${expr}…` `` templates, `true`/`false`/`null`, array literals), member access `.` and `?.`, indexing `[i]`, calls, operators `! - * / % + < > <= >= === !== == != && || ?? ?:`, and arrow functions **only as call arguments** (`steps.items.map(x => x.id)`). `??` cannot be mixed with `&&`/`||` without parentheses. Not allowed: statements, `;`, `{ }`, assignments, `++`, `**`, `...`, loops, `if`/`for`/`return`/`throw`, and globals such as `fetch`, `process`, `Bun`, `eval`. Roots: `input.*`, `steps.*`, `env.*`, `auth.*`, `error.*`, plus the iteration variables you name in `map`/`reduce` and the helper namespaces above.
