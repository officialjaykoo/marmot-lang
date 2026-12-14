type P = { x: int; tags: string[] };

// Two names for one value: changing one (by rebinding to a new value) never changes the other,
// even where the runtime reuses a value in place when only one name holds it.
export function main(cli: Cli): Exit {
  const a = [1, 2, 3];
  let b = a;
  b = b.with(0, 9);
  b = [...b, 4];
  let m = map.set(map.empty<string, int>(), "k", 1);
  const m0 = m;
  m = map.set(m, "j", 2);
  m = map.set(m, "k", 5);
  const p: P = { x: 1, tags: ["a"] };
  let q = p;
  q = { ...q, x: 2, tags: [...q.tags, "b"] };
  const rows = [p, q];
  let r2 = rows;
  r2 = r2.with(0, { ...p, x: 7 });
  let s = "ab";
  const s0 = s;
  s = `${s}c`;
  const out = [
    `${a.map((x) => `${x}`).join()} ${b.map((x) => `${x}`).join()}`,
    `${m0.size} ${unwrapOr(m0.get("k"), 0)} ${m.size} ${unwrapOr(m.get("k"), 0)}`,
    `${p.x} ${p.tags.join()} ${q.x} ${q.tags.join()}`,
    `${rows.map((r) => `${r.x}`).join()} ${r2.map((r) => `${r.x}`).join()}`,
    `${s0} ${s}`,
  ];
  return { code: 0, stdout: `${out.join("\n")}\n`, stderr: "" };
}
