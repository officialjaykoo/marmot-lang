// TS's changes in place on local values: only that variable changes (value semantics), and
// the checker accepts them only where TS gives the same results.
type Item = { name: string; qty: int; tags: string[] };

function totalQty(items: Item[]): int {
  return items.reduce((s, it) => s + it.qty, 0);
}

// builds a new array with push, like most TS code
function evens(n: int): int[] {
  const out: int[] = [];
  for (let i = 0; i < n; i++) {
    if (i % 2 === 0) {
      out.push(i);
    }
  }
  return out;
}

function wordCounts(text: string): Map<string, int> {
  const counts = new Map<string, int>();
  for (const w of text.split(" ")) {
    counts.set(w, unwrapOr(counts.get(w), 0) + 1);
  }
  counts.delete("the");
  return counts;
}

export function main(cli: Cli): Exit {
  const xs = evens(10);
  xs.unshift(-2);
  xs.push(100, 7);
  xs.sort((a, b) => b - a);
  const last = xs.pop();
  const first = xs.shift();
  xs.reverse();
  xs.splice(1, 2, 50, 51, 52);
  xs[0] = 1;
  xs[xs.length] = 99;

  // a copy is separate: changing it leaves the original as it was
  const base: Item = { name: "pen", qty: 2, tags: ["a"] };
  const item = { ...base };
  item.qty += 3;
  item.qty++;
  item.name = `${item.name}!`;
  item.tags = [...item.tags, "b"];
  const items = [base, item];
  const more = [...items];
  more.push({ name: "cup", qty: 1, tags: [] });

  const counts = wordCounts("the cat and the dog and the end");
  const copy = new Map(counts);
  copy.set("cat", 10);
  copy.clear();

  const lines = [
    xs.map((x) => `${x}`).join(","),
    `${unwrapOr(last, 0)} ${unwrapOr(first, 0)}`,
    `${base.name} ${base.qty} ${base.tags.join("+")} | ${item.name} ${item.qty} ${item.tags.join("+")}`,
    `${items.length} ${more.length} ${totalQty(items)} ${totalQty(more)}`,
    `${counts.size} ${unwrapOr(counts.get("and"), 0)} ${unwrapOr(counts.get("cat"), 0)} ${counts.has("the")} ${copy.size}`,
  ];
  return { code: 0, stdout: `${lines.join("\n")}\n`, stderr: "" };
}
