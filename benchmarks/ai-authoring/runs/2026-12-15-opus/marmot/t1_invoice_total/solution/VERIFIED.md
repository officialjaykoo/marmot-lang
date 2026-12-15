# Verified build receipt

| Field | Value |
|---|---|
| Change (one line) | Implement `invoice_total` (validation, exact-decimal subtotal/discount/total, item count) |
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
  pass  testEmpty
  pass  testInvalidQuantity
  pass  testDuplicateSku
  pass  testUnknownCoupon
  pass  testNoCoupon
  pass  testSave10
  pass  testFlat5
result: 7 passed, 0 failed, 0 files did not compile
```

Exit code: 0

## Intent rows covered

| Row of `intent.md` | Test function |
|---|---|
| Check 1: empty lines → EMPTY_INVOICE | testEmpty |
| Check 2: qty < 1 → INVALID_QUANTITY (wins over a bad coupon) | testInvalidQuantity |
| Check 3: repeated sku → DUPLICATE_SKU (wins over a bad coupon) | testDuplicateSku |
| Check 4: unknown coupon → UNKNOWN_COUPON (case-sensitive) | testUnknownCoupon |
| subtotal, discount 0, total, item_count with no coupon | testNoCoupon |
| SAVE10 = exactly 10%, not rounded | testSave10 |
| FLAT5 = 5.00, capped at subtotal | testFlat5 |

## Warnings left (E400, E405) and why they are acceptable

- None.
