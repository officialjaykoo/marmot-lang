# Verified build receipt

| Field | Value |
|---|---|
| Change (one line) | Implement `apply_events` order state machine (replaces greet scaffold) |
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
  pass  testHappyPath
  pass  testNoEvents
  pass  testCancel
  pass  testErrors
result: 4 passed, 0 failed, 0 files did not compile
```

Exit code: 0

## Intent rows covered

| Row of `intent.md` | Test function |
|---|---|
| PENDING+pay, PAID+ship, SHIPPED+deliver | testHappyPath |
| PENDING+cancel, PAID+cancel | testCancel |
| No events: state = initial, history [], steps 0 | testNoEvents |
| INVALID_STATE wins over UNKNOWN_EVENT | testErrors |
| UNKNOWN_EVENT checked before any transition (case-sensitive) | testErrors |
| INVALID_TRANSITION (SHIPPED+cancel, DELIVERED+pay, PAID+pay) | testErrors |

## Warnings left (E400, E405) and why they are acceptable

- None.
