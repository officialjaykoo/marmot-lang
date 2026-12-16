// wkping's worker: answers n + 1.
export function onmessage(e: MessageEvent<int>, self: DedicatedWorkerGlobalScope<int>): void {
  self.postMessage(e.data + 1);
}
