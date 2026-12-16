// Typed arrays move both ways: the sum, then the array itself (transferred back, no copy).
export function onmessage(e: MessageEvent<Float64Array>, self: DedicatedWorkerGlobalScope<Float64Array>): void {
  const xs = e.data;
  let s = 0;
  for (let i = 0; i < xs.length; i++) {
    s += xs[i];
  }
  const out = new Float64Array(xs.length + 1);
  out.set(xs, 0);
  out[xs.length] = s;
  self.postMessage(out, [out.buffer]);
}
