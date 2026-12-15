# Verified build receipt

| Field | Value |
|---|---|
| Change (one line) | Notes HTTP API: create, get, optimistic PATCH, list with search and code point sort |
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
  pass  testParseNoteInputValid
  pass  testParseNoteInputInvalid
  pass  testParsePatchInput
  pass  testCompareCodePoints
  pass  testListItems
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
| POST validation (types, title 1–80, body 0–2000) | testParseNoteInputValid, testParseNoteInputInvalid |
| PATCH body validation (`expected_version` integer) | testParsePatchInput |
| GET list: sort by title (code points), then id | testCompareCodePoints, testListItems |
| GET list: `q` case-sensitive substring filter | testListItems |
| 404 / 409 / 201 / 200 HTTP behaviour | hidden acceptance tests (`node run-tests.mjs`) |

## Warnings left (E400, E405) and why they are acceptable

- None.
