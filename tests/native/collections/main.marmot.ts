type Item = { name: string; price: int; tags: string[] };

function cheap(items: Item[], limit: int): Item[] {
  return items.filter((it) => it.price <= limit);
}

export function main(): int {
  const items: Item[] = [
    { name: "pear", price: 3, tags: ["fruit"] },
    { name: "apple", price: 2, tags: ["fruit", "red"] },
    { name: "kale", price: 5, tags: [] },
    { name: "fig", price: 2, tags: ["fruit"] },
  ];
  const sorted = items.toSorted((a, b) => a.price - b.price);
  const names = sorted.map((it, i) => `${i}:${it.name}`).join(",");
  const firstTag = items[1];
  let ft = "";
  if (firstTag.kind === "some") {
    ft = firstTag.value.tags.join("+");
  }
  const total = list.fold(items, 0, (acc, it) => acc + it.price);
  const doubled = list.map(range(0, 5), (n) => n * 2);
  const odd = list.filter(doubled, (n) => n % 4 !== 0);
  let acc: int[] = [];
  for (const n of range(0, 1000)) {
    acc = [...acc, n];
  }
  const replaced = list.set(doubled, 2, 99);
  const got = list.get(doubled, 9);
  let counts = map.empty<string, int>();
  for (const it of items) {
    for (const t of it.tags) {
      counts = map.set(counts, t, unwrapOr(counts.get(t), 0) + 1);
    }
  }
  let keys = "";
  for (const [k, v] of counts) {
    keys = `${keys}${k}=${v};`;
  }
  const scaled = map.map(counts, (k, v) => v * 10);
  const many = map.filter(scaled, (k, v) => v > 10);
  const sumv = map.fold(counts, 0, (a, k, v) => a + v);
  const anyBig = items.some((it) => it.price > 4);
  const allPos = items.every((it) => it.price > 0);
  const hasFig = items.map((it) => it.name).includes("fig");
  const mid = acc.slice(-3, -1);
  const eq = equals(cheap(items, 2).map((it) => it.name), ["apple", "fig"]);
  const text = `${names}|${ft}|${total}|${doubled.map((n) => `${n}`).join(",")}|${odd.map((n) => `${n}`).join(",")}|${acc.length}|${replaced.kind}|${got.kind}|${keys}|${map.keys(many).join(",")}|${map.values(scaled).length}|${sumv}|${anyBig}|${allPos}|${hasFig}|${mid.map((n) => `${n}`).join(",")}|${counts.size}|${counts.has("red")}|${eq}`;
  let h = 0;
  for (const c of str.chars(text)) {
    h = (h * 131 + str.charCount(c) + str.cmp(c, "m") + 2) % 1000000007;
  }
  return h + str.charCount(text);
}
