// crashes on 0 (division by zero): the parent gets an ErrorEvent and the worker ends
export function onmessage(e: MessageEvent<int>, self: DedicatedWorkerGlobalScope<int>): void {
  self.postMessage(intDiv(100, e.data));
}
