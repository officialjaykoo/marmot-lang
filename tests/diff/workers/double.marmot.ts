// A worker owns the event it gets: the received array is changed in place and transferred back.
export function onmessage(e: MessageEvent<Float64Array>, self: DedicatedWorkerGlobalScope<Float64Array>): void {
  const t = e.data;
  for (let i = 0; i < t.length; i++) {
    t[i] = t[i] * 2;
  }
  self.postMessage(t, [t.buffer]);
}
