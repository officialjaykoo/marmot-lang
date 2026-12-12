import Decimal from "decimal.js";

export class DomainError extends Error {
  readonly code: string;

  constructor(code: string, message: string) {
    super(message);
    this.name = "DomainError";
    this.code = code;
  }
}

const COUPONS: readonly string[] = ["SAVE10", "FLAT5"];

export async function invoice_total(args: {
  lines: { sku: string; qty: number; unit_price: string }[];
  coupon: string | null;
}): Promise<{ subtotal: string; discount: string; total: string; item_count: number }> {
  const { lines, coupon } = args;
  if (lines.length === 0) {
    throw new DomainError("EMPTY_INVOICE", "Invoice has no lines");
  }
  if (lines.some((line) => line.qty < 1)) {
    throw new DomainError("INVALID_QUANTITY", "Quantity must be at least 1");
  }
  const skus = new Set<string>();
  for (const line of lines) {
    if (skus.has(line.sku)) {
      throw new DomainError("DUPLICATE_SKU", `Duplicate sku: ${line.sku}`);
    }
    skus.add(line.sku);
  }
  if (coupon !== null && !COUPONS.includes(coupon)) {
    throw new DomainError("UNKNOWN_COUPON", `Unknown coupon: ${coupon}`);
  }

  let subtotal = new Decimal(0);
  let itemCount = 0;
  for (const line of lines) {
    subtotal = subtotal.plus(new Decimal(line.unit_price).times(line.qty));
    itemCount += line.qty;
  }

  let discount = new Decimal(0);
  if (coupon === "SAVE10") {
    discount = subtotal.times("0.1");
  } else if (coupon === "FLAT5") {
    discount = Decimal.min(subtotal, new Decimal(5));
  }
  const total = subtotal.minus(discount);

  return {
    subtotal: subtotal.toFixed(),
    discount: discount.toFixed(),
    total: total.toFixed(),
    item_count: itemCount,
  };
}
