// Native backend (Cranelift): each program builds with --target native, and the executable
// prints the same stdout and exits with the same code as the TS output; no heap value is leaked.
import { expect, test } from "bun:test";
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { MMX_BIN } from "../../benchmarks/ai-authoring/harness/adapter-mmx.ts";
import { TMP_ROOT, resetDir, runProc } from "../../benchmarks/ai-authoring/harness/util.ts";

const DIR = resolve(TMP_ROOT, "mmx-native");

const PROGRAMS: Readonly<Record<string, Readonly<Record<string, string>>>> = {
  records: {
    "main.mmx.ts": `type Point = { x: int; y: int };
type Seg = { a: Point; b: Point; tag: int };

const BASE = 10;

function add(p: Point, q: Point): Point {
  return { x: p.x + q.x, y: p.y + q.y };
}

function len2(s: Seg): int {
  const dx = s.b.x - s.a.x;
  const dy = s.b.y - s.a.y;
  return dx * dx + dy * dy;
}

function collatz(n: int): int {
  let steps = 0;
  let x = n;
  for (let i = 0; i < 1000; i++) {
    if (x === 1) {
      break;
    }
    if (x % 2 === 0) {
      x = intDiv(x, 2);
    } else {
      x = 3 * x + 1;
    }
    steps += 1;
  }
  return steps;
}

export function main(): int {
  let p: Point = { x: 1, y: 2 };
  let total = 0;
  for (let i = 0; i < 100; i++) {
    p = add(p, { x: i, y: BASE });
    const s: Seg = { a: p, b: add(p, { x: 3, y: 4 }), tag: i };
    const t = { ...s, tag: s.tag + 1 };
    total += len2(t) + (t.tag > 50 ? 1 : 0);
    if (i === 70 && total < 0) {
      continue;
    }
  }
  return total + collatz(27) + p.x + p.y;
}
`,
  },
  drops: {
    "main.mmx.ts": `type P = { x: int; y: int };
type Box = { p: P; q: P; n: int };

function pick(b: Box, first: boolean): P {
  return first ? b.p : b.q;
}

function find(limit: int): Box {
  let best: Box = { p: { x: 0, y: 0 }, q: { x: 0, y: 0 }, n: 0 };
  for (let i = 0; i < limit; i++) {
    const cand: Box = { p: { x: i, y: -i }, q: best.p, n: i };
    if (i > 7) {
      return cand;
    }
    if (i % 3 === 0) {
      best = cand;
      continue;
    }
    const unused = { x: i, y: i };
    if (i === 5) {
      break;
    }
  }
  return best;
}

function both(a: boolean, b: boolean): boolean {
  return a && !b || (b && a);
}

export function main(): boolean {
  const b = find(20);
  const c = find(6);
  const p = pick(b, true);
  const q = pick(c, false);
  const keep = { ...c, n: 1 };
  return both(p.x === 3 && q.x === 0, keep.n === 1) && intDiv(-7, 2) === -3 && -7 % 2 === -1;
}
`,
  },
  overflow: {
    "main.mmx.ts": `function grow(n: int): int {
  let x = 1;
  for (let i = 0; i < n; i++) {
    x = x * 3;
  }
  return x;
}

export function main(): int {
  return grow(40);
}
`,
  },
  divZero: {
    "main.mmx.ts": `function avg(total: int, n: int): int {
  return intDiv(total, n);
}

export function main(): int {
  let n = 3;
  let acc = 0;
  for (let i = 0; i < 4; i++) {
    acc += avg(30, n);
    n -= 1;
  }
  return acc;
}
`,
  },
  strings: {
    "main.mmx.ts": `type Word = { text: string; n: int };

function shout(w: Word): string {
  return \`\${w.text.toUpperCase()}!\${w.n}\`;
}

export function main(): int {
  const raw = "  Hello, 세계, marmot  ";
  const parts = raw.trim().split(", ");
  let total = 0;
  let joined = "";
  for (const p of parts) {
    const w: Word = { text: p, n: str.len(p) };
    joined = joined + shout(w) + "|";
    total += w.n;
  }
  const head = str.slice(joined, 0, 4);
  const rest = str.stripPrefix(joined, "HELLO");
  let tail = "";
  if (rest.kind === "some") {
    tail = rest.value;
  }
  const same = head === "HELL" && joined.startsWith("HE") && joined.includes("세계") && !joined.endsWith("x");
  const cmp = str.compare("a", "b") + str.compare("b", "a") + str.compare("가", "가");
  const rep = "a-b-c".replaceAll("-", "$&$&");
  const n = unwrapOr(toInt("42"), 0) + unwrapOr(toInt("x"), 7);
  const chars = str.chars("ab세");
  return total + (same ? 1000 : 0) + cmp + str.len(rep) * 100 + n + str.len(tail) * 10000 + chars.length;
}
`,
  },
  numbers: {
    "main.mmx.ts": `type Line = { price: decimal; qty: int };

function lineTotal(l: Line): decimal {
  return dec.mul(l.price, dec.fromInt(l.qty));
}

export function main(): int {
  const a = 0.1 + 0.2;
  const b = toFloat(7) / 2.0;
  const c = -1.5e-7 * 3.0;
  const big = 1e21 * 10.0;
  const r = 7.5 % 2.0;
  const parsed = unwrapOr(str.toFloat("2.5e3"), 0.0);
  const bad = str.toFloat("12abc");
  const lines: Line[] = [{ price: dec.lit("19.99"), qty: 3 }, { price: dec.lit("0.015"), qty: 200 }];
  let sum = dec.fromInt(0);
  for (const l of lines) {
    sum = dec.add(sum, lineTotal(l));
  }
  const neg = dec.sub(dec.lit("1.00"), dec.lit("2.5"));
  const p = dec.parse("-0.50");
  let ps = "none";
  if (p.kind === "some") {
    ps = dec.toString(p.value);
  }
  const text = \`\${a} \${b} \${c} \${big} \${r} \${parsed} \${bad.kind} \${dec.toString(sum)} \${dec.toString(neg)} \${ps} \${dec.cmp(sum, neg)} \${a > 0.3} \${a === 0.30000000000000004} \${str.fromFloat(1.0 / 3.0)} \${-0.0} \${unwrapOr(floatToInt(3.0), -1)} \${unwrapOr(floatToInt(3.5), -1)}\`;
  const parts = text.split(" ");
  let out = 0;
  for (const s of parts) {
    out = out * 31 + str.len(s);
    out = out % 1000000007;
  }
  return out;
}
`,
  },
  collections: {
    "main.mmx.ts": `type Item = { name: string; price: int; tags: string[] };

function cheap(items: Item[], limit: int): Item[] {
  return items.filter((it) => it.price <= limit);
}

export function main(): int {
  const items: Item[] = [
    { name: "pear", price: 3, tags: ["fruit"] },
    { name: "apple", price: 2, tags: ["fruit", "red"] },
    { name: "kale", price: 5, tags: [] },
    { name: "fig", price: 2, tags: ["fruit"] },
  ];
  const sorted = items.toSorted((a, b) => a.price - b.price);
  const names = sorted.map((it, i) => \`\${i}:\${it.name}\`).join(",");
  const firstTag = items[1];
  let ft = "";
  if (firstTag.kind === "some") {
    ft = firstTag.value.tags.join("+");
  }
  const total = list.fold(items, 0, (acc, it) => acc + it.price);
  const doubled = list.map(range(0, 5), (n) => n * 2);
  const odd = list.filter(doubled, (n) => n % 4 !== 0);
  let acc: int[] = [];
  for (const n of range(0, 1000)) {
    acc = [...acc, n];
  }
  const replaced = list.set(doubled, 2, 99);
  const got = list.get(doubled, 9);
  let counts = map.empty<string, int>();
  for (const it of items) {
    for (const t of it.tags) {
      counts = map.set(counts, t, unwrapOr(counts.get(t), 0) + 1);
    }
  }
  let keys = "";
  for (const [k, v] of counts) {
    keys = \`\${keys}\${k}=\${v};\`;
  }
  const scaled = map.map(counts, (k, v) => v * 10);
  const many = map.filter(scaled, (k, v) => v > 10);
  const sumv = map.fold(counts, 0, (a, k, v) => a + v);
  const anyBig = items.some((it) => it.price > 4);
  const allPos = items.every((it) => it.price > 0);
  const hasFig = items.map((it) => it.name).includes("fig");
  const mid = acc.slice(-3, -1);
  const eq = equals(cheap(items, 2).map((it) => it.name), ["apple", "fig"]);
  const text = \`\${names}|\${ft}|\${total}|\${doubled.map((n) => \`\${n}\`).join(",")}|\${odd.map((n) => \`\${n}\`).join(",")}|\${acc.length}|\${replaced.kind}|\${got.kind}|\${keys}|\${map.keys(many).join(",")}|\${map.values(scaled).length}|\${sumv}|\${anyBig}|\${allPos}|\${hasFig}|\${mid.map((n) => \`\${n}\`).join(",")}|\${counts.size}|\${counts.has("red")}|\${eq}\`;
  let h = 0;
  for (const c of str.chars(text)) {
    h = (h * 131 + str.len(c) + str.compare(c, "m") + 2) % 1000000007;
  }
  return h + str.len(text);
}
`,
  },
  unions: {
    "main.mmx.ts": `type Shape =
  | { kind: "circle"; r: int }
  | { kind: "rect"; w: int; h: int }
  | { kind: "label"; text: string; size: int };

type Ev = { type: "add"; n: int } | { type: "reset" } | { type: "name"; who: string };

function area(s: Shape): int {
  switch (s.kind) {
    case "circle":
      return 3 * s.r * s.r;
    case "rect":
      return s.w * s.h;
    case "label":
      return str.len(s.text) * s.size;
  }
}

type Color = "red" | "green" | "blue";

function hex(c: Color): string {
  switch (c) {
    case "red":
      return "f00";
    case "green":
    case "blue":
      return c === "green" ? "0f0" : "00f";
  }
}

function parsePos(t: string): Result<int, string> {
  const n = toInt(t);
  if (n.kind === "none") {
    return err(\`not a number: \${t}\`);
  }
  if (n.value < 0) {
    return err("negative");
  }
  return ok(n.value);
}

function firstBig(xs: int[], min: int): Option<int> {
  for (const x of xs) {
    if (x >= min) {
      return some(x);
    }
  }
  return none();
}

export function main(): int {
  const shapes: Shape[] = [
    { kind: "circle", r: 2 },
    { kind: "rect", w: 3, h: 4 },
    { kind: "label", text: "héllo", size: 2 },
  ];
  let total = 0;
  for (const s of shapes) {
    total = total + area(s);
  }
  const evs: Ev[] = [
    { type: "add", n: 5 },
    { type: "name", who: "kim" },
    { type: "add", n: 7 },
    { type: "reset" },
    { type: "add", n: 1 },
  ];
  let acc = 0;
  let names = "";
  for (const e of evs) {
    switch (e.type) {
      case "add": {
        acc = acc + e.n;
        break;
      }
      case "reset":
        acc = 0;
        break;
      case "name":
        names = \`\${names}\${e.who}/\`;
        break;
    }
  }
  let log = "";
  for (const t of ["12", "x", "-3", "40"]) {
    const r = parsePos(t);
    if (r.kind === "ok") {
      log = \`\${log}ok\${r.value};\`;
    } else {
      log = \`\${log}\${r.error};\`;
    }
  }
  const fb = firstBig([1, 5, 9], 4);
  const nb = firstBig([1, 2], 4);
  const label = shapes[2];
  let lt = "";
  if (label.kind === "some") {
    const v = label.value;
    if (v.kind === "label") {
      lt = v.text;
    }
  }
  const same = equals(shapes[1], some({ kind: "rect", w: 3, h: 4 }));
  const colors: Color[] = ["blue", "red", "green"];
  const hexes = colors.map((c) => hex(c)).join("");
  const bad = json.parse("{oops");
  let badText = "";
  if (bad.kind === "err") {
    badText = bad.error;
  }
  const good = json.parse("{\\"b\\":[1,2.5,\\"x\\",null,true],\\"a\\":{}}");
  let goodText = "";
  if (good.kind === "ok") {
    goodText = json.stringify(good.value);
  }
  const text = \`\${hexes}|\${badText}|\${goodText}|\${total}|\${acc}|\${names}|\${log}|\${unwrapOr(fb, -1)}|\${unwrapOr(nb, -1)}|\${lt}|\${same}|\${json.stringify(json.encode(shapes))}\`;
  let h = 7;
  for (const c of str.chars(text)) {
    h = (h * 31 + str.compare(c, "a") + str.len(c) + 3) % 1000000007;
  }
  return h;
}
`,
  },
  capabilities: {
    "main.mmx.ts": `type Pair<A, B> = { first: A; second: B };
type Box<T> = { items: T[]; label: string };

function pair<A, B>(a: A, b: B): Pair<A, B> {
  return { first: a, second: b };
}

function swap<A, B>(p: Pair<A, B>): Pair<B, A> {
  return { first: p.second, second: p.first };
}

function firstOr<T>(xs: T[], d: T): T {
  return unwrapOr(xs[0], d);
}

function boxed<T>(xs: T[], label: string): Box<T> {
  return { items: xs, label };
}

function describe(fs: Fs, path: string): string {
  const r = fs.readText(path);
  switch (r.kind) {
    case "ok":
      return \`\${path}=\${r.value}\`;
    case "err":
      return \`\${path}!\${r.error}\`;
  }
}

export function main(cli: Cli, fs: Fs, rand: Rand, clock: Clock): Exit {
  const p = pair("x", 3);
  const q = swap(p);
  const nums = boxed([3, 1, 2], "n");
  const words = boxed(["b", "a"], "w");
  const empty: int[] = [];
  const f = firstOr(nums.items, 0) + firstOr(empty, 9);
  const w = firstOr(words.items, "?");
  const written = fs.writeText("data/out.txt", \`\${q.first}-\${q.second}-\${f}-\${w}\`);
  let wn = -1;
  if (written.kind === "ok") {
    wn = written.value;
  }
  const w2 = fs.writeText("data/sub/z.txt", "héllo");
  const listed = fs.listFiles("data");
  let files = "";
  if (listed.kind === "ok") {
    files = listed.value.join(",");
  }
  const id = rand.uuid();
  const parts = id.split("-").map((x) => str.len(x));
  const t0 = clock.nowMs();
  const sane = t0 > 1700000000000 && clock.nowMs() >= t0 && id !== rand.uuid();
  const lines = [
    \`uuid \${parts.map((n) => \`\${n}\`).join(".")} \${str.slice(id, 14, 15)} \${sane}\`,
    describe(fs, "data/out.txt"),
    describe(fs, "data/sub/z.txt"),
    describe(fs, "data/missing.txt"),
    describe(fs, "../escape.txt"),
    \`wrote \${wn} \${w2.kind}\`,
    \`files \${files}\`,
    \`args \${cli.args.join(" ")}\`,
    \`flags \${map.keys(cli.flags).join(",")} mode=\${unwrapOr(cli.flags.get("mode"), "-")} n=\${unwrapOr(cli.flags.get("n"), "-")}\`,
    \`\${nums.label}\${words.label} \${equals(swap(q), p)}\`,
  ];
  return { code: 0, stdout: \`\${lines.join("\\n")}\\n\`, stderr: "" };
}
`,
  },
  reuse: {
    "main.mmx.ts": `type P = { x: int; y: int; name: string };
type Q = { a: int; b: int; label: string };
type Acc = { total: int; seen: string[] };

function step(p: P): P {
  return { x: p.x + 1, y: p.y * 2 % 97, name: p.name };
}

function flip(p: P): Q {
  return { a: p.y, b: p.x, label: \`\${p.name}!\` };
}

export function main(): int {
  let p: P = { x: 0, y: 1, name: "p" };
  for (let i = 0; i < 1000; i++) {
    p = step(p);
  }
  let r: P = { x: 0, y: 3, name: "r" };
  for (let i = 0; i < 500; i++) {
    r = { x: r.x + i, y: r.y, name: r.name };
  }
  const keep = r;
  r = { ...r, x: 7 };
  const q = flip(p);
  let acc: Acc = { total: 0, seen: [] };
  for (const w of ["a", "b", "a", "c"]) {
    acc = { ...acc, total: acc.total + 1, seen: [...acc.seen, w] };
  }
  let counts = map.empty<string, int>();
  for (let i = 0; i < 300; i++) {
    const k = \`k\${i % 7}\`;
    counts = map.set(counts, k, unwrapOr(counts.get(k), 0) + i);
  }
  let xs: int[] = [];
  for (let i = 0; i < 200; i++) {
    xs = [...xs, i * i];
  }
  const ys = list.set(xs, 3, -1);
  const text = \`\${p.x},\${p.y}|\${r.x},\${keep.x}|\${q.a},\${q.b},\${q.label}|\${acc.total},\${acc.seen.join("")}|\${map.values(counts).map((n) => \`\${n}\`).join(",")}|\${xs.length},\${unwrapOr(xs[3], 0)},\${unwrapOr(list.get(unwrapOr(ys, xs), 3), 0)}\`;
  let h = 1;
  for (const c of str.chars(text)) {
    h = (h * 37 + str.compare(c, "5") + 2) % 1000000007;
  }
  return h;
}
`,
  },
  regexDb: {
    "main.mmx.ts": `type Tag = { kind: "plain" } | { kind: "color"; hex: string };
type Note = { id: string; title: string; votes: int; price: decimal; tags: string[]; tag: Tag; seen: Option<int> };

function show(n: Note): string {
  const tag = n.tag;
  let t = "-";
  if (tag.kind === "color") {
    t = tag.hex;
  }
  return \`\${n.id}:\${n.title}:\${n.votes}:\${dec.toString(n.price)}:\${n.tags.join("+")}:\${t}:\${unwrapOr(n.seen, -1)}\`;
}

export function main(cli: Cli, db: Db): Exit {
  const notes: Table<Note> = table("notes");
  const a: Note = { id: "b2", title: "Ünïcode ✓", votes: 3, price: dec.lit("19.990"), tags: ["x", "y"], tag: { kind: "color", hex: "#f00" }, seen: some(4) };
  const b: Note = { id: "a1", title: "plain", votes: 0, price: dec.fromInt(2), tags: [], tag: { kind: "plain" }, seen: none() };
  const r1 = db.insert(notes, a);
  const r2 = db.insert(notes, b);
  const dup = db.insert(notes, b);
  const up = db.update(notes, { ...b, votes: 9 });
  const missing = db.update(notes, { ...b, id: "zz" });
  const got = db.get(notes, "b2");
  const none1 = db.get(notes, "nope");
  const all = db.all(notes).map((n) => show(n));
  let gotText = "";
  if (got.kind === "some") {
    gotText = show(got.value);
  }
  const words = "one, two;three  four".split(/[,; ]+/);
  const caps = "a1b22c".split(/(\\d+)/);
  const empty = "abc".split(/(?:)/);
  const look = "price: 42 USD".split(/(?<=\\d) (?=[A-Z])/);
  const tests = [/^\\d+$/.test("123"), /^\\d+$/.test("12a"), /colou?r/.test("my color"), /(?<!x)y/.test("xy"), /\\bcat\\b/.test("a cat!")];
  const lines = [
    \`\${r1.kind} \${r2.kind} \${json.stringify(json.encode(dup))} \${up.kind} \${json.stringify(json.encode(missing))}\`,
    gotText,
    none1.kind,
    all.join(" | "),
    words.join("/"),
    caps.join("/"),
    empty.join("/"),
    look.join("/"),
    tests.map((x) => \`\${x}\`).join(","),
    \`\${"".split(/x/).length} \${"".split(/(?:)/).length}\`,
  ];
  return { code: 0, stdout: \`\${lines.join("\\n")}\\n\`, stderr: "" };
}
`,
  },
  imports: {
    "lib/money.mmx.ts": `export type Money = { units: int; scale: int };
export const ZERO: Money = { units: 0, scale: 2 };
export function plus(a: Money, b: Money): Money {
  return { units: a.units + b.units, scale: a.scale };
}
`,
    "main.mmx.ts": `import { Money, ZERO, plus } from "./lib/money.mmx.ts";

export function main(): int {
  let sum: Money = ZERO;
  for (let i = 1; i < 11; i++) {
    sum = plus(sum, { units: i * 125, scale: 2 });
  }
  return sum.units;
}
`,
  },
};

