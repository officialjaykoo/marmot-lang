// Write 300k records as JSONL by stringifying first: `json.toString(json.encode(r))` and `writeLine`.
// Fields are in name order: that is the order json.encode writes them.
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
  const path = "jsonlwriteStr.out.jsonl";
  const w = fs.createWriter(path);
  if (w.kind === "err") {
    return { code: 1, stdout: "", stderr: w.error };
  }
  const out = w.value;
  let bytes = 0;
  for (const r of make(300000)) {
    bytes += out.writeLine(json.toString(json.encode(r)));
  }
  const e = out.finish();
  if (e.kind === "err") {
    return { code: 1, stdout: "", stderr: e.error };
  }
  return { code: 0, stdout: `${bytes} ${e.value}\n`, stderr: "" };
}
