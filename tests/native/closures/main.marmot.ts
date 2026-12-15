// Closures: arrow and nested functions that capture variables, passed and returned as values.

type Op = (a: number, b: number) => number;

function makeAdder(n: number): (x: number) => number {
  return (x: number): number => x + n;
}

function compose(f: (x: number) => number, g: (x: number) => number): (x: number) => number {
  return (x: number): number => g(f(x));
}

function applyTwice(f: (x: number) => number, x: number): number {
  return f(f(x));
}

function counterLabels(names: string[], prefix: string): string[] {
  const tag = (s: string): string => `${prefix}:${s}`;
  return names.map(tag);
}

function sumWith(xs: number[], k: number): number {
  function scaled(x: number): number {
    return x * k;
  }
  let t = 0;
  for (const x of xs) {
    t += scaled(x);
  }
  return t;
}

const ops: Op[] = [(a: number, b: number): number => a + b, (a: number, b: number): number => a * b];

type Box = { name: string; run: (x: number) => string };

function boxes(): Box[] {
  const out: Box[] = [];
  for (const name of ["a", "b"]) {
    out.push({ name, run: (x: number): string => `${name}${x}` });
  }
  return out;
}

type Point = { x: number; y: number };

function mapAll<T, U>(xs: T[], f: (x: T) => U): U[] {
  const out: U[] = [];
  for (const x of xs) {
    out.push(f(x));
  }
  return out;
}

function memo(points: Point[]): () => number {
  const copy = [...points];
  return (): number => copy.length;
}

class Counter {
  step: number;
  constructor(step: number) {
    this.step = step;
  }
  adder(): (x: number) => number {
    const s = this.step;
    return (x: number): number => x + s;
  }
}

const shout = (s: string): string => s.toUpperCase();
const pick: (s: string) => string = shout;

function greet(name: string): string {
  return `hi ${name}`;
}

function run(fs: ((s: string) => string)[], v: string): string[] {
  const out: string[] = [];
  for (const f of fs) {
    out.push(f(v));
  }
  return out;
}

export function main(cli: Cli): Exit {
  const add5 = makeAdder(5);
  const lines: string[] = [];
  lines.push(`${add5(1)} ${applyTwice(add5, 0)} ${compose(add5, makeAdder(10))(1)}`);
  lines.push(counterLabels(["x", "y"], "p").join(","));
  lines.push(`${sumWith([1, 2, 3], 2)}`);
  lines.push(ops.map((f) => f(2, 3)).join(" "));
  for (const b of boxes()) {
    lines.push(b.run(7));
  }
  const fact = (n: number): number => (n <= 1 ? 1 : n * fact(n - 1));
  lines.push(`${fact(5)}`);
  const double = function (x: number): number {
    return x * 2;
  };
  lines.push(`${[1, 2].map(double).join(",")}`);
  
  const base = 10;
  
  lines.push(mapAll([1, 2, 3], (x: number): number => x + base).join(","));
  lines.push(mapAll(["a"], (s) => s + "!").join(","));
  const pts: Point[] = [{ x: 1, y: 2 }];
  const n = memo(pts);
  lines.push(`${n()}`);
  const c = new Counter(3);
  lines.push(`${c.adder()(4)}`);
  lines.push(run([shout, greet, pick, (s: string): string => s + base], "yo").join("|"));
  const fs = [1, 2, 3].map((k) => (x: number): number => x * k);
  lines.push(fs.map((f) => f(10)).join(","));
  lines.push(["a", "b"].map(greet).join(","));
  const twice = (f: (x: number) => number): ((x: number) => number) => (x: number): number => f(f(x));
  lines.push(`${twice((x: number): number => x + 1)(0)}`);
    return { code: 0, stdout: lines.join("\n") + "\n", stderr: "" };
}
