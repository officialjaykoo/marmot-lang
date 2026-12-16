// Write then read 100k records as JSONL (one record per line) with whole-file calls. First argument `write` or `read` runs one phase.
// Fields are in name order: that is the order json.encode writes them, so Node writes the same bytes.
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
  const phase = cli.args[0] ?? "all";
  const path = "iolines.out.jsonl";
  let head = "";
  if (phase !== "read") {
    const lines = make(100000).map((r) => json.toString(json.encode(r)));
    const text = lines.join("\n") + "\n";
    const w = fs.writeString(path, text);
    if (w.kind === "err") {
      return { code: 1, stdout: "", stderr: w.error };
    }
    head = `${text.length} ${text.slice(0, 100)}`;
  }
  let sum = 0;
  let names = 0;
  let active = 0;
  let count = 0;
  if (phase !== "write") {
    const r = fs.readToString(path);
    if (r.kind === "err") {
      return { code: 1, stdout: "", stderr: r.error };
    }
    for (const line of r.value.split("\n")) {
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
  }
  return { code: 0, stdout: `${head}\ncount ${count} sum ${sum} names ${names} active ${active}\n`, stderr: "" };
}
