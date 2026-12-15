// functions that call each other: the same results as Node
type Tree = { value: number, kids: Forest };
type Forest = { items: Tree[] };
function isEven(n: number): boolean {
  if (n <= 0) return n === 0;
  return isOdd(n - 1);
}
function isOdd(n: number): boolean {
  if (n <= 0) return false;
  return isEven(n - 1);
}
function sumTree(t: Tree): number {
  return t.value + sumForest(t.kids);
}
function sumForest(f: Forest): number {
  let total = 0;
  for (const t of f.items) total += sumTree(t);
  return total;
}
function depthTree(t: Tree): number {
  return 1 + depthForest(t.kids);
}
function depthForest(f: Forest): number {
  let best = 0;
  for (const t of f.items) best = Math.max(best, depthTree(t));
  return best;
}
function render(xs: string[]): string {
  if (xs.length === 0) return "";
  return "(" + xs[0] + inner(xs.slice(1)) + ")";
}
function inner(xs: string[]): string {
  if (xs.length === 0) return "";
  return "[" + render(xs.slice(1)) + "]";
}
export function main(cli: Cli): Exit {
  const leaf = (v: number): Tree => ({ value: v, kids: { items: [] } });
  const t: Tree = { value: 1, kids: { items: [leaf(2), { value: 3, kids: { items: [leaf(4), leaf(5)] } }] } };
  let out = "";
  for (const n of [0, 1, 2, 7, 10, 25, -3]) out += `${n}:${isEven(n)}/${isOdd(n)} `;
  out += `\n${sumTree(t)} ${depthTree(t)} ${render(["a", "b", "c", "d", "e"])}\n`;
  return { code: 0, stdout: out, stderr: "" };
}
