# MarmotLang (`mmx`) v0.1.0

**MarmotLang (`mmx`)** is a semantic intermediate representation (**MMX-IR**) and deterministic TypeScript transpiler designed for backend HTTP APIs and CSV/batch ETL data pipelines.

- **Target Output Stack**: **Bun + Hono + Drizzle ORM + Zod + Biome**
- **AI Integration Principle**: **Zero-API / Zero-MCP** — 100% offline standalone CLI toolchain
- **Precision Arithmetic**: `decimal` types map to `NUMERIC`/`TEXT` + `decimal.js`, never JS `number` floats
- **License**: MIT ([LICENSE](LICENSE))

---

## Quickstart

```bash
# 1. Install dependencies & build standalone binary
bun install
bun build --compile src/cli/index.ts --outfile dist/mmx

# 2. Initialize a new MarmotLang project (includes AGENTS.md & .agents skill)
mmx init my-service
cd my-service

# 3. Export a compact prompt context bundle for interactive Zero-API authoring
mmx prompt --scope ir/endpoints/transfer_funds.mmx.json --with-examples

# 4. Run L3 static semantic & security verification (MMX-E001–MMX-E015)
mmx verify

# 5. Deterministically transpile MMX-IR -> generated/ TypeScript & OpenAPI 3.1 + check tsc/biome
mmx build

# 6. Execute declarative contract tests (or run local server via `mmx dev`)
mmx test
```

---

## Architecture & Pipeline

1. **L1 (`MMX-IR`, `.mmx.json`)**: Declarative JSON schemas for `model`, `endpoint`, and `job` documents ([MMX-IR Reference](docs/mmx-ir-reference.md)).
2. **L2/L3 Static Verifier (`src/verifier/`)**: Enforces 15 rules (`MMX-E001`–`MMX-E015`), `{ "$env": "..." }` secret separation, non-nestable containers, `Expr` expression whitelisting, `decimal.js` arithmetic safety, Escape Hatch `custom_call` resolution, and `--changed` impact analysis ([CLI Reference](docs/cli-reference.md)).
3. **L4 Deterministic Transpiler (`src/transpiler/`)**: Emits reproducible `generated/` TypeScript modules (Zod validators, Drizzle PostgreSQL + SQLite schemas, Hono routers with canonical deadlock-safe `for_update` lock ordering & idempotency, streaming CSV ETL jobs, Bun contract tests) with `mmx.lock.json` pinning and `// @mmx-node` sourcemaps.
4. **L5 Verification & Guardrails (`src/runner/`)**: Validates generated code with strict `tsc --noEmit`, `biome check .` (isolating `custom/` from I/O, `process.env`, and `drizzle-orm`), and `bun test`.

---

## 4-Way Benchmark Summary (Scenarios 1–5)

All 5 backend/ETL benchmark scenarios pass identically across all 4 comparison groups (**A1** Raw TS, **A2** Opinionated Hono+Drizzle+Zod, **B** Naive JSON Spec, **C** MarmotLang `MMX-IR`):

- **Blackbox Suites (`bun test benchmarks/suites`)**: **76 passed, 0 failed** across Scenarios 1–5
- **Compact `mmx prompt` Context Bundle**: `3,811` – `4,710` estimated tokens across all 5 scenario endpoints/jobs
- **10,000-Row CSV Stream ETL (Scenario 4)**: `857 ms` (`11,669 rows/s`) end-to-end with `decimal.js` currency conversion and JSONL DLQ isolation
- Full breakdown & limitations (`M1–M4`, `M7` pending interactive Zero-API LLM trials; `--pg` untested without Docker): see [Final 4-Way Benchmark Report](benchmarks/results/final_benchmark_report.md).

---

## Documentation

- [CLI Reference (`mmx init`, `prompt`, `verify`, `build`, `dev`, `run`, `test`, exit codes `0–5`)](docs/cli-reference.md)
- [MMX-IR v0.1 Schema & Semantics Reference](docs/mmx-ir-reference.md)
- [AI Gateway Reference Fixture (`fixtures/scenario6_ai_gateway`)](fixtures/scenario6_ai_gateway/ir/models/ai_gateway.mmx.json)
- [Quant Ledger Reference Fixture (`fixtures/scenario7_quant_ledger`)](fixtures/scenario7_quant_ledger/ir/models/quant_ledger.mmx.json)
- [Matgo Engine & Kibo Reference Fixture (`fixtures/scenario8_matgo_engine`)](fixtures/scenario8_matgo_engine/ir/models/matgo_arena.mmx.json)
- [PixelMind Studio & Binary PNG Reference Fixture (`fixtures/scenario9_pixelmind_studio`)](fixtures/scenario9_pixelmind_studio/ir/models/pixel_studio.mmx.json)
- [TetherForge Signed Release Control-Plane Fixture (`fixtures/scenario10_tetherforge_control`)](fixtures/scenario10_tetherforge_control/ir/models/tetherforge_control.mmx.json)
- [Offline AI Benchmark Trial Recorder (`benchmarks/record-trial.ts`)](benchmarks/record-trial.ts)
- [Final 4-Way Benchmark Report](benchmarks/results/final_benchmark_report.md) | [JSON](benchmarks/results/final_benchmark_report.json)

---

## Development Checks

```bash
bunx tsc --noEmit
bunx biome check .
bun test
```
