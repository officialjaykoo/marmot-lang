# AGENTS.md — MarmotLang (`marmot`) working rules

MarmotLang is **"a language that verifies AI-written code before it runs"**: written like TypeScript, as dependable as Rust, about as fast as Go.

- **Goals (owner decision 2026-12-14):** (1) the language AI agents write code in, (2) a language for building AI software. When they conflict, (1) wins. Positioning: "Mojo for TypeScript" (native, verified, for AI; not a Bun or Deno clone — no event loop, no `Promise`, no npm). Details at the top of 08.
- **Current state (2026-12-15):** stage 1 in progress. There is one pipeline: **TS syntax (`.marmot.ts`, read with oxc) → Rust compiler (`marmot`, the checker) → native executable (Cranelift + runtime `crates/marmot-rt`, Perceus reference counting)**. `marmot check`, `fix`, `ir`, `build`, `run` and `test` handle multiple files (import), user generics, the standard library, regular expressions, the capabilities `Fs`, `Rand`, `Clock`, `Net`, `Db`, `Log`, `Ffi` and `Workers`, `class` without inheritance, and workers that share nothing. There is `marmot lsp` (a language server on standard input/output) and a VS Code extension (`editors/vscode`, local .vsix). The TS output (TS back end) and the old TS implementation were deleted by owner decision (2026-12-13; tag `legacy-ts`), and the constraints kept for TS were lifted: `int` is stored in 64 bits but holds only values a TS number holds exactly (user instruction 2026-12-13), and string `.length` is the UTF-16 length, as in TS. The HTTP server entry point `handle` and `http.match` are native via `tiny_http` (first real program: `apps/todo-api`). Batch 2a (2026-12-15) opened TS syntax and types: `number` (the JS number), `null`/`undefined`, `?.`, `??`, `interface`, `enum`, tuples, destructuring and more — accepted TS syntax gives the same result as Node, and whatever would run differently is an error with a fix (table `docs/ts-syntax.md`, Node differential tests `tests/diff/`). Batch 2b (2026-12-15) added closures (capture by value; changing a captured variable afterwards is E218) and exceptions (`throw`, `try`/`catch`/`finally`, `class X extends Error`, `instanceof`). Remaining work is in `docs/HANDOFF.md` and chapter 8 of `docs/spec/08-redesign.md`.
- **Reference documents:** `docs/spec/08-redesign.md` (design, decisions Q1–Q19 and owner decisions). The language rules, split by topic (index `docs/marmot-rules.md`; one page per error code in `docs/errors/`). The old design (JSON IR + TS transpiler, v0.4) is kept only as a record in `docs/archive/`.
- **Document language (owner decision 2026-12-15):** everything an AI agent reads is English only, with no Korean copy: this file, `README.md`, `docs/marmot-rules.md`, `docs/ts-syntax.md`, `docs/builtins.md`, `docs/reference/` and any other document an agent is pointed to. Korean stays only in the owner's documents `docs/spec/08-redesign.md` and `docs/HANDOFF.md`.

## 0. Agent-neutral principle

- This file is the **only source of rules** for every AI coding tool and every person. Rules are written here only.
- `CLAUDE.md` holds a single line importing this file (`@AGENTS.md`). Other tools read this file directly. Do not create new tool-specific instruction files.
- Do not name specific AI products in the rules or the specification.
- Completion is decided by the tools, not by an agent's report: the one verification command below (hard constraint 8).

## 1. Hard constraints (never break these)

1. **Zero-API / Zero-MCP:** do not install or implement LLM API clients (`@google/genai`, `openai`, `@anthropic-ai/sdk` and the like), API key input, HTTP agent daemons or MCP servers (`@modelcontextprotocol/sdk`). `marmot` is a 100% offline tool.
2. **Development stack:**
   - The compiler (`marmot`) is written in **Rust** (cargo workspace `crates/`). The TS parser is **oxc**; do not write a parser (08 Q1).
   - The output is **one native executable** (Windows gnu, Linux, macOS; README "Supported targets"; CI runs the verification command on 5 targets): the object file Cranelift makes is linked by a C linker with the runtime static library (`crates/marmot-rt`). No TS output, Bun or Node (Node and npm only to build the VS Code extension `editors/vscode`).
   - The runtime is a thin layer on the Rust standard library. Do not write your own data structures or algorithms; use the standard library or proven crates: regular expressions `regress` (ECMAScript; Rust `regex` and `fancy-regex` are forbidden), HTTP client `ureq` + `rustls` (no OpenSSL), database `rusqlite` (bundled), JSON `serde_json`, HTTP server `tiny_http` (synchronous, several request threads; the database work of one request is one transaction), UUID `uuid`.
