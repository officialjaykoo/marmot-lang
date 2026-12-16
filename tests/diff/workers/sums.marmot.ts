// Typed arrays both ways: a sum, then a new array transferred back.
export function onmessage(e: MessageEvent<Float64Array>, self: DedicatedWorkerGlobalScope<Float64Array>): void {
  const xs = e.data;
  const out = new Float64Array(xs.length + 1);
  let s = 0;
  for (let i = 0; i < xs.length; i++) {
    out[i] = xs[i] * 2;
    s += xs[i];
  }
  out[xs.length] = s;
  self.postMessage(out, [out.buffer]);
}
