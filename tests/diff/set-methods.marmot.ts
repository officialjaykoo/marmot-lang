// marmot: TS syntax, no async/Promise/npm
// Set: insertion order, SameValueZero, delete and add again, and the ES2025 Set methods
// (union, intersection, difference, symmetricDifference, isSubsetOf, isSupersetOf, isDisjointFrom).

function showN(s: Set<number>): string {
  return `[${[...s].map((x) => `${x}`).join(",")}]`;
}

function showS(s: Set<string>): string {
  return `[${[...s].join(",")}]`;
}

export function main(cli: Cli): Exit {
  const out: string[] = [];

  // order: first insertion position stays, delete + add moves to the end
  const s = new Set<string>();
  s.add("b");
  s.add("a");
  s.add("c");
  s.add("a");
  s.delete("b");
  s.add("b");
  s.add("d");
  out.push(`${showS(s)} ${s.size} ${s.has("b")} ${s.has("z")}`);
  s.delete("zzz");
  out.push(`${showS(s)}`);

  // numbers: SameValueZero
  const n = new Set<number>([1, 2, NaN, 0, -0, 0 / 0, 2.5, 1]);
  out.push(`${showN(n)} ${n.size} ${n.has(-0)} ${n.has(NaN)} ${n.has(3)}`);

  const a = new Set<number>([5, 1, 4, 2, 3]);
  const b = new Set<number>([3, 9, 1, 7]);
  const big = new Set<number>([9, 3, 8, 1, 7, 6, 5, 4, 2, 0]);
  out.push(`union ${showN(a.union(b))} ${showN(b.union(a))}`);
  out.push(`intersection ${showN(a.intersection(b))} ${showN(b.intersection(a))}`);
  out.push(`intersection big ${showN(a.intersection(big))} ${showN(big.intersection(a))}`);
  out.push(`difference ${showN(a.difference(b))} ${showN(b.difference(a))} ${showN(a.difference(big))}`);
  out.push(`symmetricDifference ${showN(a.symmetricDifference(b))} ${showN(b.symmetricDifference(a))}`);
  out.push(`subset ${a.isSubsetOf(b)} ${new Set<number>([1, 3]).isSubsetOf(b)} ${a.isSubsetOf(big)} ${a.isSubsetOf(a)}`);
  out.push(`superset ${big.isSupersetOf(a)} ${a.isSupersetOf(big)} ${a.isSupersetOf(new Set<number>())}`);
  out.push(`disjoint ${a.isDisjointFrom(b)} ${new Set<number>([100]).isDisjointFrom(b)} ${new Set<number>().isDisjointFrom(a)}`);

  // zero and NaN in the methods
  const z1 = new Set<number>([0, NaN, 1]);
  const z2 = new Set<number>([-0, NaN, 2]);
  out.push(`zeros ${showN(z1.union(z2))} ${showN(z1.intersection(z2))} ${showN(z1.difference(z2))} ${showN(z1.symmetricDifference(z2))}`);

  // strings, and the originals stay as they were
  const w1 = new Set<string>(["x", "y", "z"]);
  const w2 = new Set<string>(["z", "w", "x"]);
  const u = w1.union(w2);
  const i = w1.intersection(w2);
  out.push(`${showS(u)} ${showS(i)} ${showS(w1)} ${showS(w2)}`);
  const e = new Set<string>();
  out.push(`${showS(e.union(w1))} ${showS(w1.union(e))} ${showS(e.intersection(w1))} ${showS(w1.difference(e))}`);

  // a result is a new Set: changing it leaves the others
  const r = a.union(b);
  r.add(100);
  r.delete(1);
  out.push(`${showN(r)} ${showN(a)} ${showN(b)}`);
  return { code: 0, stdout: out.join("\n") + "\n", stderr: "" };
}
