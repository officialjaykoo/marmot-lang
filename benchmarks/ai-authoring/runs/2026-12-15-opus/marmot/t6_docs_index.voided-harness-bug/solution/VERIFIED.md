# Verified build receipt

| Field | Value |
|---|---|
| Change (one line) | Implement `docs-index` CLI: writes `INDEX.md` listing Markdown files of `dir` |
| Source files covered | `main.marmot.ts`, `main.test.marmot.ts` |
| marmot compiler (git commit it was built from) | unknown (`marmot --version` is not a command) |
| Date (UTC) | 2026-12-15 |

## `marmot check main.marmot.ts`

```
main.marmot.ts: no errors
```

Exit code: 0 (also 0 with `--strict`)

## `marmot test`

```
./main.test.marmot.ts
  pass  testTitleFromHeading
  pass  testEmptyIndex
  pass  testSortedIndex
  pass  testFilters
  pass  testStripTrailingSlashes
result: 5 passed, 0 failed, 0 files did not compile
```

Exit code: 0

## `node run-tests.mjs`

```
PASSED: static check ok, 12/12 tests passed.
```

## Intent rows covered

| Row of `intent.md` | Test function |
|---|---|
| Title from first `# ` line, else file name without `.md` | testTitleFromHeading |
| Zero files gives `# Index\n\n` | testEmptyIndex |
| Line format, code point sort (`a.md` before `a/b.md`), sub-folder `INDEX.md` indexed | testSortedIndex |
| Only `.md` (case-sensitive), top-level `INDEX.md` skipped, absolute / `..` outside workspace | testFilters |
| `dir` given with trailing `/` | testStripTrailingSlashes |

## Warnings left (E400, E405) and why they are acceptable

- None.
