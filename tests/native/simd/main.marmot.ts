// simd: whole-typed-array arithmetic (marmot functions, not TS). Results are what the
// element-by-element TS loop gives; sums add in four fixed lanes (docs/builtins/simd.md).
function show(t: Float64Array): string {
  return t.join(",");
}

export function main(cli: Cli): Exit {
  const a = Float64Array.from([1, 2, 3, 4, 5]);
  const b = Float64Array.from([0.5, -1, 2, 8, 0]);
  const i = new Int32Array([2147483647, -2, 7]);
  const j = new Int32Array([1, -2147483647, 3]);
  const u = new Uint8Array([200, 100, 3]);
  const v = new Uint8Array([100, 200, 5]);
  const empty = new Float64Array(0);
  const lines = [
    `add ${show(simd.add(a, b))}`,
    `sub ${show(simd.sub(a, b))}`,
    `mul ${show(simd.mul(a, b))}`,
    `div ${show(simd.div(a, b))}`,
    `min ${show(simd.minimum(a, b))} max ${show(simd.maximum(a, b))}`,
    `scale ${show(simd.scale(a, 0.5))}`,
    `dot ${simd.dot(a, b)} sum ${simd.sum(a)} empty ${simd.sum(empty)}`,
    `minOf ${simd.amin(b)} maxOf ${simd.amax(b)} ${simd.amin(empty)} ${simd.amax(empty)}`,
    `i32 ${simd.add(i, j).join()} ${simd.sub(i, j).join()} ${simd.mul(i, j).join()} ${simd.sum(i)}`,
    `u8 ${simd.add(u, v).join()} ${simd.mul(u, v).join()} ${simd.scale(u, 2).join()}`,
    `sumFast ${simd.sumFast(Float64Array.from([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]))} ${simd.sumFast(empty)} ${simd.sumFast(i)}`,
    `a ${show(a)}`,
  ];
  return { code: 0, stdout: `${lines.join("\n")}\n`, stderr: "" };
}
