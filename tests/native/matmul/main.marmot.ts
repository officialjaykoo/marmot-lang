// simd.matmul (bit-exact with the TS triple loop) and simd.matmulFast (the gemm crate: close,
// not bit-identical). Both on row-major typed arrays. The tests/diff/matmul program checks
// the exact one against Node; here the fast one is compared with it to a tolerance.
function fill(n: number, seed: number): Float64Array {
  const t = new Float64Array(n);
  let x = seed;
  for (let i = 0; i < n; i++) {
    x = (x * 1103515245 + 12345) % 2147483648;
    t[i] = (x % 2001) / 1000 - 1;
  }
  return t;
}

export function main(cli: Cli): Exit {
  const lines: string[] = [];
  const a = Float64Array.from([1, 2, 3, 4, 5, 6]);
  const b = Float64Array.from([7, 8, 9, 10, 11, 12]);
  lines.push(`2x3 * 3x2 = ${simd.matmul(a, b, 2, 3, 2).join()}`);
  lines.push(`fast      = ${simd.matmulFast(a, b, 2, 3, 2).join()}`);
  const sizes = [3, 8, 33, 100];
  for (let q = 0; q < sizes.length; q++) {
    const n = sizes[q] ?? 0;
    const x = fill(n * n, n);
    const y = fill(n * n, n + 1);
    const e = simd.matmul(x, y, n, n, n);
    const f = simd.matmulFast(x, y, n, n, n);
    let worst = 0;
    for (let i = 0; i < e.length; i++) worst = Math.max(worst, Math.abs(e[i] - f[i]));
    lines.push(`${n}x${n}: fast within 1e-9 of exact: ${worst < 1e-9}`);
  }
  const x32 = Float32Array.from(fill(12, 5));
  const y32 = Float32Array.from(fill(12, 6));
  const e32 = simd.matmul(x32, y32, 3, 4, 3);
  const f32 = simd.matmulFast(x32, y32, 3, 4, 3);
  let worst32 = 0;
  for (let i = 0; i < e32.length; i++) worst32 = Math.max(worst32, Math.abs(e32[i] - f32[i]));
  lines.push(`f32 fast within 1e-5 of exact: ${worst32 < 0.00001}, ${f32.length} elements`);
  lines.push(`empty ${simd.matmul(new Float64Array(0), new Float64Array(0), 0, 0, 0).length} ${simd.matmulFast(new Float64Array(0), new Float64Array(0), 0, 0, 0).length}`);
  if (cli.args.length > 0) {
    // sizes that do not match the lengths stop the program (RangeError)
    lines.push(`${simd.matmul(a, b, 2, 2, 2).length}`);
  }
  return { code: 0, stdout: `${lines.join("\n")}\n`, stderr: "" };
}
