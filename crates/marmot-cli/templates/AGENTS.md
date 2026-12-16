# AGENTS.md

MarmotLang project: TypeScript syntax in `.marmot.ts`, checked and built by `marmot`. Write normal TypeScript (same behaviour as Node). Start source files with `// marmot: TS syntax, no async/Promise/npm`.

1. Read `intent.md`; if it is unclear, ask.
2. Write the code and tests: turn the examples of `intent.md` into `assertEqual(actual, expected)` in `main.test.marmot.ts`.
3. Run `marmot check main.marmot.ts && marmot test`. Done only when both exit 0; report their real output.
4. Each error ends with `marmot explain <code>` (one short page). `marmot fix main.marmot.ts` applies the exact edits. Read nothing else first.

What you cannot guess: entry point `export function main(cli: Cli, fs: Fs): Exit` returns `{ code, stdout, stderr }`; side effects only through capability parameters (no `console`, `fetch`, `Date`, `Math.random`, `process`); refused: `async`/`Promise`, npm, `any`, `as`, inheritance, `s[i]`; marmot names: `int`, `Result<T, E>` (`ok(v)`, `err("CODE")`, test `r.kind === "ok"`), `equals(a, b)`, `decreases(n)`. A run-time stop prints `marmot: <reason with the operands>` and `    at function (file:line:col)` lines (innermost first): fix the first `at` line. Names follow `docs/rules/09-naming.md` (TS built-ins keep TS names and behaviour; marmot extras are camelCase functions in lowercase namespaces such as `str.`, `list.`, `simd.`; a `Fast` suffix means the result can differ from the TS-exact one). Do not silence the checker with casts or by deleting tests. Add dependencies only with `marmot add <git url>@<tag>`. `marmot.json` `"permissions"` lists what the program may touch (files, network …); the checker infers every effect and refuses the rest (E304). Add a permission only when the task needs it, and say so in your report.
