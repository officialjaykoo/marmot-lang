import Decimal from "decimal.js";

export function convertToKrw(args: {
  amount: string;
  currency: "KRW" | "USD";
  rate: string;
}): string {
  const amt = new Decimal(args.amount);
  if (args.currency === "USD") {
    return amt.times(new Decimal(args.rate)).toFixed(2);
  }
  return amt.toFixed(2);
}
