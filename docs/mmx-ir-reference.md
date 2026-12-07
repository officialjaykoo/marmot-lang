# MMX-IR v0.1 Reference

**MMX-IR** (`.mmx.json`) is the declarative intermediate representation compiled by `mmx` into **Hono + Drizzle ORM + Zod + Biome** TypeScript.

---

## 1. Document Kinds

Every `.mmx.json` file specifies `"schema_version": "0.1"` and one `"kind"`:

1. **`model`** (`ir/models/*.mmx.json`): Declares `domain`, `env` variables, `capabilities` (`postgres`, `sqlite`, `http`, `queue` using `{ "$env": "KEY" }` URLs/secrets), `errors` (`code`, `http_status`, `message`), and `tables` (`columns`, optional `indexes`).
2. **`endpoint`** (`ir/endpoints/*.mmx.json`): Declares `uses` (linked models), `route` (`method`, `path`), optional `auth` (`required`, `roles`), `idempotency`, `retry`, `on_failure_dlq`, `input` (`params`, `query`, `headers`, `body`), `output` (`"200"`, `"201"`, etc.), `steps[]`, and declarative contract `tests[]` (supporting `status`, `headers`, `body_match`, `json_equals`, `text_equals`, `text_contains`).
3. **`job`** (`ir/jobs/*.mmx.json`): Declares `uses`, `trigger` (`cron`, `queue`, `cli_batch`), `source` (`csv_stream`, `json_stream`, `db_cursor` with `table` and `batch_size`), `concurrency`, `retry`, `dlq` (`{ "table": ... }` or `{ "file_path": ... }`), optional `summary_table` (supporting `summary.input_sha256` and row counters), and `steps[]`. CSV streaming preserves RFC-4180 quoted multiline records and computes incremental SHA-256 digests (`input_sha256`).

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

---

## 3. Step Operations (10 Ops)

All step IDs must match `^[a-z][a-z0-9_]{1,48}$` and be unique within the file.

### Leaf Ops (8)

1. **`guard`**: Checks `condition`; throws mapped `error` (`ERROR_CODE`) on failure.
2. **`db_get`**: Fetches a single row from `table` matching `where` (`lock: "for_update"` allowed inside `transaction`; optional `not_found_error`).
3. **`db_query`**: Queries `table` with composite `where` expressions or `FilterOperator` (`eq`, `neq`, `gt`, `gte`, `lt`, `lte`, `is_null`, `is_null_unless`), `order_by` (`asc` | `desc`), `cursor` pagination, and `limit`. Decimal and bigint range filters execute accurately via `decimal.js` and `BigInt`.
4. **`db_insert`**: Inserts `values` into `table` with optional `on_conflict` (`"error"` | `"do_nothing"`).
5. **`db_update`**: Updates columns (`set`) on `table` matching multi-column `where` predicates; optional `conflict_error` emits a domain error (e.g., `409 VERSION_CONFLICT` for optimistic CAS updates) instead of `500` when zero rows match.
6. **`http_call`**: Calls external `http` capability (`method`, `path`, `timeout_ms`, optional `retry`, `headers`, `query`, `body`, `response_schema`, `fallback`).
7. **`custom_call`**: Invokes pure Escape Hatch function exported from `custom/<module>.ts` (`args`, explicit `returns` type including nested `json` object `schema` accessible via `steps.<id>.<field>`).
8. **`return`**: Ends endpoint pipeline with JSON `body`, raw text `raw_body`, or Base64-decoded binary `body_base64` (plus optional `content_type` and `headers`). JSON `input.body` fields marked `nullable: true` are optional in requests. Every endpoint must end with `return` (`MMX-E015`).

Optional `when` guard expression is supported on leaf steps (except `return`).

### Container Ops (2, Non-Nestable)

9. **`transaction`**: Executes `steps[]` atomically (`capability`, optional `isolation`: `"read_committed"` | `"serializable"`). Prohibits nested `transaction`/`parallel` (`MMX-E008`) and internal `http_call` (`MMX-E009`). Multiple `for_update` locks on the same table emit canonical PK sorting automatically (`MMX-E014`).
10. **`parallel`**: Runs named `branches` concurrently bounded by `max_concurrency` (`1..100`) under `"fail_fast"` or `"all_settled"`.

---

## 4. `Expr` Expressions & Whitelist Rules

IR fields accepting expressions are single pure JS-like expressions checked by `expr-guard.ts`:
- Allowed roots: `input.*`, `steps.*`, `auth.*`, `env.*`, `error.*`, `summary.*`.
- Built-in helpers:
  - Decimal math: `dec.add(a, b)`, `dec.sub(a, b)`, `dec.mul(a, b)`, `dec.div(a, b)`, `dec.gt(a, b)`, `dec.gte(a, b)`, `dec.lt(a, b)`, `dec.lte(a, b)`, `dec.eq(a, b)` (raw `+`, `-`, `*`, `/` or float literals on `decimal` fields trigger `MMX-E011`).
  - BigInt math: `bint.add(a, b)`, `bint.sub(a, b)`, `bint.mul(a, b)`, `bint.div(a, b)`, `bint.gt(a, b)`, `bint.gte(a, b)`, `bint.lt(a, b)`, `bint.lte(a, b)`, `bint.eq(a, b)` (exact 64-bit+ integer arithmetic).
  - Time: `time.nowIso()`.
  - Crypto & Integrity (`sec.*`): `sec.sha256Hex(data)`, `sec.sha256Base64Hex(base64)`, `sec.hmacSha256Hex(secret, data)`, `sec.timingSafeEqual(a, b)`, `sec.rsaPssVerify(data, sigBase64, publicKeyPem)`, `sec.rsaPssSign(data, privateKeyPem)` (SHA-256 RSA-PSS with digest-length salt).
  - Semantic Versions (`ver.*`): `ver.isValid(v)`, `ver.compare(a, b)`, `ver.gte(a, b)`, `ver.gt(a, b)`, `ver.lte(a, b)`, `ver.lt(a, b)`, `ver.eq(a, b)`.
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
