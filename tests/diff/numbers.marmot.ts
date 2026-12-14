function avg(xs: number[]): number {
  let s = 0;
  for (const x of xs) s += x;
  return s / xs.length;
}
function mid(xs: number[]): number {
  const m = Math.floor(xs.length / 2);
  return xs[m] ?? -1;
}
export function main(cli: Cli): Exit {
  const xs = [1, 2.5, 4];
  const n = 7;
  const total = xs.reduce((a, b) => a + b, 0);
  const lens = ["a", "bb", "ccc"].map((w) => w.length);
  const big = Math.max(n, 2.5);
  let out = `${avg(xs)} ${n / 2} ${total} ${avg(lens)} ${big} ${mid(xs)} ${(0.1 + 0.2).toFixed(2)} ${n.toFixed(1)}\n`;
  for (let i = 0; i < 2.5; i++) out += `${i},`;
  out += "abcdef".slice(1.7, 3.9) + "\n";
  return { code: 0, stdout: out, stderr: "" };
}
