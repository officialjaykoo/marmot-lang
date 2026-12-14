// t1 invoice_total: exact decimal totals, coupons, domain errors as Result.
type Line = { sku: string; qty: int; unit_price: decimal };
type Invoice = { subtotal: decimal; discount: decimal; total: decimal; item_count: int };
type InvoiceError = "EMPTY_INVOICE" | "INVALID_QUANTITY" | "DUPLICATE_SKU" | "UNKNOWN_COUPON";

export function invoice_total(
  lines: Line[],
  coupon: Option<string>,
): Result<Invoice, InvoiceError> {
  if (lines.length === 0) {
    return err("EMPTY_INVOICE");
  }
  if (lines.some((l) => l.qty < 1)) {
    return err("INVALID_QUANTITY");
  }
  let seen: Map<string, boolean> = map.empty();
  for (const line of lines) {
    if (seen.has(line.sku)) {
      return err("DUPLICATE_SKU");
    }
    seen = map.set(seen, line.sku, true);
  }
  let subtotal = dec.fromInt(0);
  let itemCount = 0;
  for (const line of lines) {
    subtotal = dec.add(subtotal, dec.mul(dec.fromInt(line.qty), line.unit_price));
    itemCount = itemCount + line.qty;
  }
  let discount = dec.fromInt(0);
  if (coupon.kind === "some") {
    switch (coupon.value) {
      case "SAVE10":
        discount = dec.mul(subtotal, dec.lit("0.1"));
        break;
      case "FLAT5": {
        const five = dec.lit("5.00");
        discount = dec.cmp(subtotal, five) < 0 ? subtotal : five;
        break;
      }
      default:
        return err("UNKNOWN_COUPON");
    }
  }
  return ok({ subtotal, discount, total: dec.sub(subtotal, discount), item_count: itemCount });
}
