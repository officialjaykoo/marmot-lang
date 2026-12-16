// simd.matmul must give, bit for bit, what the plain triple loop gives (the driver defines
// `simd.matmul` in Node as that loop). Odd sizes hit every edge of the blocked kernel.
function fill(n: number, seed: number): Float64Array {
  const t = new Float64Array(n);
  let x = seed;
  for (let i = 0; i < n; i++) {
    x = (x * 1103515245 + 12345) % 2147483648;
    t[i] = (x % 2001) / 1000 - 1;
  }
  return t;
}

// the loop simd.matmul is defined as
function loopProduct(a: Float64Array, b: Float64Array, m: number, k: number, n: number): Float64Array {
  const c = new Float64Array(m * n);
  for (let i = 0; i < m; i++) {
    for (let j = 0; j < n; j++) {
      let s = 0;
      for (let p = 0; p < k; p++) s += (a[i * k + p] ?? 0) * (b[p * n + j] ?? 0);
      c[i * n + j] = s;
    }
  }
  return c;
}

function checksum(t: number[]): string {
  let s = 0;
  let h = 0;
  for (let i = 0; i < t.length; i++) {
    s += t[i];
    h = (h * 31 + Math.round(t[i] * 1e6)) % 1000000007;
  }
  return `${t.length} ${s} ${h} ${t.join().slice(0, 40)}`;
}

export function main(cli: Cli): Exit {
  const lines: string[] = [];
  const ms = [1, 3, 4, 5, 7, 8, 37, 64, 3];
  const ks = [1, 5, 8, 9, 3, 16, 41, 64, 0];
  const ns = [1, 2, 8, 13, 17, 9, 29, 64, 4];
  for (let q = 0; q < ms.length; q++) {
    const m = ms[q] ?? 0;
    const k = ks[q] ?? 0;
    const n = ns[q] ?? 0;
    const a = fill(m * k, m * 7 + k);
    const b = fill(k * n, n * 11 + k);
    const c = simd.matmul(a, b, m, k, n);
    lines.push(`f64 ${m}x${k}x${n} ${checksum([...c])}`);
    lines.push(`  same bits as the loop: ${loopProduct(a, b, m, k, n).join() === c.join()}`);
  }
  // Float32Array: products and sums in doubles, one rounding on store
  const a32 = Float32Array.from(fill(6 * 5, 3));
  const b32 = Float32Array.from(fill(5 * 7, 4));
  lines.push(`f32 ${checksum([...simd.matmul(a32, b32, 6, 5, 7)])}`);
  // special values flow through as in the loop
  const sa = Float64Array.from([1, NaN, -0, Infinity]);
  const sb = Float64Array.from([2, 3, 0, -1]);
  lines.push(`special ${simd.matmul(sa, sb, 2, 2, 2).join()}`);
  const z = simd.matmul(Float64Array.from([-0]), Float64Array.from([1]), 1, 1, 1);
  lines.push(`sum starts at +0: ${1 / z[0] === Infinity}`);
  return { code: 0, stdout: `${lines.join("\n")}\n`, stderr: "" };
}
