// Streaming through workers: 400k lines written with a BufWriter, read back with fs.lines, sent
// in chunks of 10k lines to 4 workers (round robin); each worker parses its lines and sends a
// summary; the parent writes one JSON line per chunk, in order, with a BufWriter.
type Stat = { chunk: int; count: int; hash: int; longest: string; sum: number };

const WORDS = ["alpha", "be", "gamma", "delta", "epsilon", "z", "omicron"];

export function main(cli: Cli, fs: Fs): Exit {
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
  const workers: Worker<{ chunk: int; lines: string[] }, Stat>[] = [];
  for (let k = 0; k < 4; k++) {
    workers.push(new Worker(new URL("./w/summarize.marmot.ts", import.meta.url), { type: "module" }));
  }
  const chunks = intDiv(lines.length + size - 1, size);
  for (let c = 0; c < chunks; c++) {
    const w = workers[c % 4];
    if (w !== undefined) {
      w.postMessage({ chunk: c, lines: lines.slice(c * size, (c + 1) * size) });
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
    const e = workers[c % 4]?.receive();
    if (e === undefined || e.type === "error") {
      return { code: 1, stdout: "", stderr: `chunk ${c} lost\n` };
    }
    const s = e.data;
    out.writeLine(json.toString(json.encode(s)));
    total += s.sum;
    hash = (hash * 31 + s.hash) % 1000003;
  }
  const written = out.finish();
  const bytes = written.kind === "ok" ? written.value : -1;
  return { code: 0, stdout: `chunks ${chunks} lines ${lines.length} total ${total} hash ${hash} bytes ${bytes}\n`, stderr: "" };
}
