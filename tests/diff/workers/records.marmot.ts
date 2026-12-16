// Structured clone: the worker gets its own copy of every part of the message.
type Job = { id: int; name: string; tags: string[]; scores: Map<string, int>; seen: Set<int>; note?: string };

export function onmessage(e: MessageEvent<Job>, self: DedicatedWorkerGlobalScope<Job>): void {
  const j = e.data;
  const tags = [...j.tags];
  tags.push(`w${j.id}`);
  const scores = new Map(j.scores);
  scores.set("worker", j.id * 10);
  const seen = new Set(j.seen);
  seen.add(j.id);
  self.postMessage({ id: j.id + 1, name: j.name.toUpperCase(), tags, scores, seen, note: j.note ?? "none" });
}
