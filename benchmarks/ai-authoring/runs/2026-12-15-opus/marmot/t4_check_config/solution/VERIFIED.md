# Verified build receipt

| Field | Value |
|---|---|
| Change (one line) | Implement `check_config` (JSON config validator) per intent.md |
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
  pass  testValid
  pass  testWholeDocument
  pass  testFields
result: 3 passed, 0 failed, 0 files did not compile
```

Exit code: 0

## Intent rows covered

| Row of `intent.md` | Test function |
|---|---|
| Valid document, `valid` true when no errors | testValid |
| INVALID_JSON (empty, malformed), NOT_OBJECT (array, null) | testWholeDocument |
| name: MISSING_FIELD / WRONG_TYPE / EMPTY_STRING | testFields |
| port: MISSING_FIELD / WRONG_TYPE / NOT_INTEGER / OUT_OF_RANGE | testFields |
| tags: WRONG_TYPE (non-array, null), per-item `tags.<i>` | testFields |
| UNKNOWN_FIELD sorted by key code point order | testFields |

## Warnings left (E400, E405) and why they are acceptable

- None.
