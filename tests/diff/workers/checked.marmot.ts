// An uncaught exception ends the worker; the parent gets an ErrorEvent "Uncaught Error: …".
export function onmessage(e: MessageEvent<int>, self: DedicatedWorkerGlobalScope<int>): void {
  if (e.data < 0) {
    throw new Error(`negative: ${e.data}`);
  }
  self.postMessage(e.data * 2);
}
