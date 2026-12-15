# Verified build receipt

| Field | Value |
|---|---|
| Change (one line) | Implement `csv-summary` CLI (per-category exact decimal sums of a CSV) |
| Source files covered | `main.marmot.ts`, `main.test.marmot.ts` |
| marmot compiler (git commit it was built from) | unknown (`marmot` has no version command) |
| Date (UTC) | 2026-12-15 |

## `marmot check main.marmot.ts`

```
main.marmot.ts: no errors
```

Exit code: 0

## `marmot test`

```
./main.test.marmot.ts
  pass  testSummaryBasic
  pass  testHeaderOnly
  pass  testErrors
  pass  testNegative
  pass  testPaths
  pass  testCodePointOrder
result: 6 passed, 0 failed, 0 files did not compile
```

Exit code: 0

## `node run-tests.mjs`

```
PASSED: static check ok, 12/12 tests passed.
```

## Intent rows covered

| Row of `intent.md` | Test function |
|---|---|
| CRLF, blank lines ignored, trimmed category, sum per category, sorted output | testSummaryBasic |
| Header only → rows 0, categories [] | testHeaderOnly |
| INVALID_HEADER (empty file, wrong header), INVALID_ROW (field count, empty category, bad amount) | testErrors |
| Exact decimal totals with negative amounts | testNegative |
| PATH_OUTSIDE_WORKSPACE (absolute, `..`) | testPaths |
| Category sort in code point order | testCodePointOrder |

## Warnings left (E400, E405) and why they are acceptable

- None.
