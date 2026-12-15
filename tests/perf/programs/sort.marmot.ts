// Array sort + map/filter/reduce over 300k numbers.
export function main(cli: Cli): Exit {
  const xs: number[] = [];
  let seed = 11;
  for (let i = 0; i < 300000; i++) {
    seed = (seed * 48271) % 2147483647;
    xs.push(seed % 100000);
  }
  const sorted = xs.toSorted((a, b) => a - b);
  const doubled = sorted.map((x) => x * 2);
  const big = doubled.filter((x) => x > 100000);
  const total = big.reduce((a, x) => (a + x) % 1000000007, 0);
  const out = `first ${sorted[0]} ${sorted[1]}\nlast ${sorted[sorted.length - 1]}\nbig ${big.length}\ntotal ${total}\n`;
  return { code: 0, stdout: out, stderr: "" };
}
