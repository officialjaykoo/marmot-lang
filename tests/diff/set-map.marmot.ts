// marmot: TS syntax, no async/Promise/npm
// Set, Map with number keys, spread and forEach over them.

interface Item {
  id: number;
  tag: string;
}

function uniqueTags(items: Item[]): string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const it of items) {
    if (!seen.has(it.tag)) {
      seen.add(it.tag);
      out.push(it.tag);
    }
  }
  return out;
}

function countBy(xs: number[]): Map<number, number> {
  const m = new Map<number, number>();
  for (const x of xs) {
    m.set(x, (m.get(x) ?? 0) + 1);
  }
  return m;
}

export function main(cli: Cli): Exit {
  const out: string[] = [];
  const items: Item[] = [
    { id: 1, tag: "a" },
    { id: 2, tag: "b" },
    { id: 3, tag: "a" },
    { id: 4, tag: "c" },
  ];
  out.push(uniqueTags(items).join(","));

  const s = new Set([3, 1, 3, 2, 1]);
  out.push(`${s.size} ${s.has(2)} ${s.has(5)}`);
  s.add(10);
  s.add(1);
  s.delete(3);
  out.push([...s].join(" "));
  let total = 0;
  for (const x of s) {
    total += x;
  }
  out.push(String(total));
  const doubled: number[] = [];
  s.forEach((v) => {
    doubled.push(v * 2);
  });
  out.push(doubled.join(","));
  const copy = new Set(s);
  copy.clear();
  out.push(`${copy.size} ${s.size}`);

  const zeros = new Set<number>();
  zeros.add(0);
  zeros.add(-0);
  zeros.add(NaN);
  zeros.add(0 / 0);
  zeros.add(0.5);
  out.push(`${zeros.size} ${zeros.has(-0)} ${zeros.has(NaN)} ${[...zeros].join("|")}`);

  const counts = countBy([1.5, 2, 1.5, -0, 0, 2, 2]);
  const parts: string[] = [];
  for (const [k, v] of counts) {
    parts.push(`${k}:${v}`);
  }
  out.push(parts.join(" "));
  out.push(`${counts.get(2) ?? -1} ${counts.get(7) ?? -1} ${counts.size}`);

  const words = new Set<string>(["x", "y"]);
  words.add("z");
  words.delete("x");
  const ws: string[] = [];
  words.forEach((w, w2) => {
    ws.push(w + w2);
  });
  out.push(ws.join(","));
  const ids = new Set(items.map((it) => it.id));
  out.push([...ids].map((i) => i * 10).join(","));
  return { code: 0, stdout: out.join("\n") + "\n", stderr: "" };
}
