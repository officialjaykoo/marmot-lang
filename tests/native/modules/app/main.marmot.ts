import { Item, priced } from "./shop/price.marmot.ts";
import { MAX } from "./shop/limits.marmot.ts";
type Item2 = { label: string };
export function main(cli: Cli, fs: Fs): Exit {
  const item: Item = { name: unwrapOr(cli.args[0], "pen"), cents: 120 };
  const p = priced(item, 3);
  const tag: Item2 = { label: p.label };
  return { code: 0, stdout: `${tag.label} ${p.total} max=${MAX}\n`, stderr: "" };
}