3. **No type safety bypass:** the marmot language has no `any`, `unknown`, narrowing type assertions (`as`) or `@ts-ignore`, and the checker refuses them (E100, E110, E114). A program that passes the checker and then has a type mismatch at run time is a **compiler bug**. In the Rust code of the runtime and the compiler, `unsafe` is used only at the value-representation boundary (pointer ↔ `Rc`).
4. **No scope creep:**
   - **The language surface is a subset of TS syntax.** Do not invent keywords or symbols. Something that looks like TS but runs differently is forbidden (refusing it is allowed). Differences are exposed under different names. **Add only what the checker can decide** (08 section 3.1).
   - **Back end:** native (**Cranelift**) only. The behaviour reference is the golden files saved just before the TS output was deleted (`tests/native/`) and the ECMAScript specification (a TS built-in name behaves as in TS). LLVM is considered only if Cranelift cannot reach the speed target. **No bytecode VM or IR interpreter.**
   - **Memory:** Perceus reference counting (08 chapter 5). No Rust-style ownership and borrow checking, no GC.
   - **Side effects:** only through capability parameters (`db: Db`, `fs: Fs` and so on). There is no global I/O (`fetch`, `process`, `Date.now`, `Math.random`) (08 section 3.3.6).
   - **Not in stage 1:** shared mutable values (`mut`), `async`, shared memory between threads, a `custom/` escape hatch, npm package `import` (08 Q3, Q4, Q10, Q11).
   - **Owner decision (2026-12-13) — added:** calling C functions (`declare function` + capability `ffi: Ffi`), git-based package management (`marmot.json`, `marmot.lock`), `class` without inheritance, message passing without sharing (Web Worker-style `postMessage`, values are copied), then VS Code support. After that, by owner decision, **decreasing self-recursion**: the checker shows that one argument decreases at every self-call, or the author writes `decreases(expr);` as the first statement of the body (Dafny-style, no proofs; E405). Functions that call each other were added in batch 2c (user instruction 2026-12-15): one parameter position must get smaller at every call between them (warning E405 when not shown). Inheritance, `async`/`await` and shared memory are not added (08 chapter 8 *feature extension*). By user instruction (2026-12-13), **changing the value of a local variable** (`push`, `sort`, `p.f = v`, `m.set` …) was added: only that one variable changes (Swift-style value semantics), and where another name holds the same value so that the result could differ from TS, the checker refuses (E217). Numbers must never silently differ from TS: `int` holds only values a TS number holds exactly (08 chapter 8 *reducing friction where TS runs differently*).
   - **Owner decision (2026-12-14) — `while` and warnings:** `while`, `do...while` and `while (true)` (with `break`/`continue`) run exactly as in TS. A rule that asks the author to show something (termination) is a **warning**, an error only under `--strict`: if the checker finds a decreasing value or the author writes `decreases(expr);` as the first statement of the loop body, the loop "ends" (shown on LSP hover); otherwise warning E400. `while (true)` with `break` or `return`, and an intentionally endless `while (true)` (a server), are accepted without a warning. Recursion without a shown decreasing argument (E405) is a warning too; only recursion where every path calls itself again, so it can never end, is an error by default. Warnings do not make `check` or `build` fail (08 chapter 8 *`while` loops and warnings*).
   - **User instruction (2026-12-15) — batch 2a:** any TS syntax marmot accepts gives the same result as TS/Node; anything meant to differ is a compile error with a fix. Never the same syntax with a different result.
   - Do not build distributed SAGA compensation transactions. Self-hosting is on hold (08 Q13).
