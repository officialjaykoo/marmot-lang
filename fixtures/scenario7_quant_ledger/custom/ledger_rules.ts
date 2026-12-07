export function toSignedQty(args: { side: string; quantity: string }): string {
  const q = BigInt(args.quantity);
  return args.side === "SELL" ? (-q).toString() : q.toString();
}

export function makeAccountSymbolKey(args: { account: string; symbol: string }): string {
  return `${args.account}:${args.symbol}`;
}
