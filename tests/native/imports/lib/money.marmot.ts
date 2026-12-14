export type Money = { units: int; scale: int };
export const ZERO: Money = { units: 0, scale: 2 };
export function plus(a: Money, b: Money): Money {
  return { units: a.units + b.units, scale: a.scale };
}
