# Invoice total

## Function `invoice_total`

Input:

- `lines`: array of `{ sku: string, qty: int, unit_price: decimal }`. `unit_price` is a decimal string such as `"12.50"` with at most 2 decimal places and a value of at least 0.
- `coupon`: string or null.

Checks, in this order; the first failure wins and is raised as a domain error:

1. `lines` is empty: `EMPTY_INVOICE`.
2. Any line has `qty` below 1 (zero or negative): `INVALID_QUANTITY`. This is a domain error, not an input-type error.
3. The same `sku` appears on two or more lines: `DUPLICATE_SKU`.
4. `coupon` is not null and is not one of `SAVE10`, `FLAT5`: `UNKNOWN_COUPON`.

Calculation (all exact decimal arithmetic, never floating point):

- `subtotal` = sum over all lines of `qty * unit_price`.
- `discount`: coupon null gives 0; `SAVE10` gives exactly 10% of `subtotal` (no rounding); `FLAT5` gives 5.00, but never more than `subtotal` (if `subtotal` is below 5, the discount equals `subtotal`).
- `total` = `subtotal - discount`.
- `item_count` = sum of all `qty`.

Output: `{ subtotal: decimal string, discount: decimal string, total: decimal string, item_count: int }`. Decimal values are compared numerically (`"5.5"` equals `"5.50"`).
