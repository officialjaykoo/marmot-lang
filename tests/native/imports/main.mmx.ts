import { Money, ZERO, plus } from "./lib/money.mmx.ts";

export function main(): int {
  let sum: Money = ZERO;
  for (let i = 1; i < 11; i++) {
    sum = plus(sum, { units: i * 125, scale: 2 });
  }
  return sum.units;
}
