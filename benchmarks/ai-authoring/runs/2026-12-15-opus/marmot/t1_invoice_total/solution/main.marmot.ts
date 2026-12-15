// marmot: TS syntax, no async/Promise/npm
// Intent: see intent.md. Tests: main.test.marmot.ts. Receipt of the last verified build: VERIFIED.md.

type Line = { sku: string; qty: int; unit_price: decimal };
type Invoice = { subtotal: decimal; discount: decimal; total: decimal; item_count: int };
type InvoiceError = "EMPTY_INVOICE" | "INVALID_QUANTITY" | "DUPLICATE_SKU" | "UNKNOWN_COUPON";

export function invoice_total(lines: Line[], coupon: string | null): Result<Invoice, InvoiceError> {
  if (lines.length === 0) {
    return err("EMPTY_INVOICE");
  }
  for (const line of lines) {
    if (line.qty < 1) {
      return err("INVALID_QUANTITY");
    }
  }
  const seen = new Set<string>();
  for (const line of lines) {
    if (seen.has(line.sku)) {
      return err("DUPLICATE_SKU");
    }
    seen.add(line.sku);
  }
  if (coupon !== null && coupon !== "SAVE10" && coupon !== "FLAT5") {
    return err("UNKNOWN_COUPON");
  }
  let subtotal = dec.lit("0");
  let itemCount: int = 0;
  for (const line of lines) {
    subtotal = dec.add(subtotal, dec.mul(dec.fromInt(line.qty), line.unit_price));
    itemCount = itemCount + line.qty;
  }
  const code: string = coupon ?? "";
  let discount = dec.lit("0");
  if (code === "SAVE10") {
    discount = dec.mul(subtotal, dec.lit("0.1"));
  } else if (code === "FLAT5") {
    const five = dec.lit("5.00");
    discount = dec.cmp(subtotal, five) < 0 ? subtotal : five;
  }
  return ok({ subtotal: subtotal, discount: discount, total: dec.sub(subtotal, discount), item_count: itemCount });
}
