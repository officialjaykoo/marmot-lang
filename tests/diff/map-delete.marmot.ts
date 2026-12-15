// `Map.delete` leaves the order of the other keys alone, re-adding a deleted key puts it last,
// and many deletes stay cheap (the second part would take minutes if each delete was O(n)).
export function main(cli: Cli): Exit {
  let out = "";
  const m = new Map<string, number>();
  for (let i = 0; i < 10; i++) m.set("k" + i, i);
  m.delete("k3");
  m.delete("k0");
  m.delete("nope");
  out += `${m.size} ${[...m.keys()].join(",")} ${m.get("k3")} ${m.get("k4")} ${m.has("k0")}\n`;
  m.set("k3", 33);
  m.set("k5", 55);
  for (const k of m.keys()) out += `${k}=${m.get(k)},`;
  out += "\n";
  m.delete("k9");
  m.delete("k3");
  m.set("k0", 100);
  out += `${m.size} ${[...m.values()].join(",")}\n`;

  const n = new Map<number, string>();
  const big = 200000;
  for (let i = 0; i < big; i++) n.set(i, "v" + i);
  for (let i = 0; i < big; i += 2) n.delete(i);
  out += `${n.size} ${n.get(1)} ${n.get(2)} ${n.get(big - 1)}\n`;
  for (let i = 0; i < big; i += 4) n.set(i, "w" + i);
  let first = "";
  let count = 0;
  for (const [k, v] of n) {
    if (count < 3) first += `${k}:${v} `;
    count++;
  }
  out += `${count} ${first}\n`;
  for (let i = 1; i < big; i += 2) n.delete(i);
  out += `${n.size} ${[...n.keys()].slice(0, 4).join(",")}\n`;
  for (let i = 0; i < big; i += 4) n.delete(i);
  out += `${n.size} ${[...n.keys()].length}\n`;

  const shared = new Map<string, string[]>();
  shared.set("a", ["1"]);
  shared.set("b", ["2"]);
  shared.set("c", ["3"]);
  shared.delete("b");
  shared.set("d", ["4"]);
  shared.delete("a");
  out += `${[...shared.keys()].join("")} ${shared.get("b")?.join("") ?? "-"} ${shared.get("c")?.join("")} ${[...shared.values()].map((x) => x.join("")).join("")}\n`;
  return { code: 0, stdout: out, stderr: "" };
}
