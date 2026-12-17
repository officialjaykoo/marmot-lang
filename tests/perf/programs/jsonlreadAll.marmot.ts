// Write 100k records as JSONL with json.toWriter, then read the whole file with readToString and split it (the way before fs.jsonLines).// Fields are in name order: that is the order json.encode writes them, so Node writes the same bytes.
type Meta = { rank: number; ratio: number };
type Rec = { active: boolean; id: number; meta: Meta; name: string; score: number; tags: string[] };

function make(n: number): Rec[] {
  const out: Rec[] = [];
  let seed = 7;
  for (let i = 0; i < n; i++) {
    seed = (seed * 48271) % 2147483647;
    const q = seed % 100000;
    const name = i % 97 === 0 ? `user "${i}" é` : `user-${i}-${q}`;
    out.push({
      active: q % 3 === 0,
      id: i,
      meta: { rank: q % 1000, ratio: (q % 977) / 1000 },
      name,
      score: q / 100,
      tags: [`t${q % 10}`, `g${q % 7}`],
    });
  }
  return out;
}

export function main(cli: Cli, fs: Fs): Exit {
  const path = "jsonlreadAll.out.jsonl";
  const w = fs.createWriter(path);
  if (w.kind === "err") {
    return { code: 1, stdout: "", stderr: w.error };
  }
  for (const r of make(100000)) {
    json.toWriter(w.value, r);
    w.value.writeStr("\n");
  }
  const e = w.value.finish();
  if (e.kind === "err") {
    return { code: 1, stdout: "", stderr: e.error };
  }
  const rd = fs.readToString(path);
  if (rd.kind === "err") {
    return { code: 1, stdout: "", stderr: rd.error };
  }
  let sum = 0;
  let names = 0;
  let active = 0;
  let count = 0;
  for (const line of rd.value.split("\n")) {
    if (line === "") {
      continue;
    }
    const d = json.decode<Rec>(line);
    if (d.kind === "err") {
      return { code: 1, stdout: "", stderr: d.error };
    }
    const x = d.value;
    sum += Math.round(x.score * 100) + x.meta.rank + x.tags.length;
    names += x.name.length;
    if (x.active) {
      active += 1;
    }
    count += 1;
  }
  return { code: 0, stdout: `count ${count} sum ${sum} names ${names} active ${active}\n`, stderr: "" };
}
