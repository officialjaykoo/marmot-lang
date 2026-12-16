// Arrays of small records (the Go `[]struct` case): build with push, read fields in loops, map to
// new records, filter, sort. Each stage prints "rec <name> <checksum> <ms>".
type P = { id: int; x: float; y: float; w: int };

export function main(cli: Cli, clock: Clock): Exit {
  const out: string[] = [];
  const n = 1000000;
  let t = clock.nowMs();
  const ps: P[] = [];
  for (let i = 0; i < n; i++) ps.push({ id: i, x: (i % 1000) * 0.5, y: (i % 777) * 0.25, w: (i * 7919) % 1009 });
  out.push(`rec build ${ps.length} ${clock.nowMs() - t}`);
  t = clock.nowMs();
  let s = 0;
  for (let r = 0; r < 5; r++) for (const p of ps) s += p.x * p.y + p.w;
  out.push(`rec forOf ${s} ${clock.nowMs() - t}`);
  t = clock.nowMs();
  let h = 0;
  for (let r = 0; r < 5; r++) for (let i = 0; i < ps.length; i++) h += ps[i].w;
  out.push(`rec indexed ${h} ${clock.nowMs() - t}`);
  t = clock.nowMs();
  const moved = ps.map((p) => ({ id: p.id, x: p.x + 1, y: p.y - 1, w: p.w }));
  let m = 0;
  for (const p of moved) m += p.x - p.y;
  out.push(`rec map ${m} ${clock.nowMs() - t}`);
  t = clock.nowMs();
  const big = ps.filter((p) => p.w > 500);
  out.push(`rec filter ${big.length} ${clock.nowMs() - t}`);
  t = clock.nowMs();
  const sorted = ps.toSorted((a, b) => (a.w !== b.w ? a.w - b.w : a.id - b.id));
  out.push(`rec sort ${sorted[0]?.id ?? -1} ${sorted[n - 1]?.id ?? -1} ${clock.nowMs() - t}`);
  return { code: 0, stdout: out.join("\n") + "\n", stderr: "" };
}
