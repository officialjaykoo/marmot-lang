# AGENTS.md

Rules for any AI coding tool or person working in this project. This project is written in MarmotLang (`.marmot.ts`: TypeScript syntax, checked and compiled by `marmot`). Start every source file with `// marmot: TS syntax, no async/Promise/npm`.

## Before you write code

1. Read `intent.md`: what the program must do, with examples. If it is empty or unclear, ask for the intent; do not guess.
2. Read the language rules once: `llms.txt` (summary) and `docs/marmot-rules.md` in the marmot repository (all rules on one page).

## Write code

- Plain TS syntax. Declare parameter and return types of every function. Use `int` for counts and indexes.
- Side effects only through capability parameters (`fs: Fs`, `net: Net`, `db: Db`, `clock: Clock`, `rand: Rand`, `log: Log`). No `console`, `process`, `fetch`, `Date`, `Math.random`, `async`, `Promise`, npm.
- Recursion and `while` loops need a base case and one value that gets smaller; otherwise write `decreases(measure);` first in the body.
- Write the test first: literal input and expected output in `*.test.marmot.ts` (`assertEqual(actual, expected)`). Never compute the expected value with the code under test.

## Verify (the only completion rule)

```
marmot check main.marmot.ts && marmot test
```

- Both must exit with code 0. Paste the real output into `VERIFIED.md`; do not report "done" without it.
- An error shows `in TS`, `in marmot` and a `fix`. Run `marmot fix main.marmot.ts` to apply the exact edits, read what it says changed TS behaviour, then check again.
- Warnings (E400, E405) mean termination was not shown: add a base case or `decreases(...)`. `marmot check --strict` turns them into errors.

## Do not

- Do not silence the checker with casts, `any` or by deleting the failing test.
- Do not add dependencies except with `marmot add <git url>@<tag>`.