// Command-line arguments given to both runs, by program name.
const ARGS: Readonly<Record<string, readonly string[]>> = {
  capabilities: ["in.txt", "--mode=fast", "--n", "3", "out", "--mode", "slow"],
};

// How many times a program's heap values are updated in place instead of copied, by name.
// reuse: 1000 `step(p)` + 500 `r = { x: r.x + i, ... }` (dying record's memory) + 300 `map.set`
// + 200 `[...xs, x]` + 15 from the `acc` spreads and array building. `keep` and `flip(p)` share
// their record, so those are copied, not reused.
const REUSED: Readonly<Record<string, number>> = { reuse: 2015 };

async function runNative(exe: string, cwd: string, args: readonly string[]) {
  const proc = Bun.spawn([exe, ...args], {
    cwd,
    stdout: "pipe",
    stderr: "pipe",
    env: { ...process.env, MMX_LEAK_CHECK: "1" },
  });
  const [stdout, stderr, exitCode] = await Promise.all([
    new Response(proc.stdout).text(),
    new Response(proc.stderr).text(),
    proc.exited,
  ]);
  return { stdout, stderr, exitCode };
}

for (const [name, files] of Object.entries(PROGRAMS)) {
  test(`native output matches TS output: ${name}`, async () => {
    const dir = resolve(DIR, name);
    resetDir(dir);
    for (const [rel, src] of Object.entries(files)) {
      mkdirSync(dirname(resolve(dir, rel)), { recursive: true });
      writeFileSync(resolve(dir, rel), src, "utf8");
    }
    const main = resolve(dir, "main.mmx.ts");
    const args = ARGS[name] ?? [];
    const ts = await runProc([MMX_BIN, "run", main, ...args], dir);
    const build = await runProc(
      [MMX_BIN, "build", "--target", "native", main, "--out", "bin"],
      dir,
    );
    expect(build.stderr).toBe("");
    expect(build.exitCode).toBe(0);
    const native = await runNative(resolve(dir, build.stdout.trim()), dir, args);
    expect(native.stdout).toBe(ts.stdout);
    expect(native.exitCode).toBe(ts.exitCode);
    if (ts.exitCode === 0) {
      expect(native.stderr).toMatch(/^mmx: live objects: 0\nmmx: reused: \d+\n$/);
      const reused = REUSED[name];
      if (reused !== undefined) {
        expect(native.stderr).toContain(`mmx: reused: ${reused}\n`);
      }
    } else {
      expect(native.stderr).toBe(ts.stderr);
    }
  }, 120_000);
}

