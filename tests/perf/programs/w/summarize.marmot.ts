// wkstream's worker: parses a chunk of lines `name,value,word` and sends back its summary.
type Job = { chunk: int; lines: string[] };
type Stat = { chunk: int; count: int; hash: int; longest: string; sum: number };

export function onmessage(e: MessageEvent<Job>, self: DedicatedWorkerGlobalScope<Stat>): void {
  let count = 0;
  let sum = 0;
  let hash = 0;
  let longest = "";
  for (const line of e.data.lines) {
    const parts = line.split(",");
    const name = parts[0] ?? "";
    const word = parts[2] ?? "";
    sum += Number(parts[1] ?? "0");
    for (let i = 0; i < name.length; i++) {
      hash = (hash * 31 + (name.codePointAt(i) ?? 0)) % 1000003;
    }
    if (word.length > longest.length) {
      longest = word;
    }
    count += 1;
  }
  self.postMessage({ chunk: e.data.chunk, count, hash, longest, sum });
}
