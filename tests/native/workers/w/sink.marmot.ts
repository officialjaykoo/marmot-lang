// sends nothing back (no `self`)
export function onmessage(e: MessageEvent<int>, log: Log): void {
  log.info(`sink got ${e.data}`);
}
