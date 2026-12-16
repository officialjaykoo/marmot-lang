// Arrays of records that hold only numbers and booleans (stored inline by marmot, like a Go
// `[]struct`): building, reading fields in loops, and every other use that needs record values
// (map, filter, sort, spread, JSON, copies, element writes). Output equals Node's.
type P = { id: number; x: number; y: number; ok: boolean };
type Q = { a: number; b: number };

const NONE: P = { id: -1, x: 0, y: 0, ok: false };

function get(ps: P[], i: number): P {
  return ps[i] ?? NONE;
}

function show(p: P): string {
  return `${p.id}/${p.x}/${p.y}/${p.ok}`;
}

function total(ps: P[]): number {
  let s = 0;
  for (const p of ps) s += p.x * 2 + p.y + (p.ok ? p.id : 0);
  return s;
}

function sumBy(ps: P[]): number {
  let s = 0;
  for (let i = 0; i < ps.length; i++) s += ps[i].id + ps[i].x;
  return s;
}

function build(n: number): P[] {
  const out: P[] = [];
  for (let i = 0; i < n; i++) out.push({ id: i, x: i * 0.5, y: n - i, ok: i % 3 === 0 });
  return out;
}

export function main(cli: Cli): Exit {
  const out: string[] = [];
  const ps = build(10);
  out.push(`${ps.length} ${total(ps)} ${sumBy(ps)}`);
  // fields only: read where they lie
  let fx = 0;
  for (const p of ps) {
    if (p.id % 2 === 0) continue;
    fx += p.x;
    if (p.id > 7) break;
  }
  out.push(`${fx}`);
  // the element itself is used: the array becomes records
  const kept: P[] = [];
  for (const p of ps) if (p.ok) kept.push(p);
  out.push(kept.map(show).join(" "));
  const copy = build(4);
  const first = get(copy, 0);
  out.push(show(first));
  // a copy is separate
  const a = build(3);
  const b = [...a];
  a.push({ id: 99, x: 1.25, y: -2, ok: true });
  out.push(`${a.length} ${b.length} ${total(a)} ${total(b)}`);
  // after a use that needs records, reads still work
  const sorted = build(6).toSorted((p, q) => q.y - p.y);
  out.push(sorted.map((p) => p.id).join(","));
  const mapped = build(5).map((p) => p.x + p.y);
  out.push(mapped.join(","));
  const filtered = build(9).filter((p) => p.ok);
  out.push(`${filtered.length} ${total(filtered)}`);
  const spread = [...build(3), ...build(2)];
  out.push(`${spread.length} ${total(spread)} ${show(get(spread, 4))}`);
  // element writes and other mutation
  const m = build(5);
  m[1] = { id: 100, x: 9.5, y: 8, ok: false };
  m.pop();
  m.unshift({ id: -1, x: 0, y: 0, ok: true });
  out.push(`${m.length} ${m.map(show).join(" ")}`);
  const e: P[] = [];
  out.push(`${e.length} ${total(e)} ${e.map(show).join(" ")}`);
  // field reads of one element, in range and the length
  const q: Q[] = [];
  for (let i = 0; i < 6; i++) q.push({ a: i, b: i * i });
  let acc = 0;
  for (let i = 0; i < q.length; i++) acc += q[i].a * q[i].b;
  out.push(`${acc} ${q.length}`);
  // a closure that captures the element
  const fns: (() => number)[] = [];
  for (const p of build(3)) fns.push(() => p.id + p.x);
  out.push(fns.map((f) => f()).join(","));
  // nested loops over the same array
  let pairs = 0;
  for (const p of ps) for (const r of ps) pairs += p.id < r.id ? 1 : 0;
  out.push(`${pairs}`);
  // a growing array (many reallocations) and a read of the last element
  const big = build(5000);
  out.push(`${big.length} ${big[4999].id} ${big[2500].x} ${total(big)}`);
  // arrays inside records and maps
  const holder = { items: build(3), name: "h" };
  const map = new Map<string, P[]>();
  map.set("a", build(2));
  out.push(`${holder.items.length} ${total(holder.items)} ${(map.get("a") ?? []).length} ${total(map.get("a") ?? [])}`);
  out.push(`${ps.at(-1)?.id ?? -1} ${get(ps, 3).y}`);
  // higher-order functions that only read fields of the element
  const h = build(12);
  out.push(`${h.reduce((s, p) => s + p.x * p.id, 0)} ${h.some((p) => p.y > 11)} ${h.every((p) => p.x >= 0)} ${h.map((p) => p.id * 2).join(",")}`);
  out.push(`${h.findIndex((p) => p.id === 5)} ${h.find((p) => p.x > 3)?.id ?? -1} ${h.flatMap((p) => [p.id, p.id]).length} ${h.filter((p) => p.ok).length}`);
  out.push(`${h.length} ${total(h)}`);
  return { code: 0, stdout: out.join("\n") + "\n", stderr: "" };
}
