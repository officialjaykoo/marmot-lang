// a worker's capabilities are passed to new Worker after the options
export function onmessage(e: MessageEvent<string>, self: DedicatedWorkerGlobalScope<string>, log: Log): void {
  log.info(`worker got ${e.data}`);
  self.postMessage(e.data.toUpperCase());
}
