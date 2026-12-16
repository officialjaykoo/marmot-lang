// toSorted((a, b) => a - b) and (a, b) => b - a: plain numbers, duplicates, -0, NaN, infinities
function show(x: number): string {
  return x === 0 && 1 / x < 0 ? "-0" : `${x}`;
}

export function main(cli: Cli): Exit {
  const nz = (0.5 - 0.5) * -1;
  const cases: number[][] = [
    [],
    [1],
    [3, 1, 2, 3, -1, 0, 2.5, -2.5, 1e300, -1e300],
    [5, 5, 5, 1, 1],
    [0, nz, 0, nz, 1, -1],
    [nz, 0],
    [3, NaN, 1, 2],
    [Infinity, 1, -Infinity, Infinity, 0, -Infinity],
    [1e308, -1e308, 4, 5e-324, -5e-324, 0],
  ];
  let out = "";
  for (const xs of cases) {
    const up = xs.toSorted((a, b) => a - b);
    const down = xs.toSorted((a, b) => b - a);
    const other = xs.toSorted((p, q) => q - p + 0);
    out += `${xs.length}: ${up.map((x) => show(x)).join(",")} | ${down.map((x) => show(x)).join(",")} | ${other.length}\n`;
  }
  let seed = 3;
  const big: number[] = [];
  for (let i = 0; i < 2000; i++) {
    seed = (seed * 48271) % 2147483647;
    big.push((seed % 1000) - 500);
  }
  const s = big.toSorted((a, b) => a - b);
  const d = big.toSorted((a, b) => b - a);
  out += `${s[0]} ${s[1999]} ${d[0]} ${d[1999]} ${s[1000]} ${big[0]}\n`;
  return { code: 0, stdout: out, stderr: "" };
}
