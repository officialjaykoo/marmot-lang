import Decimal from "decimal.js";

const COST_PER_TOKEN = new Decimal("0.0001");

export function calculateTokenCost(args: { total_tokens: number }): string {
  return new Decimal(args.total_tokens).times(COST_PER_TOKEN).toFixed(4);
}
