import Decimal from "decimal.js";

const D = Decimal.clone({ precision: 100 });

class DomainError extends Error {
  readonly code: string;
  constructor(code: string, message: string) {
    super(message);
    this.code = code;
  }
}

type Line = { sku: string; qty: number; unit_price: string };

export async function invoice_total(args: {
  lines: Line[];
  coupon: string | null;
}): Promise<{ subtotal: string; discount: string; total: string; item_count: number }> {
  const { lines, coupon } = args;

  if (lines.length === 0) {
    throw new DomainError("EMPTY_INVOICE", "invoice has no lines");
  }
  if (lines.some((l) => l.qty < 1)) {
    throw new DomainError("INVALID_QUANTITY", "quantity must be at least 1");
  }
  const seen = new Set<string>();
  for (const l of lines) {
    if (seen.has(l.sku)) {
      throw new DomainError("DUPLICATE_SKU", `duplicate sku ${l.sku}`);
    }
    seen.add(l.sku);
  }
  if (coupon !== null && coupon !== "SAVE10" && coupon !== "FLAT5") {
    throw new DomainError("UNKNOWN_COUPON", `unknown coupon ${coupon}`);
  }

  let subtotal = new D(0);
  let itemCount = 0;
  for (const l of lines) {
    subtotal = subtotal.plus(new D(l.unit_price).times(l.qty));
    itemCount += l.qty;
  }

  let discount = new D(0);
  if (coupon === "SAVE10") {
    discount = subtotal.times("0.1");
  } else if (coupon === "FLAT5") {
    const five = new D("5.00");
    discount = subtotal.lessThan(five) ? subtotal : five;
  }

  const total = subtotal.minus(discount);
  return {
    subtotal: subtotal.toFixed(),
    discount: discount.toFixed(),
    total: total.toFixed(),
    item_count: itemCount,
  };
}
