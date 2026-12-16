export function onmessage(e: MessageEvent<int>, self: DedicatedWorkerGlobalScope<int>): void {
  self.postMessage(e.data * e.data);
}
