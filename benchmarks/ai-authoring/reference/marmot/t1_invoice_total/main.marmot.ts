// marmot: TS syntax, no async/Promise/npm
type Line = { sku: string; qty: int; unit_price: decimal };
type Invoice = { subtotal: decimal; discount: decimal; total: decimal; item_count: int };
type InvoiceError = "EMPTY_INVOICE" | "INVALID_QUANTITY" | "DUPLICATE_SKU" | "UNKNOWN_COUPON";

export function invoice_total(lines: Line[], coupon: string | null): Result<Invoice, InvoiceError> {
  if (lines.length === 0) return err("EMPTY_INVOICE");
  if (lines.some((l) => l.qty < 1)) return err("INVALID_QUANTITY");
  const seen = new Set<string>();
  for (const l of lines) {
    if (seen.has(l.sku)) return err("DUPLICATE_SKU");
    seen.add(l.sku);
  }
  const code = coupon ?? "";
  if (coupon !== null && code !== "SAVE10" && code !== "FLAT5") return err("UNKNOWN_COUPON");
  let subtotal = dec.fromInt(0);
  let items = 0;
  for (const l of lines) {
    subtotal = dec.add(subtotal, dec.mul(dec.fromInt(l.qty), l.unit_price));
    items += l.qty;
  }
  let discount = dec.fromInt(0);
  if (code === "SAVE10") {
    discount = dec.mul(subtotal, dec.lit("0.1"));
  } else if (code === "FLAT5") {
    discount = dec.cmp(subtotal, dec.lit("5")) < 0 ? subtotal : dec.lit("5");
  }
  return ok({ subtotal, discount, total: dec.sub(subtotal, discount), item_count: items });
}