5. **Deterministic code generation:** the same input gives byte-identical output (object files, Marmot IR JSON dumps, diagnostics). Generated output contains no time, randomness or OS-specific path separator (`\`). Every ordering the compiler decides is Unicode code point order. Building the same input twice must leave `git diff` at 0 bytes.
6. **Financial / precision arithmetic:** never convert a `decimal` value to floating point (`float`).
7. **Names and license:** repository `marmot-lang`, CLI `marmot`, source extension **`.marmot.ts`**, internal representation name `Marmot IR` (JSON dump extension `.marmot.json`), MIT license. Error codes of the new language start at `MARMOT-E100` (subset E1xx, types E2xx, side effects E3xx, termination E4xx). The old JSON IR's `MMX-E001`–`E015` numbers (E001–E015) are never reused (08 Q15). The name was changed from `mmx` to `marmot` by owner decision (2026-12-14): crates `marmot`, `marmot-cli`, `marmot-rt`, files `marmot.json`, `marmot.lock`, environment variables `MARMOT_*`, runtime symbols `marmot_*`. **Diagnostics, CLI output and runtime messages are English** (AI agents read them): short and concrete, with a fixed code and a source span, and where possible a machine-applicable fix (`edit`).
8. **No unverified completion reports (owner decision 2026-12-15):** a task is complete only with real output of tests that ended with exit code `0`.
   - **Locally:** run only the tests related to the change (`cargo test <filter>` for the touched `tests/diff/`, `tests/native/` golden and error tests, plus `cargo fmt --check`), and push when those pass.
   - **CI** (`.github/workflows/check.yml`, windows-latest) runs the full suite on every push and pull request to main: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo build`, `cargo test`. If CI fails, fix it in the next commit.
   - Run the full suite locally (`cargo fmt --check && cargo clippy --all-targets -q -- -D warnings && cargo build -q && cargo test -q`) only when a change touches shared code that related tests cannot cover (checker core, runtime memory, code generation shared by many programs), and say why in the report.
   - Native output that differs from the golden files, heap values left over (`MARMOT_LEAK_CHECK=1`), or the check mode (`MARMOT_RC_CHECK=1`) stopping with a memory error is a **compiler bug**.
9. **Stage gates:** start the next stage only after the previous stage passed its success criteria; if a stop criterion is hit, stop and report (08 chapter 8). The stage 1 budget is 4 weeks of real work.

## 2. Standard execution loop

Repeat these 5 steps for every task.

1. **Check the specification:** read the relevant section of `docs/spec/08-redesign.md` and decide which files change before editing. When a language rule (syntax, checker rule, standard function, error code) changes, update 08, the one-page rules (`docs/marmot-rules.md`) and the TS syntax table (`docs/ts-syntax.md`) **in the same change**. A rule that is not in the one-page rules is not put in the checker either.
2. **Failing test first:** write the test before the implementation (`cargo test`; behaviour of whole programs as golden files in `tests/native/<name>/`, TS equivalence in `tests/diff/`).
3. **Minimal implementation:** implement only what the specification says. Do not build unused abstractions or tools.
4. **Verify (constraint 8):** run the tests related to the change locally; CI runs the full suite after the push.
5. **Fix and verify again:** fix the cause until the related tests pass, then commit and push per task. If CI fails, fix it in the next commit.

## 3. Reference sources

For built-ins and type rules, check the original first, then write the code. Ported code keeps its license notice (Apache 2.0 / BSD).

- **TypeScript compiler** (`typescript`, `typescript-go`): type checking, narrowing, error wording, `lib.d.ts`.
- **V8**: built-in algorithms and edge cases.
- **test262**: ECMAScript conformance, alongside the Node diff tests (`tests/diff/`).
- **TypeScript conformance tests** (`tests/cases/conformance` in the TypeScript repository): type rules.
- **Static Hermes**: typed JS AOT, unboxing and check removal.
- **Porffor**: AOT compilation, test262 tracking.
- **AssemblyScript**: strict TS subset, what to accept and what to refuse.
- **Boa**: built-ins written in Rust.
- **Koka and Lean 4**: Perceus reference counting and effect inference.
- **Swift**: value semantics and ARC optimisation.
