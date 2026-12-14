import { MAX } from "./limits.marmot.ts";
export type Item = { name: string; cents: int };
export type Priced = { label: string; total: int };
export function priced(item: Item, qty: int): Priced {
  const n = qty > MAX ? MAX : qty;
  return { label: item.name, total: item.cents * n };
}
