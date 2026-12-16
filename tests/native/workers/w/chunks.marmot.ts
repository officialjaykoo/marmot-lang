// Streaming: any number of messages per message received; "stop" closes the worker.
export function onmessage(e: MessageEvent<string[]>, self: DedicatedWorkerGlobalScope<string>): void {
  for (const line of e.data) {
    if (line === "stop") {
      self.close();
      return;
    }
    if (line !== "") {
      self.postMessage(`${line.length}:${line}`);
    }
  }
}
