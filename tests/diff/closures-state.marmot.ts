// Closures that change the variables they capture (a captured `let` is shared with the
// function value, as in TS), `void` functions, `x++` as a value and `forEach`.

function makeCounter(): () => number {
  let count = 0;
  return () => count++;
}

type Counter = { inc: () => number; reset: () => void; get: () => number };

function counter(start: number): Counter {
  let n = start;
  return {
    inc: (): number => ++n,
    reset: (): void => {
      n = start;
    },
    get: () => n,
  };
}

function logger(): { add: (s: string) => void; text: () => string } {
  let lines = "";
  const add = (s: string): void => {
    lines = lines === "" ? s : `${lines}|${s}`;
  };
  return { add, text: () => lines };
}

function twice(f: () => void): void {
  f();
  f();
}

function nextIds(): number[] {
  let id = 100;
  const take = (): number => {
    const v = id;
    id += 1;
    return v;
  };
  const ids: number[] = [];
  ids.push(take());
  ids.push(take());
  const last = id++;
  ids.push(last);
  return ids;
}

function late(): string {
  let label = "a";
  const show = (): string => label;
  label = "b";
  const first = show();
  label += "c";
  return `${first} ${show()}`;
}

function sumEach(xs: number[]): number {
  let total = 0;
  xs.forEach((x) => {
    total += x;
  });
  xs.forEach((x, i) => {
    if (i === 0) {
      return;
    }
    total += x * 10;
  });
  return total;
}

function collect(words: string[]): string[] {
  const out: string[] = [];
  words.forEach((w) => out.push(w.toUpperCase()));
  return out;
}

function mapEach(m: Map<string, number>): string {
  let s = "";
  m.forEach((v, k) => {
    s += `${k}=${v};`;
  });
  return s;
}

function maybeName(flag: boolean): string {
  let name: string | undefined = undefined;
  const set = (v: string): void => {
    name = v;
  };
  if (flag) {
    set("set");
  }
  return name ?? "none";
}

function each(xs: number[], f: (x: number) => void): void {
  for (const x of xs) {
    f(x);
  }
}

export function main(cli: Cli): Exit {
  const lines: string[] = [];
  const c = makeCounter();
  lines.push(`${c()} ${c()} ${c()}`);
  const k = counter(5);
  k.inc();
  k.inc();
  lines.push(`${k.get()}`);
  k.reset();
  lines.push(`${k.get()} ${k.inc()}`);
  const log = logger();
  log.add("x");
  twice(() => log.add("y"));
  lines.push(log.text());
  lines.push(nextIds().join(","));
  lines.push(late());
  lines.push(`${sumEach([1, 2, 3])}`);
  lines.push(collect(["a", "b"]).join(""));
  const m = new Map<string, number>();
  m.set("a", 1);
  m.set("b", 2);
  lines.push(mapEach(m));
  lines.push(`${maybeName(true)} ${maybeName(false)}`);
  let seen = 0;
  each([4, 5], (x) => {
    seen += x;
  });
  lines.push(`${seen}`);
  let calls = 0;
  const bump = () => {
    calls++;
  };
  bump();
  bump();
  lines.push(`${calls}`);
  return { code: 0, stdout: lines.join("\n") + "\n", stderr: "" };
}
