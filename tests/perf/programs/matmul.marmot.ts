// 512x512 times 512x512 doubles, three times (a, b and a·b): simd.matmul, bit for bit what the
// triple loop gives. Node runs the loop (tests/diff/driver.mjs), Go runs the same loop.
function fill(n: number, seed: number): Float64Array {
  const t = new Float64Array(n);
  let x = seed;
  for (let i = 0; i < n; i++) {
    x = (x * 16807) % 2147483647;
    t[i] = (x % 2001) / 1000 - 1;
  }
  return t;
}

export function main(cli: Cli): Exit {
  const n = 512;
  const a = fill(n * n, 1);
  const b = fill(n * n, 2);
  let c = simd.matmul(a, b, n, n, n);
  for (let round = 1; round < 3; round++) {
    c = simd.scale(simd.matmul(c, b, n, n, n), 0.001953125); // 1/512, exact
  }
  let sum = 0;
  for (let i = 0; i < c.length; i++) sum += c[i];
  const out = `sum ${sum.toFixed(9)}\nfirst ${c[0].toFixed(12)}\nlast ${c[c.length - 1].toFixed(12)}\n`;
  return { code: 0, stdout: out, stderr: "" };
}
