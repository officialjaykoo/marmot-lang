// Parameters that functions only read are passed without counting (borrowed); parameters they
// keep, return, store or give away are not. Both kinds in the same calls, with the same values
// passed twice, temporaries, exceptions and mutual recursion.
type Tree = { value: number; left: Tree | null; right: Tree | null };
type Rec = { name: string; tags: string[]; inner: Rec | null };

function leaf(v: number): Tree { return node(v, null, null); }
function node(v: number, l: Tree | null, r: Tree | null): Tree { return { value: v, left: l, right: r }; }
function total(t: Tree | null): number { return t === null ? 0 : t.value + total(t.left) + total(t.right); }
function height(t: Tree | null): number { return t === null ? 0 : 1 + Math.max(height(t.left), height(t.right)); }
// reads `a`, keeps `b` (returned inside a record)
function pairUp(a: Tree, b: Tree): { sum: number; kept: Tree } { return { sum: a.value + b.value, kept: b }; }
// reads both, called with the same tree twice and with parts of the same tree
function both(a: Tree | null, b: Tree | null): number { return total(a) * 10 + total(b); }
function name(r: Rec): string { return r.name + ":" + r.tags.length + (r.inner === null ? "" : "/" + name(r.inner)); }
function firstTag(r: Rec): string { return r.tags[0] ?? "-"; }
function mkRec(n: string, tags: string[], inner: Rec | null): Rec { return { name: n, tags, inner }; }
function shout(r: Rec): Rec { return { ...r, name: r.name.toUpperCase() }; }
function keep(r: Rec): Rec { return r; }
function risky(t: Tree | null, limit: number): number {
  if (t === null) return 0;
  if (t.value > limit) throw new Error("too big " + t.value);
  return t.value + risky(t.left, limit) + risky(t.right, limit);
}
function evenSum(t: Tree | null): number { return t === null ? 0 : (t.value % 2 === 0 ? t.value : 0) + oddSum(t.left) + oddSum(t.right); }
function oddSum(t: Tree | null): number { return t === null ? 0 : (t.value % 2 === 1 ? t.value : 0) + evenSum(t.left) + evenSum(t.right); }
function mk(depth: number, v: number): Tree | null {
  if (depth <= 0) return null;
  return node(v, mk(depth - 1, v * 2), mk(depth - 1, v * 2 + 1));
}
function applyTwice(r: Rec, f: (x: Rec) => string): string { return f(r) + f(r); }

export function main(cli: Cli): Exit {
  let out = "";
  const t = mk(4, 1);
  out += `${total(t)} ${height(t)} ${both(t, t)} ${both(t?.left ?? null, t?.right ?? null)} ${total(mk(3, 5))}\n`;
  const p = pairUp(leaf(2), leaf(3));
  out += `${p.sum} ${p.kept.value} ${total(p.kept)}\n`;
  const noTags: string[] = [];
  const r: Rec = mkRec("a", ["x", "y"], mkRec("b", noTags, null));
  out += `${name(r)} ${firstTag(r)} ${r.inner?.name ?? "?"} ${name(shout(r))} ${name(r)} ${name(keep(r))}\n`;
  out += `${applyTwice(r, (x) => firstTag(x))} ${name(keep(shout(keep(r))))}\n`;
  let caught = "";
  try { out += `${risky(t, 100)} `; out += `${risky(t, 5)} `; } catch (e) { caught = (e as Error).message; }
  out += `${caught} ${total(t)}\n`;
  out += `${evenSum(t)} ${oddSum(t)}\n`;
  let acc = 0;
  for (let i = 0; i < 20; i++) { const u = mk(i % 5, i); acc += total(u) + height(u); }
  out += `${acc}\n`;
  return { code: 0, stdout: out, stderr: "" };
}