test("native build refuses what it does not cover, with the location", async () => {
  const dir = resolve(DIR, "unsupported");
  resetDir(dir);
  const main = resolve(dir, "main.mmx.ts");
  writeFileSync(
    main,
    "export function main(): boolean {\n  const c = assertTrue(true);\n  return c.ok;\n}\n",
  );
  const build = await runProc([MMX_BIN, "build", "--target", "native", main, "--out", "bin"], dir);
  expect(build.exitCode).toBe(1);
  expect(build.stderr).toContain("main.mmx.ts:2:13: 네이티브 출력은 아직");
}, 60_000);

const NET_PROGRAM = `function line(net: Net, url: string): string {
  const r = net.get(url);
  switch (r.kind) {
    case "ok":
      return \`\${r.value.status} \${r.value.body}\`;
    case "err":
      return r.error;
  }
}

export function main(cli: Cli, net: Net): Exit {
  const base = unwrapOr(cli.args[0], "");
  const urls = [\`\${base}/ok\`, \`\${base}/missing\`, \`\${base}/moved\`, "ftp://example.com/", "not a url", "http://127.0.0.1:1/"];
  return { code: 0, stdout: \`\${urls.map((u) => line(net, u)).join("\\n")}\\n\`, stderr: "" };
}
`;

test("native net.get matches TS against a local server", async () => {
  const server = Bun.serve({
    port: 0,
    fetch(req) {
      const path = new URL(req.url).pathname;
      if (path === "/ok") {
        return new Response("héllo ✓");
      }
      if (path === "/moved") {
        return Response.redirect("/ok", 302);
      }
      return new Response("nope", { status: 404 });
    },
  });
  try {
    const dir = resolve(DIR, "net");
    resetDir(dir);
    const main = resolve(dir, "main.mmx.ts");
    writeFileSync(main, NET_PROGRAM, "utf8");
    const base = `http://127.0.0.1:${server.port}`;
    const ts = await runProc([MMX_BIN, "run", main, base], dir);
    const build = await runProc(
      [MMX_BIN, "build", "--target", "native", main, "--out", "bin"],
      dir,
    );
    expect(build.stderr).toBe("");
    const native = await runNative(resolve(dir, build.stdout.trim()), dir, [base]);
    expect(ts.stdout).toContain("200 héllo ✓");
    expect(native.stdout).toBe(ts.stdout);
    expect(native.exitCode).toBe(0);
    expect(native.stderr).toMatch(/^mmx: live objects: 0\nmmx: reused: \d+\n$/);
  } finally {
    server.stop(true);
  }
}, 120_000);
