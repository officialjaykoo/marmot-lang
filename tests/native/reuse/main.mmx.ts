type P = { x: int; y: int; name: string };
type Q = { a: int; b: int; label: string };
type Acc = { total: int; seen: string[] };

function step(p: P): P {
  return { x: p.x + 1, y: p.y * 2 % 97, name: p.name };
}

function flip(p: P): Q {
  return { a: p.y, b: p.x, label: `${p.name}!` };
}

export function main(): int {
  let p: P = { x: 0, y: 1, name: "p" };
  for (let i = 0; i < 1000; i++) {
    p = step(p);
  }
  let r: P = { x: 0, y: 3, name: "r" };
  for (let i = 0; i < 500; i++) {
    r = { x: r.x + i, y: r.y, name: r.name };
  }
  const keep = r;
  r = { ...r, x: 7 };
  const q = flip(p);
  let acc: Acc = { total: 0, seen: [] };
  for (const w of ["a", "b", "a", "c"]) {
    acc = { ...acc, total: acc.total + 1, seen: [...acc.seen, w] };
  }
  let counts = map.empty<string, int>();
  for (let i = 0; i < 300; i++) {
    const k = `k${i % 7}`;
    counts = map.set(counts, k, unwrapOr(counts.get(k), 0) + i);
  }
  let xs: int[] = [];
  for (let i = 0; i < 200; i++) {
    xs = [...xs, i * i];
  }
  const ys = list.set(xs, 3, -1);
  const text = `${p.x},${p.y}|${r.x},${keep.x}|${q.a},${q.b},${q.label}|${acc.total},${acc.seen.join("")}|${map.values(counts).map((n) => `${n}`).join(",")}|${xs.length},${unwrapOr(xs[3], 0)},${unwrapOr(list.get(unwrapOr(ys, xs), 3), 0)}`;
  let h = 1;
  for (const c of str.chars(text)) {
    h = (h * 37 + str.compare(c, "5") + 2) % 1000000007;
  }
  return h;
}
