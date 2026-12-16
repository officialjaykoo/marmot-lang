// One reply per message: the classic request/response worker.
import { Job, Done } from "./types.marmot.ts";

export function onmessage(e: MessageEvent<Job>, self: DedicatedWorkerGlobalScope<Done>): void {
  const job = e.data;
  let sum = 0;
  for (const n of job.nums) {
    sum += n * n;
  }
  const tags = new Map<string, int>();
  tags.set(job.id, job.nums.length);
  self.postMessage({ id: job.id, sum, total: dec.mul(job.scale, dec.fromInt(sum)), tags });
}
