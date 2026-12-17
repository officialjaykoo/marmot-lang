// `VecDeque`, `BinaryHeap`, `BTreeMap` (Rust names).

type Job = { name: string; cost: int };

function drain(q: VecDeque<string>): string[] {
  let d = q.clone();
  const out: string[] = [];
  const n = d.length;
  for (let i = 0; i < n; i++) {
    const x = d.popFront();
    if (x !== undefined) {
      out.push(x);
    }
  }
  return out;
}

function or(x: string | undefined): string {
  return x ?? "-";
}

function entries(es: [string, int][]): string {
  return es.map((e) => `${e[0]}=${e[1]}`).join(",");
}

// `for...of`: a VecDeque front to back, a BTreeMap as [key, value] in key order, a BinaryHeap as
// [key, item] in pop order; the loop goes over what the collection held when it started
function iterated(): string {
  let d = new VecDeque<string>();
  d.pushBack("b");
  d.pushFront("a");
  d.pushBack("c");
  let m = new BTreeMap<string, int>();
  m.set("z", 1);
  m.set("a", 2);
  let h = new BinaryHeap<string>();
  h.push(1, "low");
  h.push(5, "high");
  h.push(5, "high2");
  h.push(-2, "neg");
  const parts: string[] = [];
  for (const x of d) {
    parts.push(x);
    d.pushBack(x + "!");
  }
  for (const [k, v] of m) parts.push(`${k}=${v}`);
  for (const e of m) parts.push(`${e[0]}:${e[1]}`);
  for (const [key, item] of h) parts.push(`${key}/${item}`);
  const pairs: [string, int][] = [["p", 1], ["q", 2]];
  for (const [a, b] of pairs) parts.push(`${a}${b}`);
  return `${parts.join(" ")} ${d.length} ${h.length}`;
}

export function main(cli: Cli): Exit {
  const out: string[] = [];
  // deque
  let d = new VecDeque<string>();
  d.pushBack("b");
  d.pushBack("c");
  d.pushFront("a");
  const keep = d.clone();
  d.pushBack("d");
  out.push(`${d.length} ${keep.length} ${d.toVec().join(",")} ${or(d.get(1))} ${or(d.get(9))} ${or(d.get(-1))}`);
  const first = d.popFront();
  const last = d.popBack();
  out.push(`${or(first)} ${or(last)} ${or(d.front())} ${or(d.back())} ${drain(d).join("")} ${d.length}`);
  d.clear();
  out.push(`${d.length} ${or(d.front())} ${or(d.back())}`);
  d.popBack();
  out.push(`${d.length}`);

  // `?? default` on scalar elements makes no Option
  let di = new VecDeque<int>();
  di.pushBack(5);
  di.pushBack(6);
  out.push(`${di.front() ?? -1} ${di.back() ?? -1} ${di.get(1) ?? -1} ${di.get(3) ?? -1} ${di.get(-1) ?? -1}`);
  di.clear();
  out.push(`${di.front() ?? -1} ${di.back() ?? -1}`);

  // heap: largest key first, equal keys in the order pushed
  let h = new BinaryHeap<Job>();
  h.push(2, { name: "two", cost: 2 });
  h.push(5, { name: "five", cost: 5 });
  h.push(5, { name: "five-b", cost: 6 });
  h.push(-1, { name: "neg", cost: 0 });
  const names: string[] = [];
  const total = h.length;
  for (let i = 0; i < total; i++) {
    const top = h.pop();
    if (top !== undefined) {
      names.push(`${top[1].name}:${top[0]}`);
    }
  }
  out.push(`${names.join(" ")} ${h.peek() === undefined}`);

  // sorted map with string keys in UTF-16 order
  let m = new BTreeMap<string, int>();
  m.set("pear", 3);
  m.set("apple", 1);
  m.set("fig", 2);
  m.set("apple", 10);
  m.set("😀", 7);
  m.set("～", 8);
  out.push(`${m.length} ${m.keys().join(",")} ${m.values().map((x) => `${x}`).join(",")} ${m.get("apple") ?? -1} ${m.has("kiwi")}`);
  const fe = m.firstEntry();
  const le = m.lastEntry();
  out.push(`${fe === undefined ? "-" : fe[0]} ${le === undefined ? "-" : le[0]}`);
  out.push(entries(m.range("b", "g")));
  m.delete("fig");
  m.delete("nothing");
  const lo = m.popFirst();
  out.push(`${lo === undefined ? "-" : lo[0]} ${m.length} ${entries(m.entries())}`);

  // numbers: -0 and 0 are one key
  let n = new BTreeMap<number, string>();
  n.set(3, "c");
  n.set(-0, "z");
  n.set(0, "zero");
  n.set(-2.5, "neg");
  out.push(`${n.keys().map((k) => `${k}`).join(",")} ${n.get(0) ?? "-"} ${n.get(-0) ?? "-"} ${n.get(1) ?? "-"}`);

  // value semantics: a copy is not changed by later changes
  let a = new BTreeMap<int, string>();
  a.set(1, "x");
  const b = a.clone();
  a.set(2, "y");
  out.push(`${a.length} ${b.length}`);
  let big = new BinaryHeap<int>();
  for (let j = 0; j < 1000; j++) {
    big.push((j * 7919) % 1009, j);
  }
  let sum = 0;
  let prev = 99999;
  let ordered = true;
  for (let i = 0; i < 1000; i++) {
    const t = big.pop();
    if (t !== undefined) {
      if (t[0] > prev) {
        ordered = false;
      }
      prev = t[0];
      sum += t[1];
    }
  }
  out.push(`${sum} ${ordered}`);
  out.push(iterated());
  return { code: 0, stdout: out.join("\n") + "\n", stderr: "" };
}
