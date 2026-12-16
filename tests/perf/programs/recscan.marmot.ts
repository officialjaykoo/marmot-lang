// Reading fields of 1M records of numbers: by index and with for...of, on the array as built (inline in marmot) and on a copy made by map (record values).
type P = { id: int; x: float; y: float; w: int };
export function main(cli: Cli, clock: Clock): Exit {
  const out: string[] = [];
  const n = 1000000;
  const ps: P[] = [];
  for (let i = 0; i < n; i++) ps.push({ id: i, x: (i % 1000) * 0.5, y: (i % 777) * 0.25, w: (i * 7919) % 1009 });
  let t = clock.nowMs();
  let h = 0;
  for (let r = 0; r < 8; r++) for (let i = 0; i < ps.length; i++) h += ps[i].w;
  out.push(`rec idxA ${h} ${clock.nowMs() - t}`);
  t = clock.nowMs();
  let s = 0;
  for (let r = 0; r < 8; r++) for (const p of ps) s += p.w;
  out.push(`rec ofA ${s} ${clock.nowMs() - t}`);
  const same = ps.map((p) => p);
  t = clock.nowMs();
  h = 0;
  for (let r = 0; r < 8; r++) for (let i = 0; i < same.length; i++) h += same[i].w;
  out.push(`rec idxB ${h} ${clock.nowMs() - t}`);
  t = clock.nowMs();
  s = 0;
  for (let r = 0; r < 8; r++) for (const p of same) s += p.w;
  out.push(`rec ofB ${s} ${clock.nowMs() - t}`);
  return { code: 0, stdout: out.join("\n") + "\n", stderr: "" };
}
