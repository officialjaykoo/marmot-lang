// wkstream written with the worker API before batch 6 (`workers.start`), for A/B against the old build.
type Job = { chunk: int; lines: string[] };
type Stat = { chunk: int; count: int; hash: int; longest: string; sum: number };

const WORDS = ["alpha", "be", "gamma", "delta", "epsilon", "z", "omicron"];

function summarize(job: Job): Stat {
  let count = 0;
  let sum = 0;
  let hash = 0;
  let longest = "";
  for (const line of job.lines) {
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
  return { chunk: job.chunk, count, hash, longest, sum };
}

export function main(cli: Cli, fs: Fs, workers: Workers): Exit {
  const made = fs.createWriter("wkstream.in.txt");
  if (made.kind === "err") {
    return { code: 1, stdout: "", stderr: made.error };
  }
  const input = made.value;
  let seed = 7;
  for (let i = 0; i < 400000; i++) {
    seed = (seed * 48271) % 2147483647;
    input.writeLine(`user-${i},${seed % 100000},${WORDS[seed % 7] ?? ""}`);
  }
  const ended = input.finish();
  if (ended.kind === "err") {
    return { code: 1, stdout: "", stderr: ended.error };
  }
  const r = fs.lines("wkstream.in.txt");
  if (r.kind === "err") {
    return { code: 1, stdout: "", stderr: r.error };
  }
  const lines = r.value;
  const size = 10000;
  const ws: Worker<Job, Stat>[] = [];
  for (let k = 0; k < 4; k++) {
    ws.push(workers.start(summarize));
  }
  const chunks = intDiv(lines.length + size - 1, size);
  for (let c = 0; c < chunks; c++) {
    const w = ws[c % 4];
    if (w !== undefined) {
      workers.postMessage(w, { chunk: c, lines: lines.slice(c * size, (c + 1) * size) });
    }
  }
  const made2 = fs.createWriter("wkstream.out.jsonl");
  if (made2.kind === "err") {
    return { code: 1, stdout: "", stderr: made2.error };
  }
  const out = made2.value;
  let total = 0;
  let hash = 0;
  for (let c = 0; c < chunks; c++) {
    const w = ws[c % 4];
    if (w === undefined) {
      return { code: 1, stdout: "", stderr: "no worker\n" };
    }
    const e = workers.receive(w);
    if (e.kind === "err") {
      return { code: 1, stdout: "", stderr: `chunk ${c} lost\n` };
    }
    const s = e.value;
    out.writeLine(json.toString(json.encode(s)));
    total += s.sum;
    hash = (hash * 31 + s.hash) % 1000003;
  }
  const written = out.finish();
  const bytes = written.kind === "ok" ? written.value : -1;
  return { code: 0, stdout: `chunks ${chunks} lines ${lines.length} total ${total} hash ${hash} bytes ${bytes}\n`, stderr: "" };
}
