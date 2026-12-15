# Verified build receipt

| Field | Value |
|---|---|
| Change (one line) | Implement `top_words(text, limit)` per intent.md |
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
  pass  testBasic
  pass  testTieOrderAndSeparators
  pass  testEmpty
  pass  testInvalidLimit
result: 4 passed, 0 failed, 0 files did not compile
```

Exit code: 0

## Intent rows covered

| Row of `intent.md` | Test function |
|---|---|
| limit below 1 / above 50 -> INVALID_LIMIT (and 50 accepted) | testInvalidLimit |
| lowercase, split on non-[a-z0-9] (incl. `_`, `-`, accented letters), drop words < 2 chars | testBasic, testTieOrderAndSeparators |
| count desc, ties by word ascending; first `limit` entries | testBasic, testTieOrderAndSeparators |
| empty text / no kept words -> 0, 0, [] | testEmpty |

## Warnings left (E400, E405) and why they are acceptable

- None.
