# AGENTS.md — MarmotLang (`mmx`) Agent Guidelines

This repository follows the hard constraints and standard execution loop defined in the MarmotLang specs under `docs/spec/` (Markdown, the single source for every agent): `00` design v0.4 (general-purpose language, with its explicit limits), `01` MMX-IR schema, `02` CLI/verifier/transpiler design, `03` benchmark protocol, `04` execution guide & milestone log, `05` general-purpose extension spec.

## 0. Agent-Neutral Principle

- This file is the **single source of truth** for every AI coding agent and human contributor. Write rules here only.
- Tool-specific instruction files (`CLAUDE.md`, `GEMINI.md`) contain nothing but an `@AGENTS.md` import. Never add rules to them.
- Completion is decided by tooling, not by an agent's report: `bun run check` (see Hard Constraint 8).

## 1. Hard Constraints (Never Violate)

1. **Zero-API / Zero-MCP**: Never install or implement any LLM API client (`@google/genai`, `openai`, `@anthropic-ai/sdk`, etc.), API key prompts, HTTP agent daemons, or MCP servers (`@modelcontextprotocol/sdk`). `mmx` is a 100% offline CLI tool.
2. **Fixed Target & Dev Stack**: Use Bun exclusively as runtime and package manager. Transpiler output stack is fixed to **Hono + Drizzle ORM + Zod + Biome**. Never introduce Express, Prisma, Jest, ESLint, or Prettier.
3. **No Type Safety Bypass**: Never relax `strict`, `noUncheckedIndexedAccess`, `exactOptionalPropertyTypes`, or `noImplicitReturns` in `tsconfig.json`. Never use `any`, `as unknown as`, `@ts-ignore`, or `@ts-expect-error` in source or generated code.
4. **No Scope Creep**:
   - Do not build an LLVM/MLIR backend or custom bytecode VM.
   - Do not add nested Branch/Loop control-flow nodes to the MMX-IR schema. A `map`/`reduce` step whose body **references** a separate `fn` document is a reference, not a nested node, and is allowed; cyclic references stay forbidden (`MMX-E013`). See decision D2 in `docs/spec/06-self-hosting.md`.
   - Do not build a static dataflow purity analyzer for TypeScript host code (`custom/` is isolated solely via non-injection of context handles + Biome lint rules).
   - Do not implement distributed SAGA compensation transactions.
5. **Deterministic Code Generation**: `mmx build` output files must never contain generation timestamps, random IDs, or OS-specific path separators (`\`). Running `mmx build` twice on identical IR must produce zero bytes of `git diff`.
6. **Financial / Precision Arithmetic**: Never convert `decimal` types into JavaScript `number` floating-point values.
7. **MIT License & Naming Consistency**: Maintain repo name `marmot-lang`, CLI `mmx`, IR extension `.mmx.json`, IR name `MMX-IR`, and MIT license.
8. **No Unverified Completion Reports**: A milestone is complete only when `bun run check` (= `bunx tsc --noEmit && bunx biome check . && bun test`) plus milestone DoD commands exit with code `0` in observed command output.

## 2. Standard Execution Loop

Repeat this 5-step deterministic loop for every task:

1. **Read Spec**: Check the relevant sections of `docs/spec/00`–`05` and plan the exact files to change. If the language surface (document kinds, step ops, CLI commands) changes, update the specs and `docs/*-reference.md` in the same task.
2. **Write Failing Tests First (TDD)**: Author `tests/*.test.ts` before writing implementation code.
3. **Minimal Implementation**: Implement strictly what the spec defines; avoid unnecessary abstractions or unused utilities.
4. **3-Way Verification** (single command, identical for every agent and human):
   ```bash
   bun run check   # bunx tsc --noEmit && bunx biome check . && bun test
   ```
5. **Local Fix & Re-verify**: Fix root causes from error logs until all three checks exit `0`, then commit cleanly per milestone.
