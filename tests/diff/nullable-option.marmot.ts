// `T | null` and `T | undefined` of heap values (strings, records, arrays): the nullable layout
// (the value itself, or one shared missing value) must behave exactly as TS does.
type Node = { v: number; next: Node | null };
type Tree = { value: number; left: Tree | null; right: Tree | null };
type User = { name: string; email: string | null; tags: string[] | null; boss: User | null };

function push(head: Node | null, v: number): Node { return { v, next: head }; }
function len(n: Node | null): number { return n === null ? 0 : 1 + len(n.next); }
function sumList(n: Node | null): number { return n === null ? 0 : n.v + sumList(n.next); }
function build(d: number, v: number): Tree | null {
  if (d === 0) return null;
  return { value: v, left: build(d - 1, v * 2), right: build(d - 1, v * 2 + 1) };
}
function sum(t: Tree | null): number { return t === null ? 0 : t.value + sum(t.left) + sum(t.right); }
function depth(t: Tree | null): number { return t === null ? 0 : 1 + Math.max(depth(t.left), depth(t.right)); }
function label(u: User | null): string {
  if (u === null) return "nobody";
  const mail = u.email ?? "no mail";
  const tags = u.tags?.length ?? -1;
  const boss = u.boss?.name ?? "no boss";
  return `${u.name} <${mail}> tags=${tags} boss=${boss}`;
}
function firstLong(xs: string[]): string | undefined { return xs.find((x) => x.length > 3); }
function pick(m: Map<string, string[]>, k: string): string[] | undefined { return m.get(k); }

export function main(cli: Cli): Exit {
  let out = "";
  let list: Node | null = null;
  for (let i = 1; i <= 5; i++) list = push(list, i);
  out += `list ${len(list)} ${sumList(list)} ${len(null)}\n`;
  const t = build(6, 1);
  out += `tree ${sum(t)} ${depth(t)} ${sum(null)}\n`;
  const boss: User = { name: "Ann", email: "ann@x.io", tags: ["a", "b"], boss: null };
  const bob: User = { name: "Bob", email: null, tags: null, boss };
  out += label(boss) + "\n" + label(bob) + "\n" + label(null) + "\n";
  out += `${firstLong(["a", "bcd", "efghi"])} ${firstLong(["a"])} ${firstLong([]) ?? "none"}\n`;
  const m = new Map<string, string[]>();
  m.set("x", ["1", "2"]);
  out += `${pick(m, "x")?.join("+")} ${pick(m, "y")?.join("+")} ${(pick(m, "y") ?? ["d"]).length}\n`;
  const words = ["pear", "fig", "apple"];
  out += `${words.at(0)} ${words.at(-1)} ${words.at(7)} ${words[1]} ${words[9]}\n`;
  const e = "abc".at(1) ?? "?";
  const f = "abc".at(5) ?? "?";
  out += `${e}${f} ${"abc".at(5) === undefined}\n`;
  const names: (string | null)[] = ["u", null, "v"];
  let joined = "";
  for (const n of names) joined += n === null ? "-" : n;
  out += `${joined} ${names.map((n) => (n === null ? 0 : n.length)).join(",")}\n`;
  const users: User[] = [boss, bob];
  const withMail = users.filter((u) => u.email !== null).map((u) => u.name);
  out += `${withMail.join(",")} ${users.find((u) => u.boss !== null)?.name} ${users.find((u) => u.name === "Zed")?.name}\n`;
  const json = JSON.stringify({ a: bob.email, b: boss.email, c: bob.boss?.name });
  out += json + "\n";
  return { code: 0, stdout: out, stderr: "" };
}
