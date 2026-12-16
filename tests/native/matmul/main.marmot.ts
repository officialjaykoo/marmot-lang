// simd.matmul (bit-exact with the TS triple loop) on row-major typed arrays. The tests/diff/matmul
// program checks it against Node. `simd.matmulFast` (the gemm crate) is in the `tensor` package,
// whose tests compare it with this one.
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
  const sizes = [3, 8, 33];
  for (let q = 0; q < sizes.length; q++) {
    const n = sizes[q] ?? 0;
    const e = simd.matmul(fill(n * n, n), fill(n * n, n + 1), n, n, n);
    lines.push(`${n}x${n}: ${e.length} elements, first ${e[0]}`);
  }
  const e32 = simd.matmul(Float32Array.from(fill(12, 5)), Float32Array.from(fill(12, 6)), 3, 4, 3);
  lines.push(`f32 ${e32.length} elements`);
  lines.push(`empty ${simd.matmul(new Float64Array(0), new Float64Array(0), 0, 0, 0).length}`);
  if (cli.args.length > 0) {
    // sizes that do not match the lengths stop the program (RangeError)
    lines.push(`${simd.matmul(a, b, 2, 2, 2).length}`);
  }
  return { code: 0, stdout: `${lines.join("\n")}\n`, stderr: "" };
}
