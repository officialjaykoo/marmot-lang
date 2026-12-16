// wktransfer's worker: doubles the array it gets in place and transfers it back.
export function onmessage(e: MessageEvent<Float64Array>, self: DedicatedWorkerGlobalScope<Float64Array>): void {
  const t = e.data;
  for (let i = 0; i < t.length; i++) {
    t[i] = t[i] * 2;
  }
  self.postMessage(t, [t.buffer]);
}
