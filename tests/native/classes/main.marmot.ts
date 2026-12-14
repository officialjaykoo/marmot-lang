import { Rect, RectShape } from "./shapes.marmot.ts";

class Counter {
  readonly count: int;
  readonly label: string;
  constructor(count: int, label: string) {
    const clean = label.trim();
    this.count = count;
    this.label = clean.length === 0 ? "counter" : clean;
  }
  inc(): Counter {
    return new Counter(this.count + 1, this.label);
  }
  add(n: int): Counter {
    let c: Counter = this;
    for (let i = 0; i < n; i++) {
      c = c.inc();
    }
    return c;
  }
  show(): string {
    return `${this.label}=${this.count}`;
  }
}

class Stack<T> {
  constructor(readonly items: T[]) {}
  push(x: T): Stack<T> {
    return new Stack([...this.items, x]);
  }
  peek(): Option<T> {
    return this.items[this.items.length - 1];
  }
  size(): int {
    return this.items.length;
  }
}

// composition instead of inheritance
class Labeled {
  constructor(readonly name: string, readonly counter: Counter) {}
  bump(): Labeled {
    return new Labeled(this.name, this.counter.inc());
  }
}

// a class value fits a record type with exactly its fields
function perimeter(s: RectShape): float {
  return 2 * (s.w + s.h);
}

// a union of classes narrows by a literal field and keeps the methods
class Dot {
  readonly kind: "dot" = "dot";
  weight(): int {
    return 1;
  }
}
class Line {
  readonly kind: "line" = "line";
  constructor(readonly len: int) {}
  weight(): int {
    return this.len * 2;
  }
}
type Mark = Dot | Line;
function score(m: Mark): int {
  switch (m.kind) {
    case "dot":
      return m.weight();
    case "line":
      return m.weight() + m.len;
  }
}

function total(cs: Counter[]): int {
  return cs.reduce((acc, c) => acc + c.count, 0);
}

export function main(cli: Cli): Exit {
  const c0 = new Counter(0, "  ");
  const c3 = c0.add(3);
  const s = new Stack<int>([]).push(1).push(2);
  const top = s.peek();
  const strs = new Stack(["a"]).push("b");
  const l = new Labeled("hits", c3).bump();
  const r = new Rect(2, 3).scale(1.5);
  const marks: Mark[] = [new Dot(), new Line(4)];
  const lines = [
    c0.show(),
    c3.show(),
    new Counter(5, "ab").inc().show(),
    `${total([c0, c3, c3.inc()])}`,
    `${unwrapOr(top, -1)} ${s.size()} ${strs.items.join(",")} ${unwrapOr(new Stack<string>([]).peek(), "-")}`,
    `${l.name} ${l.counter.count}`,
    r.describe(),
    json.stringify(json.encode(c3)),
    `${perimeter(r)}`,
    `${equals(c3, c0.add(3))}`,
    marks.map((m) => `${score(m)}`).join(","),
  ];
  return { code: 0, stdout: `${lines.join("\n")}\n`, stderr: "" };
}
