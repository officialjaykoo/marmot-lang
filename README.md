# MarmotLang (`marmot`)

> **A language that verifies AI-written code before it runs: written like TypeScript, as dependable as Rust, about as fast as Go.**

```
TS syntax (.marmot.ts) ──► Rust compiler marmot (oxc parser → Marmot IR → checks) ──► native executable (Cranelift + runtime)
```

## Current state (2026-12-17)

- **Goals (owner decision 2026-12-14):** the language AI agents write code in, and a language for building AI software (when the two conflict, the first wins). "Mojo for TypeScript": native, verified, for AI — not a Bun or Deno clone, so there is no event loop, no `Promise` and no npm.
- The name is `marmot` (formerly `mmx`, renamed on 2026-12-15 because it clashed with Intel MMX). Errors have a `MARMOT-E###` code and an English message; `--format json` gives spans and machine-applicable fixes.
- Stage 1 in progress. `marmot check`, `fix`, `ir`, `build`, `run` and `test` handle multiple files (import), user generics, `class` without inheritance, the standard library (TS built-in names with TS behaviour), regular expressions and the capabilities `Fs`, `Db`, `Net`, `Rand`, `Clock`, `Log` and `Ffi`, and TS-style workers. The 6 tasks in `examples/` pass all their golden calls.
 SQLite (`db`), the HTTP server and `tensor`/`simd.matmulFast` are official packages outside the core (`docs/rules/10-packages.md`).
