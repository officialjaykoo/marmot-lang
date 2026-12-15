import Decimal from "decimal.js";

export class DomainError extends Error {
  readonly code: string;

  constructor(code: string, message: string) {
    super(message);
    this.name = "DomainError";
    this.code = code;
  }
}

export async function invoice_total(args: {
  lines: { sku: string; qty: number; unit_price: string }[];
  coupon: string | null;
}): Promise<{ subtotal: string; discount: string; total: string; item_count: number }> {
  const { lines, coupon } = args;
  if (lines.length === 0) {
    throw new DomainError("EMPTY_INVOICE", "Invoice has no lines");
  }
  if (lines.some((l) => l.qty < 1)) {
    throw new DomainError("INVALID_QUANTITY", "Quantity must be at least 1");
  }
  if (new Set(lines.map((l) => l.sku)).size !== lines.length) {
    throw new DomainError("DUPLICATE_SKU", "A sku appears twice");
  }
  if (coupon !== null && coupon !== "SAVE10" && coupon !== "FLAT5") {
    throw new DomainError("UNKNOWN_COUPON", "Unknown coupon");
  }
  const subtotal = lines.reduce(
    (sum, l) => sum.plus(new Decimal(l.unit_price).times(l.qty)),
    new Decimal(0),
  );
  let discount = new Decimal(0);
  if (coupon === "SAVE10") {
    discount = subtotal.times("0.1");
  } else if (coupon === "FLAT5") {
    discount = Decimal.min(subtotal, new Decimal(5));
  }
  return {
    subtotal: subtotal.toString(),
    discount: discount.toString(),
    total: subtotal.minus(discount).toString(),
    item_count: lines.reduce((n, l) => n + l.qty, 0),
  };
}
