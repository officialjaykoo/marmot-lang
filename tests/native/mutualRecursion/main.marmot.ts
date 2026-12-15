// Functions that call each other (marmot's int, so the checker shows that they end).
type Tree = { value: int; kids: Forest };
type Forest = { items: Tree[] };
function isEven(n: int): boolean {
  if (n <= 0) {
    return n === 0;
  }
  return isOdd(n - 1);
}
function isOdd(n: int): boolean {
  if (n <= 0) {
    return false;
  }
  return isEven(n - 1);
}
function sumTree(t: Tree): int {
  return t.value + sumForest(t.kids);
}
function sumForest(f: Forest): int {
  let total = 0;
  for (const t of f.items) {
    total += sumTree(t);
  }
  return total;
}
function walkA(xs: int[]): string {
  return xs.length === 0 ? "" : `a${unwrapOr(xs.at(0), 0)}${walkB(xs.slice(1))}`;
}
function walkB(xs: int[]): string {
  return xs.length === 0 ? "" : `b${unwrapOr(xs.at(0), 0)}${walkC(xs.slice(1))}`;
}
function walkC(xs: int[]): string {
  return xs.length === 0 ? "" : `c${unwrapOr(xs.at(0), 0)}${walkA(xs.slice(1))}`;
}
export function main(cli: Cli): Exit {
  const leaf = (v: int): Tree => ({ value: v, kids: { items: [] } });
  const t: Tree = { value: 1, kids: { items: [leaf(2), { value: 3, kids: { items: [leaf(4), leaf(5)] } }] } };
  let out = "";
  for (const n of [0, 1, 2, 7, 10, 25, -3]) {
    out += `${n}:${isEven(n)}/${isOdd(n)} `;
  }
  out += `\n${sumTree(t)} ${walkA([1, 2, 3, 4, 5, 6, 7])}\n`;
  return { code: 0, stdout: out, stderr: "" };
}
