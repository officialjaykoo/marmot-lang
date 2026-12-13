# MMX-IR v0.1 Reference

> **⚠ Legacy reference (v0.4 JSON IR).** Superseded by the redesign in [`docs/spec/08-redesign.md`](spec/08-redesign.md) (2026-12-12): programs are now written in a TypeScript subset (`.mmx.ts`), and MMX-IR is an internal compiler representation. Kept only to read the existing `src/` code and `fixtures/`.
>
> **이전 설계 참고용.** v0.4 JSON IR(`.mmx.json`) 레퍼런스다. 새 언어 규칙은 08 문서 3장을 따른다.

**MMX-IR** (`.mmx.json`) is the declarative intermediate representation compiled by `mmx` into **Hono + Drizzle ORM + Zod + Biome** TypeScript. Since v0.4 (M11) it is a general-purpose declarative language: besides HTTP APIs and batch jobs it builds reusable function libraries, CLI programs, sandboxed file tools, and standalone executables (see [`docs/spec/00-project-design.md`](spec/00-project-design.md) §7 for its deliberate limits).

---

## 1. Document Kinds

Every `.mmx.json` file specifies `"schema_version": "0.1"` and one `"kind"`:

1. **`model`** (`ir/models/*.mmx.json`): `"kind": "model"`. Declares `domain`, `env` variables, `capabilities` (`postgres`, `sqlite`, `http`, `queue`, `fs` using `{ "$env": "KEY" }` URLs/secrets), `errors` (`code`, `http_status`, `message`), and `tables` (`columns`, optional `indexes`).
2. **`endpoint`** (`ir/endpoints/*.mmx.json`): `"kind": "endpoint"`. Declares `uses` (linked models), `route` (`method`, `path`), optional `auth` (`required`, `roles`), `idempotency`, `retry`, `on_failure_dlq`, `input` (`params`, `query`, `headers`, `body`), `output` (`"200"`, `"201"`, etc.), `steps[]`, and declarative contract `tests[]` (supporting `status`, `headers`, `body_match`, `json_equals`, `text_equals`, `text_contains`).
3. **`job`** (`ir/jobs/*.mmx.json`): `"kind": "job"`. Declares `uses`, `trigger` (`cron`, `queue`, `cli_batch`), `source` (`csv_stream`, `json_stream`, `db_cursor` with `table` and `batch_size`), `concurrency`, `retry`, `dlq` (`{ "table": ... }` or `{ "file_path": ... }`), optional `summary_table` (supporting `summary.input_sha256` and row counters), and `steps[]`. CSV streaming preserves RFC-4180 quoted multiline records and computes incremental SHA-256 digests (`input_sha256`).
4. **`fn`** (`ir/fns/*.mmx.json`, v0.4): `"kind": "fn"` reusable typed function: `id`, `uses`, optional `description`, `input` (argument map), `output` (`TypeRef`), `steps[]` ending in `return` (`value` or `body`), and `tests[]` (`args`, `expect.returns_equals` / `returns_match` / `error_code`, optional `seed`). Called from any document via the `call` op; cyclic `fn` calls are rejected (`MMX-E013`). Emitted as `generated/fns/<id>.ts`.
5. **`command`** (`ir/commands/*.mmx.json`, v0.4): `"kind": "command"` CLI program: `cli` (`name` in kebab-case, `description`), `input` (`args`, `flags`), optional `output`, `steps[]` ending in `return` (`raw_body` / `value` / `body`, optional `exit_code` 0–255), optional `fs_roots` (M15: `{ "<fs capability id>": "<flag name>" }`; when the flag is given it replaces that capability's root for the run; the key must be an `fs` capability, `MMX-E003`, and the value a declared string flag, `MMX-E004`), and `tests[]` (`args`, `flags`, `files`, `expect.exit_code` + `stdout_equals` / `stdout_contains` / `json_equals` / `files_written` / `error_code`). Expected failures never crash: a declared domain error (including one raised inside a called fn), bad input data (`INVALID_INPUT`: malformed JSON or a failed typed `let` / fn input), or an fs path outside the capability root (`PATH_OUTSIDE_WORKSPACE`) exits `1`; invalid args/flags exit `2` with code `INVALID_ARGUMENTS`; stdout is empty and stderr gets one JSON line `{"error":{"code","message"}}`. Emitted as `generated/commands/<id>.ts` plus the standalone `generated/cli.ts`; run with `mmx exec`, package with `mmx compile`.
6. **`type`** (`ir/types/*.mmx.json`, M13): `"kind": "type"` named type: `id`, optional `description`, and exactly one of `fields` (a record) or `tag` + `variants` (a tagged sum type; each variant is a field map and the `tag` field holds the variant name, so a variant must not declare it). Other documents use it as `{ "type": "ref", "name": "<id>" }`; unknown names are `MMX-E003`, refs between types must not form a cycle (`MMX-E013`; model trees as node tables). Emitted as `generated/types.ts` (`type_<id>` Zod schema + `Type_<id>` type, records as `z.object`, sum types as `z.discriminatedUnion`). An fn whose `output` is a `ref` validates its `return` value with that schema.

**Namespaces (M15).** A `fn` or `type` in a subfolder of its kind folder has a qualified name: `ir/fns/text/norm.mmx.json` with id `norm` is `text/norm`; a document directly in `ir/fns/` keeps its plain id. Folder names match `^[a-z][a-z0-9_]{0,48}$` (`MMX-E002`). References (`call.fn`, `map.fn`, `reduce.fn`, `{ "type": "ref", "name" }`) always use the full qualified name; there is no relative lookup, and the same id may live in two namespaces. Two fns (or two types) with the same qualified name are `MMX-E002` duplicates. `export: false` on a `fn` or `type` (default `true`) lets only documents in the same namespace folder reference it directly (`MMX-E003` elsewhere); values of a private type may still flow out through a public fn. `uses` stays a list of IR file paths for linking and impact analysis; references resolve by qualified name, so listing fns/types there is optional. Generated file stems join the folders with `.` (`generated/fns/text.norm.ts`), TypeScript identifiers with `$` (`execute_text$norm`, `type_text$word`), and the `fns` map in `generated/index.ts` is keyed by the qualified name (`"text/norm"`); the output stays a flat folder.

**Assets (M15).** Every file under the project's `assets/` folder (subfolders allowed) can be read in an expression as `asset.text('<name>')`, where `<name>` is the path below `assets/` and must be one string literal (not a literal: `MMX-E004`; no such file: `MMX-E003`). Only referenced assets are embedded into `generated/assets.ts` (CRLF/CR normalized to LF) and imported by the files that use them.

Every build also emits the library barrel `generated/index.ts` (`createApp`, `fns`, `commands`, `jobs`, `createSqliteDatabase`, `loadEnv`, standard library) so other Bun/TypeScript projects can import the generated code directly.

An `fs` capability (`{ "id": "workspace", "type": "fs", "url": { "$env": "WORKSPACE_DIR" } }`) declares a sandbox root: runtime paths that are empty, absolute, drive-prefixed, or contain `..` are rejected (`fsHelpers.resolveJailedPath`).

---

## 2. Built-in Type System (`TypeRef`)

| Type | Constraints / Attributes | Notes |
| --- | --- | --- |
| `string` | `min`, `max`, `pattern`, `nullable`, `default`, `pk`, `unique` | Maps to Zod string + SQL TEXT |
| `int` | `min`, `max`, `nullable`, `default`, `pk`, `unique` | Safe integer |
| `bigint` | `nullable`, `default` (numeric string), `pk`, `unique` | Exact integer string (`/^-?\d+$/`) mapped to `NUMERIC(38,0)` (PG) / `TEXT` (SQLite); computed via `bint.*`, JSON-safe |
| `decimal` | `precision` (1–38), `scale` (0–18), `gt`, `gte`, `lt`, `lte`, `nullable`, `default` | Stored as `NUMERIC` (PG) / `TEXT` (SQLite); computed via `decimal.js`, never JS `number` |
| `boolean` | `nullable`, `default` | Boolean flag |
| `uuid` | `pk`, `unique`, `nullable`, `default` (e.g., `"gen_random_uuid"`) | RFC UUID v4 validated |
| `timestamp` | `nullable`, `default` (e.g., `"now"`) | ISO-8601 UTC timestamp |
| `enum` | `values[]`, `nullable`, `default` | Non-empty string literals |
| `json` | `schema` (object field map), `nullable` | Structured JSON object |
| `array` | `items`, `min`, `max`, `nullable` | Bounded nested collection |
| `ref` (M13) | `name`, `nullable` | A `kind: "type"` document; runtime-validated, statically treated as `json`. Not allowed as a table column (`MMX-E001`) |
| `json_any` (M13) | `nullable` | Any JSON value before validation (`unknown`); inspect it with `json.kind` / `get` / `has` / `flatten`. Not allowed as a table column (`MMX-E001`) |
| `map` (M14) | `values`, `nullable` | Immutable string-keyed dictionary (`Record<string, T>`), read and rebuilt with `map.*`. Allowed at the top level and as an object field; not as a table column (`MMX-E001`) |

---

## 3. Step Operations (21 Ops)

All step IDs must match `^[a-z][a-z0-9_]{1,48}$` and be unique within the file.

### Leaf Ops (19)

1. **`guard`**: Checks `condition`; throws mapped `error` (`ERROR_CODE`) on failure.
2. **`db_get`**: Fetches a single row from `table` matching `where` (`lock: "for_update"` allowed inside `transaction`; optional `not_found_error`).
3. **`db_query`**: Queries `table` with composite `where` expressions or `FilterOperator` (`eq`, `neq`, `gt`, `gte`, `lt`, `lte`, `is_null`, `is_null_unless`), `order_by` (`asc` | `desc`), `cursor` pagination, and `limit`. Decimal and bigint range filters execute accurately via `decimal.js` and `BigInt`.
4. **`db_insert`**: Inserts `values` into `table` with optional `on_conflict` (`"error"` | `"do_nothing"`).
5. **`db_update`**: Updates columns (`set`) on `table` matching multi-column `where` predicates; optional `conflict_error` emits a domain error (e.g., `409 VERSION_CONFLICT` for optimistic CAS updates) instead of `500` when zero rows match.
6. **`http_call`**: Calls external `http` capability (`method`, `path`, `timeout_ms`, optional `retry`, `headers`, `query`, `body`, `response_schema`, `fallback`).
7. **`custom_call`**: Invokes pure Escape Hatch function exported from `custom/<module>.ts` (`args`, explicit `returns` type including nested `json` object `schema` accessible via `steps.<id>.<field>`).
8. **`return`**: Ends endpoint pipeline with JSON `body`, raw text `raw_body`, or Base64-decoded binary `body_base64` (plus optional `content_type` and `headers`). JSON `input.body` fields marked `nullable: true` are optional in requests. Every endpoint must end with `return` (`MMX-E015`).

General-purpose leaf ops (v0.4):

9. **`db_delete`**: Deletes rows of `table` matching `where`; returns `{ deleted_count }`; optional `not_found_error` when nothing matched.
10. **`let`**: Binds an immutable intermediate value (`value`). With an explicit `type`, the value is validated at runtime by the generated Zod schema, which is how `json.parse(...)` results become typed (no casts).
11. **`map`**: Filters (`filter`) and transforms a finite array (`items`, `item_var`; for the position use `arr.enumerate`) without nested loops. The body is exactly one of `expr` or `fn` + `args` (M12: a reference to another `kind: "fn"` document, called per item; `args` may use `item_var`).
12. **`reduce`**: Left fold over a finite array (`items`, `initial`, `acc_var`, `item_var`, required `returns`). The body is exactly one of `expr` or `fn` + `args` (M12: the fn output is the next accumulator and must match `returns`). Optional `stop_when` (M12): a boolean checked on the new accumulator after each item; when true the remaining items are skipped.
12a. **`select`** (M12): `cases: [{ condition, value }]` and `default` — binds the value of the first case whose condition is true, else `default`. Fn references from `call`, `map` and `reduce` must not form a cycle (`MMX-E013`).
13. **`call`**: Calls a `kind: "fn"` module with `args` (names and types checked statically, `MMX-E004`).
14. **`fs_read`**: Reads a file inside an `fs` capability root (`path`, `encoding`: `utf8` | `base64`, optional `not_found_error`) → `{ path, content, size_bytes, sha256 }`.
15. **`fs_write`**: Writes LF-normalized `content` inside the root (`mkdirs` defaults to `true`) → `{ path, size_bytes, sha256 }`.
16. **`fs_list`**: Lists sorted POSIX-relative paths inside the root (`path`, `suffix`, `recursive`) → `string[]`.
16a. **`fs_exists`** (M15): `path` → `boolean`; whether the path exists inside the root.
16b. **`fs_delete`** (M15): Deletes a file or folder inside the root (`path`, `recursive`, `not_found_error`) → `{ path, deleted }` (`path` root-relative with `/`). Refuses the capability root itself (sandbox error); a folder needs `recursive: true`; a missing path returns `deleted: false` unless `not_found_error` is set (that domain error is thrown; `MMX-E003` if the code is not declared in the linked models). Both new ops need an `fs` capability (`MMX-E003` otherwise).

Optional `when` guard expression is supported on leaf steps (except `return`). In `fn` documents `return` uses `value`/`body`; in `command` documents it also accepts `exit_code`.

### Container Ops (2, Non-Nestable)

17. **`transaction`**: Executes `steps[]` atomically (`capability`, optional `isolation`: `"read_committed"` | `"serializable"`). Prohibits nested `transaction`/`parallel` (`MMX-E008`) and internal `http_call` (`MMX-E009`). Multiple `for_update` locks on the same table emit canonical PK sorting automatically (`MMX-E014`).
18. **`parallel`**: Runs named `branches` concurrently bounded by `max_concurrency` (`1..100`) under `"fail_fast"` or `"all_settled"`.

---

## 4. `Expr` Expressions & Whitelist Rules

IR fields accepting expressions are single pure JS-like expressions. They must follow the formal grammar in `docs/spec/01-mmx-ir-schema-and-samples.md` 2.2.1 (operators `! - * / % + < > <= >= === !== == != && || ?? ?:`, member access `.`/`?.`, calls, `[index]`, array literals, template literals, and arrow functions only as call arguments). Anything else — e.g. a dangling operator (`a ===`), unbalanced brackets, `**`, `...`, or `??` mixed with `&&`/`||` without parentheses — is a syntax error (`MMX-E007`). The parser (`src/ir/expr-parser.ts`) is non-recursive (tokenizer state machine + shunting-yard):
- Allowed roots: `input.*`, `steps.*`, `auth.*`, `env.*`, `error.*`, `summary.*`.
- Built-in helpers:
  - Decimal math: `dec.add(a, b)`, `dec.sub(a, b)`, `dec.mul(a, b)`, `dec.div(a, b)`, `dec.gt(a, b)`, `dec.gte(a, b)`, `dec.lt(a, b)`, `dec.lte(a, b)`, `dec.eq(a, b)` (raw `+`, `-`, `*`, `/` or float literals on `decimal` fields trigger `MMX-E011`). Each of `add`/`sub`/`mul`/`div` takes an optional third argument, the result scale (an int, default `2`); the result is rounded to that many decimals, so pass a larger scale when the exact result needs more (e.g. `dec.mul(x, '0.1', 3)`). Operands must be strings: write an int as a template, `` `${n}` ``. A string literal counts as a decimal only when it has a fractional part (`'0.0'`).
  - BigInt math: `bint.add(a, b)`, `bint.sub(a, b)`, `bint.mul(a, b)`, `bint.div(a, b)`, `bint.gt(a, b)`, `bint.gte(a, b)`, `bint.lt(a, b)`, `bint.lte(a, b)`, `bint.eq(a, b)` (exact 64-bit+ integer arithmetic).
  - Time: `time.nowIso()`.
  - Crypto & Integrity (`sec.*`): `sec.sha256Hex(data)`, `sec.sha256Base64Hex(base64)`, `sec.hmacSha256Hex(secret, data)`, `sec.timingSafeEqual(a, b)`, `sec.rsaPssVerify(data, sigBase64, publicKeyPem)`, `sec.rsaPssSign(data, privateKeyPem)` (SHA-256 RSA-PSS with digest-length salt).
  - Semantic Versions (`ver.*`): `ver.isValid(v)`, `ver.compare(a, b)`, `ver.gte(a, b)`, `ver.gt(a, b)`, `ver.lte(a, b)`, `ver.lt(a, b)`, `ver.eq(a, b)`.
  - Strings (`str.*`, v0.4): `trim`, `lower`, `upper`, `split`, `join`, `replaceAll`, `startsWith`, `endsWith`, `includes`, `slice`, `padStart`, `slugify`.
  - Arrays (`arr.*`, v0.4): `len`, `first`, `last`, `slice`, `unique`, `sortAsc`, `concat`, `flatten`, `range`, `sumInt`, `includes`. Array literals (`[a, b]`) are allowed.
  - JSON (`json.*`, v0.4): `stringify`, `parse`, `keys`, `values`. M13, emitted only when a project calls them: `tryParse(text)` → `{ ok, value, error }` (never throws), `kind(v)` → `"null" | "boolean" | "number" | "string" | "array" | "object"`, `get(v, path)` (path is an array of keys / indexes; `null` when absent), `has(v, path)`, `flatten(v)` → pre-order node table `{ id, parent, key, path, kind, value }[]` (no recursion; `path` joins keys with `.`).
  - M14, emitted only when a project calls them (positions are UTF-16 code units; every new sort is code point order): `str.len`, `charAt`, `codeAt`, `indexOf`, `lastIndexOf`, `chars`, `repeat`, `isDigit`, `isAlpha`, `isSpace` (ASCII), `quoteJson`, `normalizeLf`, `utf8Len`; `arr.sortBy` (stable), `groupBy` (→ map), `indexOf`, `flatMap`, `any`, `all`, `enumerate` (→ `[index, value]`), `zip`; `re.test` / `re.matchAll` (flags fixed to `u` / `gu`, → `{ match, index, groups }[]`); `map.get` (`null` when absent), `has`, `set`, `delete` (return a new map), `keys` / `values` / `entries` (key order), `fromEntries`; `set.of`, `has`, `add`, `delete`, `union`, `intersect`, `diff` (a set is a duplicate-free string array in code point order).
  - M15, emitted only when a project calls them: `path.join(...parts)`, `path.dirname`, `path.basename`, `path.relative(from, to)`, `path.normalize` (strings only, no file system access, always `/`, backslashes treated as `/`; all return string); `asset.text('<name>')` → string (see Assets above).
  - Safe integer math (`math.*`, v0.4): `minInt`, `maxInt`, `clampInt`, `absInt`, `roundDivInt`.
- Forbidden (`MMX-E007`): statements or assignments (`;`, `{`, `}`, `=`, `+=`, `++`), loops/control keywords (`if`, `for`, `while`, `return`, `throw`), and side-effectful globals (`fetch`, `process`, `Bun`, `eval`, `Function`, `setTimeout`, etc.).

---

## 5. Escape Hatch (`custom/*.ts`) Isolation

Domain logic that requires imperative code (e.g., cryptographic HMAC verification or complex state transition rules) lives in `custom/<module>.ts` and is called via `custom_call`. Pure isolation is enforced by **Biome** overrides + non-injection of runtime/DB handles:
- `noExplicitAny: "error"`
- `noProcessEnv: "error"`
- `noRestrictedGlobals`: blocks `fetch`, `process`, `Bun`
- `noRestrictedImports`: blocks `fs`, `node:fs`, `node:http`, `node:https`, `node:net`, `drizzle-orm`, and `../generated/db/*`

---

## 6. Determinism, Lockfile & Source Maps

- **`mmx.lock.json`**: Stores `mmx_version`, `schema_version`, `template_hash`, `target_versions`, and LF-normalized SHA-256 `ir_hashes` for every `.mmx.json` file. Running `mmx build` twice on identical IR produces zero bytes of diff.
- **Source Map Comments**: Transpiled files emit `// @mmx-node: <relPath>#<nodeId>` markers so `tsc`, `biome`, and `bun test` failures map back to the exact IR node ID.
