class TooBig extends Error {}

// an uncaught exception ends the worker too; the parent gets "Uncaught TooBig: …"
export function onmessage(e: MessageEvent<string>, self: DedicatedWorkerGlobalScope<string>): void {
  if (e.data.length > 3) {
    throw new TooBig(`too long: ${e.data}`);
  }
  self.postMessage(e.data.toUpperCase());
}
