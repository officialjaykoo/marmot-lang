# MarmotLang (`marmot`)

**English** · [한국어](README.ko.md)

> **A language that verifies AI-written code before it runs: written like TypeScript, as dependable as Rust, about as fast as Go.**

marmot reads TypeScript syntax (`.marmot.ts` files), checks it hard, and compiles it to one native executable. It is made for AI agents to write code in: every error has a stable code, a source span and, where possible, an exact fix that `marmot fix` applies.

```
.marmot.ts  ──►  marmot (oxc parser → checker)  ──►  native executable (Cranelift + runtime)
```

## Why

- **Same syntax, same result.** Any TS syntax marmot accepts gives the same result as TS/Node. Anything that would run differently is a **compile error with a fix**, never the same syntax with another meaning.
- **Checked before it runs.** Types, missing values and `Result`, exhaustive `switch`, who may change a value, which side effects a function has, and whether recursion and loops end. Each error says what a TS author expects, what marmot does instead, and the fix.
- **Fast and small.** One native executable, no runtime to install, no event loop, no npm. Memory is reference counted (Perceus); there is no GC.
- **Offline.** No LLM API, no MCP, no network at build time. Output is deterministic: the same input gives byte-identical output.

## Hello, world

```ts
// hello.marmot.ts
// marmot: TS syntax, no async/Promise/npm
export function main(cli: Cli): Exit {
  const name = cli.args[0] ?? "world";
  return { code: 0, stdout: `Hello, ${name}!\n`, stderr: "" };
}
```

```bash
marmot check hello.marmot.ts          # hello.marmot.ts: no errors
marmot run hello.marmot.ts marmot     # Hello, marmot!
marmot build hello.marmot.ts          # a native executable
```

## Install

You need Rust and a C linker (`gcc` or `clang`; set another one with `MARMOT_LINKER`).

```bash
git clone https://github.com/officialjaykoo/marmot-lang
cd marmot-lang
cargo build --release                 # target/release/marmot (+ the runtime library)
```

Put `target/release` on your `PATH`. `marmot init [dir]` scaffolds a project: `main.marmot.ts`, a test, `intent.md`, `AGENTS.md` and `marmot.json`.

Only Windows (`x86_64-pc-windows-gnu`) is tested today. Linux (x86-64, ARM64) and macOS (Apple silicon, Intel) are supported by design but not run; `marmot` builds executables for the computer it runs on (no cross-compiling).

## Commands

| Command | What it does |
|---|---|
| `marmot check f.marmot.ts` | check only (`--format json` for spans and fixes, `--effects` for what each function touches, `--strict` turns warnings into errors) |
| `marmot fix f.marmot.ts` | apply the exact edits the errors carry |
| `marmot run f.marmot.ts [args]` · `marmot build` · `marmot test` | run, build an executable, run `*.test.marmot.ts` |
| `marmot explain E209` | one short page per error code |
| `marmot add <git url>@<tag>` | add a package (`marmot.json`, `marmot.lock`) |
| `marmot doc` · `marmot lsp` | generate the API reference · language server (VS Code extension in [`editors/vscode`](editors/vscode/README.md)) |

## The rules in short

- **Write normal TypeScript.** Refused: `any`, `unknown`, `as`, `@ts-ignore`, `var`, `==`, `async`/`Promise`, npm `import`, class inheritance (except `class X extends Error`). `int`, `decimal`, `Result<T, E>`, `equals(a, b)` and `decreases(n)` are the few names TS lacks.
- **Side effects only through capability parameters:** `fs: Fs`, `net: Net`, `clock: Clock`, `rand: Rand`, `log: Log`, `env: Env`, `proc: Proc`. There is no `console`, `fetch`, `process`, `Date.now` or `Math.random`. The checker infers each function's effects, and with a `marmot.json` its `"permissions"` must allow them (E304).
- **Values do not change behind your back.** `xs.push(x)` or `p.f = v` on a local variable changes only that variable; where another name could see the change, the checker refuses (E217).
- **Failures are values** (`Result`), and **numbers never silently differ from TS**: `int` holds only values a TS number holds exactly.
- **Loops and recursion must end:** the checker finds a decreasing value, or you write `decreases(expr);`. If it cannot show it, you get a warning (an error under `--strict`).
- **Threads share nothing:** TS's `new Worker(...)` with `postMessage`; messages are moved or copied.

The full one-page rules: [`docs/marmot-rules.md`](docs/marmot-rules.md). Accepted and refused TS syntax: [`docs/ts-syntax.md`](docs/ts-syntax.md).

## Packages and C

- **Packages** are git repositories of `.marmot.ts` files: `marmot add <git url>@<tag>`, then `import { f } from "name/file.marmot.ts"`. Heavy parts are official packages and are not in the core: `sqlite` (`db: Db`), `http-server` (`handle`, `http.*`) and `tensor` (`Tensor<[R, C]>`, `simd.matmulFast`). The error MARMOT-E305 prints the exact `marmot add` line. See [`docs/rules/10-packages.md`](docs/rules/10-packages.md).

  ```bash
  marmot add https://github.com/officialjaykoo/marmot-sqlite@v0.1.0 --as sqlite
  marmot add https://github.com/officialjaykoo/marmot-http-server@v0.1.0 --as http-server
  marmot add https://github.com/officialjaykoo/marmot-tensor@v0.1.0 --as tensor
  ```
- **C functions:** `declare function` plus the capability `ffi: Ffi` (`marmot build --link name`).

## Speed

Same-run, interleaved A/B against hand-written Go (median of many runs, whole process time, x Go = marmot time ÷ Go time; below 1 is faster than Go). Laptop i3-1315U, Windows; run-to-run noise about ±7%.

| program | x Go |
|---|---:|
| `sort` (300k numbers: `toSorted`, `map`, `filter`, `reduce`) | 0.65 |
| `strings` (build and scan a 400k-character string) | 0.63 |
| `counting` (400k keys in a `Map`) | 0.99 |
| `recursion` (`fib(35)`, a 2^20-node tree) | 1.03 |
| `numeric` (5M sieve and float sum) | 1.22 |
| `sortedmap` (`BTreeMap`, 500k sets) | 1.9 |

More programs, the method and what was dropped: [`tests/perf/README.md`](tests/perf/README.md).

## More

- [Document index](docs/README.md): rules, error codes, TS syntax table, TS built-ins, API reference, design.
- [`llms.txt`](llms.txt): the short summary for AI agents. [`AGENTS.md`](AGENTS.md): the working rules for contributors (human or AI).
- [`examples/`](examples/): six small programs (decimal invoice totals, word counts, event state machines, config checks, CSV and file tools).
- [AI-writing benchmark](benchmarks/ai-authoring/README.md): the same 7 tasks solved by an AI agent in marmot and in TypeScript.

## License

MIT ([LICENSE](LICENSE))
