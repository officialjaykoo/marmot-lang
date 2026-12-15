export function main(cli: Cli): Exit {
  const m = new Map<string, number>();
  m.set("b", 2);
  m.set("a", 1);
  const ks = [...m.keys()];
  const vs = [...m.values()];
  let out = ks.join(",") + "|" + vs.join(",") + "|";
  for (const k of m.keys()) { out += k; }
  for (const v of m.values()) { out += v; }
  for (const [k, v] of m.entries()) { out += k + v; }
  out += "|" + [..."a😀b"].length + "|" + [..."xyz"].join("-");
  const xs = [3, 1, 2];
  out += "|" + xs.slice().sort((a, b) => a - b).join("") + "|" + [...xs].reverse().join("") + "|" + xs.join("") + "|" + xs.slice().length;
  return { code: 0, stdout: out + "\n", stderr: "" };
}
