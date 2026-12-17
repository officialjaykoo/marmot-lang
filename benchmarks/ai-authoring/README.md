# AI authoring benchmark: marmot vs TypeScript

**Question:** how fast does an AI agent get to a correct program in marmot, compared with TypeScript?

The same model solves the same 7 tasks once in marmot and once in TypeScript. Each task × language is a fresh `claude -p` session in an empty work folder. The same hidden acceptance tests judge both. The main metric is **speed to correct**: wall time from the session start to the first run of the hidden tests that passes everything, plus the number of compile/test attempts and the tokens used.

The tasks, the hidden tests and the TS reference solutions come from the 2026-12-12 benchmark (tag `legacy-ts`, `benchmarks/ai-authoring/`). That run used the old JSON IR, forbade the agent to run commands, and gave a pass/fail per attempt. This version measures a real agent loop instead: the agent writes code, runs the compiler and the tests itself, and stops when the tests pass.

## Tasks

| # | Task | Kind | Core |
|---|------|------|------|
| t1 | `invoice_total` | function | exact decimal sums, coupon, 4 error codes |
| t2 | `top_words` | function | word frequency, sort (count desc, word asc), top N |
| t3 | `apply_events` | function | order state machine, fold over events, invalid transitions |
| t4 | `check_config` | function | validate a JSON text, ordered error list (path, code) |
| t5 | `csv_summary` | CLI + files | CSV → per-category count/total JSON file, exit codes 1 and 2 |
| t6 | `docs_index` | CLI + files | collect `.md` titles in a folder into `INDEX.md` |
| t7 | `notes_api` | HTTP API + DB | create, read, list, update notes (version conflict 409) |

`tasks/<task>/task.md` is the requirement text (identical for both languages); `tasks/<task>/cases.ts` are the hidden tests. `contract/<lang>.md` says how the tests call the code in each language. `reference/<lang>/<task>/` are reference solutions: both languages must pass 100% (`harness/check-references.ts`).

## What the solver sees

Its work folder only (outside the repository, `%TEMP%/marmot-ai-bench/<run>/<lang>-<task>/`):

- **marmot:** what `marmot init` creates (`AGENTS.md`, `intent.md`, `main.marmot.ts`, `main.test.marmot.ts`, `marmot.json`; runs before 2026-12-15 also had `VERIFIED.md`), with `intent.md` replaced by the task text + `contract/marmot.md`; `llms.txt` and the documents it links to (`docs/marmot-rules.md`, `docs/ts-syntax.md`, `docs/builtins.md`, `docs/reference/`). `marmot` (release build of the current commit) is on `PATH`. Not the compiler source.
- **TypeScript:** `TASK.md` (the task text + `contract/ts.md`), a strict `tsconfig.json`, `package.json`, and `node_modules` with `typescript`, `@types/node`, `decimal.js`, `zod`, `hono` (`ts-env/`). Node 24.
- **Both:** `run-tests.mjs`, which runs the hidden tests through `harness/judge.ts` and prints only the failing test names and messages (static-check errors first: `marmot check` + `marmot build`, or strict `tsc` + banned patterns `any`, `as unknown as`, `@ts-ignore`, `@ts-expect-error`).

The prompt (`harness/solve.ts`, `promptFor`) is the same for both apart from the language name and the first file to read. The session runs with `--model <id> --tools Bash,PowerShell,Read,Write,Edit,Glob,Grep --setting-sources project --strict-mcp-config --disable-slash-commands --no-session-persistence`, so no user settings, MCP servers, skills, web access or subagents. The prompt tells the agent not to read outside its folder; this is an instruction, not a sandbox.

## Recorded per task and language (`runs/<run>/<lang>/<task>/`)

- `meta.json`: requested model, Claude Code CLI version, marmot commit, start/end time, exit code.
- `transcript.jsonl`: the full `stream-json` event stream of the session, each line stamped with milliseconds since start (`t`). The served model is in every assistant message and in the final `result` event's `modelUsage`.
- `judge-log.jsonl`: every `node run-tests.mjs` the agent ran (time, static errors with codes, passed/total, failing tests).
- `final-judge.json`: the harness's own run of the hidden tests after the session ended (the agent's own claim is not trusted).
- `solution/`: the final source files.

All of these pass through `harness/scrub.ts` at the end of a session: the home folder becomes `<home>` and the user name is removed from `ls -l` output.

`harness/score.ts <run>` turns these into `results/<run>.jsonl` (one row per task × language) and `results/<run>-scoreboard.md`.

## Run it

```bash
cargo build --release -p marmot-cli                         # the solver uses target/release/marmot.exe
(cd benchmarks/ai-authoring/ts-env && npm install)          # TypeScript side
node --experimental-transform-types benchmarks/ai-authoring/harness/check-references.ts   # 14/14 must pass
node --experimental-transform-types benchmarks/ai-authoring/harness/run-all.ts <run id> [--model claude-opus-5-5]
node --experimental-transform-types benchmarks/ai-authoring/harness/score.ts <run id>
```

One session: `harness/solve.ts <marmot|ts> <task> --run <id>`. `run-all.ts` skips sessions that already have a `final-judge.json`, so an interrupted run continues where it stopped. Windows only so far (`marmot.exe`, junctions for `node_modules`).

## Results

- `results/2026-12-15-opus-scoreboard.md`: generated scoreboard of the first run (Opus 5.5 for both languages).
- `results/2026-12-15-report.md`: the report on that run: totals, friction points, what to fix next.
- `results/2026-12-17-report.md` (+ `2026-12-17-opus-scoreboard.md`, `.jsonl`): marmot only, re-run at `b0d7771` with the same tasks and prompts (TS result reused from 12-15). It lists the small harness changes needed since `7c049e3`: docs subfolders copied, `marmot.json`/`marmot.lock` passed to the judge, t7 reference with its packages, and `harness/docs-read.mjs` for analysis.
