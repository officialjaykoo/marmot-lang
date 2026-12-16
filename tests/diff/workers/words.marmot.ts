// Streaming: one message in, any number out; "stop" closes the worker (queued messages are dropped).
export function onmessage(e: MessageEvent<string>, self: DedicatedWorkerGlobalScope<string>): void {
  if (e.data === "stop") {
    self.postMessage("closing");
    self.close();
    return;
  }
  for (const w of e.data.split(" ")) {
    if (w !== "") {
      self.postMessage(`${w.length}:${w}`);
    }
  }
}
