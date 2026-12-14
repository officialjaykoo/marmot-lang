type P = { name: string; age?: number };

function greet(name: string, greeting: string = "Hello", punct?: string): string {
  return `${greeting}, ${name}${punct ?? "."}`;
}

function oldest(ps: P[]): P | null {
  let best: P | null = null;
  for (const p of ps) {
    const a = p.age ?? 0;
    if (best === null || a > (best.age ?? 0)) {
      best = p;
    }
  }
  return best;
}

function count(m: Map<string, number>, k: string): number {
  const v = m.get(k);
  if (v !== undefined) {
    return v + 1;
  }
  return 0;
}

function add(a: number, x = 10): number {
  return a + x;
}

function at(xs: number[] | undefined, i: number): number | undefined {
  return xs?.[i];
}

export function main(cli: Cli): Exit {
  const ps: P[] = [{ name: "a" }, { name: "b", age: 30 }, { name: "c", age: 20 }];
  const o = oldest(ps);
  const none = oldest([]);
  const m = new Map<string, number>();
  m.set("x", 4);
  const lines = [
    greet("Ann"),
    greet("Bob", "Hi"),
    greet("Cy", "Yo", "!"),
    o?.name ?? "nobody",
    none?.name ?? "nobody",
    `${count(m, "x")} ${count(m, "y")}`,
    `${o !== null && o.age !== undefined ? o.age : -1}`,
    `${add(1)} ${add(1, 2.5)}`,
    `${at([4, 5], 1) ?? -1} ${at(undefined, 0) ?? -1} ${at([4], 3) ?? -1}`,
  ];
  return { code: 0, stdout: lines.join("\n") + "\n", stderr: "" };
}
