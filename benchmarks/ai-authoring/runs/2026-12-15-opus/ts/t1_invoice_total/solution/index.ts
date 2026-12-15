import Decimal from "decimal.js";

export interface InvoiceLine {
  sku: string;
  qty: number;
  unit_price: string;
}

export interface InvoiceArgs {
  lines: InvoiceLine[];
  coupon: string | null;
}

export interface InvoiceResult {
  subtotal: string;
  discount: string;
  total: string;
  item_count: number;
}

class DomainError extends Error {
  code: string;
  constructor(code: string, message: string) {
    super(message);
    this.code = code;
    this.name = "DomainError";
  }
}

export function invoice_total(args: InvoiceArgs): InvoiceResult {
  const { lines } = args;
  const coupon = args.coupon ?? null;

  if (lines.length === 0) {
    throw new DomainError("EMPTY_INVOICE", "Invoice has no lines");
  }
  for (const line of lines) {
    if (line.qty < 1) {
      throw new DomainError("INVALID_QUANTITY", `Quantity for ${line.sku} must be at least 1`);
    }
  }
  const seen = new Set<string>();
  for (const line of lines) {
    if (seen.has(line.sku)) {
      throw new DomainError("DUPLICATE_SKU", `SKU ${line.sku} appears more than once`);
    }
    seen.add(line.sku);
  }
  if (coupon !== null && coupon !== "SAVE10" && coupon !== "FLAT5") {
    throw new DomainError("UNKNOWN_COUPON", `Unknown coupon ${coupon}`);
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
    discount = Decimal.min(new Decimal(5), subtotal);
  }
  const total = subtotal.minus(discount);

  return {
    subtotal: subtotal.toFixed(),
    discount: discount.toFixed(),
    total: total.toFixed(),
    item_count: itemCount,
  };
}
