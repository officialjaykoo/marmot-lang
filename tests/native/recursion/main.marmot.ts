// Recursion that the checker can see ends: each self-call makes one argument smaller.
type Tree = { kind: "leaf"; value: int } | { kind: "node"; left: Tree; right: Tree };
type Dir = { name: string; files: string[]; subdirs: Dir[] };
type List = { head: int; tail: Option<List> };

// a child of a union (narrowed by switch)
function sum(t: Tree): int {
  switch (t.kind) {
    case "leaf":
      return t.value;
    case "node":
      return sum(t.left) + sum(t.right);
  }
}

// elements of an array field, through an arrow function and through for...of
function count(d: Dir): int {
  return d.files.length + d.subdirs.map((s) => count(s)).reduce((a, b) => a + b, 0);
}

function paths(d: Dir, prefix: string): string[] {
  let out = d.files.map((f) => `${prefix}${d.name}/${f}`);
  for (const s of d.subdirs) {
    out = [...out, ...paths(s, `${prefix}${d.name}/`)];
  }
  return out;
}

// an Option field's value
function length(l: List): int {
  const t = l.tail;
  if (t.kind === "some") {
    return 1 + length(t.value);
  }
  return 1;
}

// a shorter array, after checking its length
function total(xs: int[]): int {
  if (xs.length === 0) {
    return 0;
  }
  return unwrapOr(xs.at(0), 0) + total(xs.slice(1));
}

// a shorter string
function reverse(s: string): string {
  return s === "" ? "" : `${reverse(s.slice(1))}${s.charAt(0)}`;
}

// an int guarded by n > 0, then n - 1
function factorial(n: int): int {
  if (n <= 0) {
    return 1;
  }
  return n * factorial(n - 1);
}

// counting up to a bound: hi - i gets smaller
function digits(i: int, hi: int, acc: string): string {
  if (i < hi) {
    return digits(i + 1, hi, `${acc}${i}`);
  }
  return acc;
}

// halving
function bits(n: int): int {
  return n >= 1 ? 1 + bits(intDiv(n, 2)) : 0;
}

// splitting a range: `hi - lo` gets smaller on both sides (`mid` is between lo and hi - 1)
function search(xs: int[], target: int, lo: int, hi: int): int {
  if (lo >= hi) {
    return -1;
  }
  const mid = lo + intDiv(hi - lo, 2);
  const v = unwrapOr(xs.at(mid), 0);
  if (v === target) {
    return mid;
  }
  return v < target ? search(xs, target, mid + 1, hi) : search(xs, target, lo, mid);
}

// a remainder: `a % b` is smaller than `b`
function gcd(a: int, b: int): int {
  if (b <= 0) {
    return a;
  }
  return gcd(b, a % b);
}

// a written measure: two indexes move, one at a time; the checker does not guess the sum
function merge(xs: int[], ys: int[], i: int, j: int): int[] {
  decreases(xs.length + ys.length - i - j);
  if (i >= xs.length) {
    return ys.slice(j);
  }
  if (j >= ys.length) {
    return xs.slice(i);
  }
  const x = unwrapOr(xs.at(i), 0);
  const y = unwrapOr(ys.at(j), 0);
  return x <= y ? [x, ...merge(xs, ys, i + 1, j)] : [y, ...merge(xs, ys, i, j + 1)];
}

export function main(cli: Cli): Exit {
  const t: Tree = {
    kind: "node",
    left: { kind: "leaf", value: 1 },
    right: { kind: "node", left: { kind: "leaf", value: 2 }, right: { kind: "leaf", value: 3 } },
  };
  const d: Dir = {
    name: "root",
    files: ["a.txt"],
    subdirs: [
      { name: "src", files: ["main.ts", "util.ts"], subdirs: [] },
      { name: "doc", files: [], subdirs: [{ name: "img", files: ["x.png"], subdirs: [] }] },
    ],
  };
  const l: List = { head: 1, tail: some({ head: 2, tail: some({ head: 3, tail: none() }) }) };
  const sorted = [1, 3, 5, 7, 9, 11];
  const lines = [
    `sum ${sum(t)}`,
    `count ${count(d)}`,
    paths(d, "").join(" "),
    `length ${length(l)}`,
    `total ${total([1, 2, 3, 4])} ${total([])}`,
    `reverse ${reverse("héllo 한글")}`,
    `factorial ${factorial(10)} ${factorial(-3)}`,
    `digits ${digits(3, 9, "")}`,
    `bits ${bits(1000)} ${bits(0)}`,
    `search ${search(sorted, 7, 0, sorted.length)} ${search(sorted, 4, 0, sorted.length)}`,
    `gcd ${gcd(84, 36)} ${gcd(17, 5)} ${gcd(-12, 8)}`,
    `merge ${merge([1, 4, 9], [2, 3, 10, 11], 0, 0).map((n) => `${n}`).join(",")}`,
  ];
  return { code: 0, stdout: `${lines.join("\n")}\n`, stderr: "" };
}
