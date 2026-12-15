// Recursion: naive fib(35) and a binary tree built and summed.
type Tree = { value: number; left: Tree | null; right: Tree | null };

function fib(n: number): number {
  if (n < 2) return n;
  return fib(n - 1) + fib(n - 2);
}

function build(depth: number, v: number): Tree | null {
  if (depth === 0) return null;
  return { value: v, left: build(depth - 1, v * 2), right: build(depth - 1, v * 2 + 1) };
}

function sum(t: Tree | null): number {
  if (t === null) return 0;
  return t.value + sum(t.left) + sum(t.right);
}

export function main(cli: Cli): Exit {
  const t = build(20, 1);
  const out = `fib ${fib(35)}\ntree ${sum(t)}\n`;
  return { code: 0, stdout: out, stderr: "" };
}
