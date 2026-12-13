type Pair<A, B> = { first: A; second: B };
type Tree<T> = { kind: "leaf"; value: T } | { kind: "pair"; left: T; right: T };
function swap<A, B>(p: Pair<A, B>): Pair<B, A> {
  return { first: p.second, second: p.first };
}
function leaves<T>(t: Tree<T>): T[] {
  switch (t.kind) {
    case "leaf":
      return [t.value];
    case "pair":
      return [t.left, t.right];
  }
}
function firstOr<T>(xs: T[], fallback: T): T {
  return unwrapOr(xs[0], fallback);
}
export function main(cli: Cli, fs: Fs): Exit {
  const p = swap({ first: 1, second: "one" });
  const t: Tree<string> = { kind: "pair", left: "a", right: "b" };
  const ls = leaves(t);
  const n = firstOr<int>([], 7);
  const out = json.encode({ p, ls, n });
  return { code: 0, stdout: `${json.stringify(out)}\n`, stderr: "" };
}
