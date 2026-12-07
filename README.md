# MarmotLang (`mmx`)

**MarmotLang (`mmx`)** is a declarative semantic intermediate representation (**MMX-IR**) and deterministic TypeScript transpiler designed for backend API services and ETL data pipelines.

- **Target Stack**: Bun + Hono + Drizzle ORM + Zod + Biome
- **AI Integration Principle**: Zero-API / Zero-MCP (100% offline standalone CLI toolchain)
- **License**: MIT

## CLI Commands

- `mmx init` — Initialize a MarmotLang project structure and guardrails
- `mmx prompt --scope <target>` — Bundle minimal JSON Schema, target IR, and dependent model summaries to stdout
- `mmx verify [--changed] [--format json]` — Run L3 static semantic checks (`MMX-E001`–`MMX-E015`) and impact analysis
- `mmx build [--scope <target>]` — Deterministically transpile MMX-IR to `generated/` TypeScript and run `tsc` + `biome`
- `mmx test [--pg]` — Run contract & integration tests (`bun:sqlite` or Testcontainers PostgreSQL)

## Verification

```bash
bunx tsc --noEmit
bunx biome check .
bun test
```
