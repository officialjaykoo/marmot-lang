# Verified build receipt

| Field | Value |
|---|---|
| Change (one line) | Implement `docs-index` CLI: writes `INDEX.md` listing `.md` files under `dir` |
| Source files covered | `main.marmot.ts`, `main.test.marmot.ts` |
| marmot compiler (git commit it was built from) | unknown (`marmot --version` is not a command) |
| Date (UTC) | 2026-12-15 |

## `marmot check main.marmot.ts`

```
main.marmot.ts: no errors
```

Exit code: 0

## `marmot test`

```
./main.test.marmot.ts
  pass  testTitle
  pass  testIndexed
  pass  testRender
  pass  testOutside
result: 4 passed, 0 failed, 0 files did not compile
```

Exit code: 0

## Acceptance tests (`node run-tests.mjs`)

```
PASSED: static check ok, 12/12 tests passed.
```

## Intent rows covered

| Row of `intent.md` | Test function |
|---|---|
| Title from first `# ` line, trimmed; fallback to file name without `.md` | testTitle |
| Only `.md` (case-sensitive); top-level `INDEX.md` skipped, sub-folder one indexed | testIndexed |
| Header `# Index\n\n`, one line per file, sorted by path (`a.md` before `a/b.md`), empty case | testRender |
| Absolute path / `..` is `PATH_OUTSIDE_WORKSPACE` | testOutside |

## Warnings left (E400, E405) and why they are acceptable

- None.