- **Any TS syntax marmot accepts gives the same result as TS/Node; anything that would run differently is a compile error with a fix** (batch 2a, 2026-12-15: `number`, `null`/`undefined`, `?.`, `??`, `interface`, `enum`, tuples, destructuring …). The table of accepted and refused syntax is [`docs/ts-syntax.md`](docs/ts-syntax.md); `tests/diff/` runs the same programs under Node and marmot and compares the output. Batch 2b added closures and exceptions (`throw`, `try`/`catch`/`finally`, `class X extends Error`).
- Feature extensions (owner decision 2026-12-13): calling C (`declare function` + `ffi: Ffi`), git-based packages (`marmot add`, `marmot.json`, `marmot.lock`), `class` without inheritance, workers that share nothing (batch 6: TS's `new Worker(new URL(…, import.meta.url), { type: "module" })`, `postMessage` with transfer, `w.receive()` instead of an event loop; `docs/rules/11-workers.md`), concurrent HTTP requests (one database transaction per request). Decreasing self-recursion (`decreases`, owner decision 2026-12-13). `while` and `do...while` (a warning when termination cannot be shown, an error under `--strict`; owner decision 2026-12-14).
- **Owner decision 2026-12-13:** the TS output (TS back end), Bun and the old TS implementation were deleted (tag `legacy-ts`). `int` is stored in 64 bits but holds only values a TS number holds exactly (anything else is a compile error or stops the program — never a number that silently differs from TS); string `.length` is the UTF-16 length, as in TS. The HTTP server entry point `handle` and `http.match` came back via `tiny_http`. First real program: [`apps/todo-api`](apps/todo-api/main.marmot.ts) (a to-do REST API on SQLite). On Windows, to send non-ASCII text with curl use a UTF-8 file (`--data-binary @body.json`) instead of `-d '…'`, or run `chcp 65001` first — otherwise the text is sent in the console code page and the server rejects it with 400 (a correct rejection).
- Reference documents: [`docs/spec/08-redesign.md`](docs/spec/08-redesign.md) (design, Korean), one-page rules: [`docs/marmot-rules.md`](docs/marmot-rules.md), remaining work: [`docs/HANDOFF.md`](docs/HANDOFF.md) (Korean).

## At a glance

```ts
type Line = { sku: string; qty: int; unit_price: decimal };
type InvoiceError = "EMPTY_INVOICE" | "INVALID_QUANTITY";

export function total(lines: Line[]): Result<decimal, InvoiceError> {
  if (lines.length === 0) {
    return err("EMPTY_INVOICE");                 // failures as values
  }
  let sum = dec.fromInt(0);
  for (const l of lines) {
    sum = dec.add(sum, dec.mul(l.unit_price, dec.fromInt(l.qty)));   // decimal is an exact decimal
  }
  return ok(sum);
}
```

- **Syntax:** a TS subset (`.marmot.ts`). There is no `any`, `unknown`, inheritance (`extends`, except `class X extends Error`) or `async`. `class` has no inheritance; it has read-only fields and methods (values are made only with `new`, and a changed value is a new instance). Nothing looks like TS but behaves differently (the same name has the same behaviour; a different behaviour has a different name).
- **Concurrency:** the language has no shared memory and no `async`. Parallel work uses workers (their own thread and heap; messages are copied or moved, typed arrays transferred; a worker's error reaches the parent as an `ErrorEvent`); the HTTP server takes several requests at once and wraps the database work of one request in one transaction.
- **Checks (`marmot check`):** types, handling of missing values and `Result`, exhaustive `switch`, changing values (`push` or `p.f = v` on a local variable changes only that variable, and is refused when another name holds the same value — accepted only where the result equals TS), side effects (capability parameters; the compiler infers what each function does — files read and written, hosts, environment variables, programs, C functions, clock, randomness, database — through calls and closures, `marmot check --effects`, and with a `marmot.json` refuses anything its `"permissions"` do not allow, Deno-style names checked at compile time, E304), termination (`for` has a fixed range; for `while` and recursion the checker finds a decreasing value by itself — a child of a tree, `xs.slice(1)` after a length check, `n - 1` after `if (n <= 0) return`, `n - i` of `while (i < n)`, `hi - lo` of a binary search — and otherwise you write `decreases(hi - lo);` as the first statement of the body, as in Dafny. If it cannot be shown, a warning (an error under `--strict`); recursion without a base case is an error; functions calling each other need one parameter that gets smaller in all of them). Every error shows "in TS you would…, here…" and the fixed code; TS habits (`==`, `var`, `T | null | undefined`, `String(x)`, `forEach` …) get the exact replacement text, which `marmot fix` applies.
- **Output:** one executable: a Cranelift object file linked by a C linker with the runtime static library (`crates/marmot-rt`, a thin layer on the Rust standard library).
- **Values do not change behind your back:** local variables can be changed as in TS (`xs.push(x)`, `p.f = v`), but only that variable changes. Other variables, fields and functions holding the value do not see the change (where TS would change them too, the checker refuses, so the result equals TS). Parameters cannot be changed.
- **Memory:** Perceus reference counting. Shared values never change, so no cycles form, and a value with a single holder is changed in place (`xs.push(x)` does not copy).
- **Principles:** an offline tool (no LLM API, no MCP), deterministic output, `decimal` is never converted to floating point, MIT license.

## Usage

```bash
cargo build                                    # target/debug/marmot and the runtime libmarmot_rt.a
target/debug/marmot check examples/t2_top_words.marmot.ts
target/debug/marmot fix my_file.marmot.ts                # applies the errors' "fix (marmot fix)" edits to the file (e.g. tests/fix/before.marmot.ts → after.marmot.ts)
target/debug/marmot run examples/t2_top_words.marmot.ts top_words '{"text":"aa bb aa","limit":2}'
target/debug/marmot run examples/t5_csv_summary.marmot.ts sales.csv
target/debug/marmot test tests/test-command
```

Native linking needs a C linker (gcc or clang; change it with `MARMOT_LINKER`).

### VS Code

An extension that starts `marmot lsp` (the language server, standard input/output only) is in [`editors/vscode`](editors/vscode/README.md): errors while you type (TS habits, the rules here, the fixed code), types and signatures on hover, go to definition (across imports), completion (fields and methods after `x.`, namespaces such as `str.`). Colouring is VS Code's built-in TypeScript grammar. It is not on the marketplace; install it as a local `.vsix`:

```bash
cd editors/vscode && npm install && npm run package      # marmot-lang.vsix
code --install-extension marmot-lang.vsix                 # marmot on PATH, or the setting marmot.serverPath
```

### Supported targets

`marmot` builds executables **for the computer it runs on** (cross-compiling is not supported yet). The targets below are supported by design; only `x86_64-pc-windows-gnu` is tested (CI, `.github/workflows/check.yml`, `windows-latest`, and the development computer). The others have not been run since CI was reduced to Windows (2026-12-15).

| Target | OS and CPU | Object file | Linker (default) | Runner (not run now) |
|---|---|---|---|---|
| `x86_64-pc-windows-gnu` | Windows x86-64 | COFF | the mingw gcc shipped with Rust | `windows-latest` |
| `x86_64-unknown-linux-gnu` | Linux x86-64 | ELF (PIC, linked as PIE) | `cc` | `ubuntu-latest` |
| `aarch64-unknown-linux-gnu` | Linux ARM64 | ELF (PIC) | `cc` | `ubuntu-24.04-arm` |
| `aarch64-apple-darwin` | macOS Apple silicon | Mach-O (PIC) | `cc` (clang; the linker signs ad hoc) | `macos-latest` |
| `x86_64-apple-darwin` | macOS Intel | Mach-O (PIC) | `cc` (clang) | `macos-15-intel` |

- Cranelift picks the object format, the calling convention (Windows x64 / System V / Apple ARM64) and the `_` symbol prefix on macOS for the host target. Runtime functions take and return only 64-bit values, so the convention differences do not show.
- The system libraries linked with the runtime are exactly what `rustc --print native-static-libs` reports during `cargo build` (`crates/marmot-cli/build.rs`).
- `marmot` built for Windows MSVC (`*-windows-msvc`) cannot link yet (use the gnu target).
- The same on every OS: output line breaks are `\n`, the `fs` path separator is `/` (Windows also accepts `\`), absolute paths, drive letters and `..` are `OUTSIDE_ROOT`, `fs.listFiles` is in code point order, `clock.nowMs()` is milliseconds since 1970. Executable names get `.exe` only on Windows.

## Verification (what CI runs)

CI runs this on every push. Locally, run only the tests related to your change (`AGENTS.md` hard constraint 8).

```bash
cargo fmt --check && cargo clippy --all-targets -q -- -D warnings && cargo build -q && cargo test -q
```

## Documents

- [`llms.txt`](llms.txt): the summary for AI agents (also what `marmot init` scaffolds around: `AGENTS.md`, `intent.md`, a test, a verified-build receipt).
- [One-page rules](docs/marmot-rules.md) · [TS syntax table](docs/ts-syntax.md) · [API reference](docs/reference/README.md) · [TS built-ins table](docs/builtins.md) · [08 design (reference, Korean)](docs/spec/08-redesign.md)
- [Working rules `AGENTS.md`](AGENTS.md) — hard constraints and the work loop every AI tool and person follows (`CLAUDE.md` only points to it)
- [AI-writing benchmark](benchmarks/ai-authoring/README.md): the harness, tasks and results (7 tasks, marmot against TypeScript)
- [Document index](docs/README.md): where every document is

## License

MIT ([LICENSE](LICENSE))
