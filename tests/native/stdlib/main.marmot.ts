type Item = { name: string; qty: int };

function total(items: Item[]): int {
  return list.fold(items, 0, (acc: int, it: Item) => acc + it.qty);
}

export function main(cli: Cli, fs: Fs, net: Net): Exit {
  const words = "  alpha,베타,gamma ".trim().split(",");
  const head = str.sliceChars("한글abc", 1, 4);
  const items: Item[] = [{ name: "a", qty: 2 }, { name: "b", qty: 5 }];
  const doubled = list.map(items, (it: Item) => str.fromInt(it.qty * 2));
  const big = list.filter(items, (it: Item) => it.qty > 3);
  const second = list.get(words, 1);
  const replaced = list.set(words, 0, "ALPHA");
  const m = map.set(map.set(map.empty<string, int>(), "x", 1), "y", 2);
  const m2 = map.map(m, (k: string, v: int) => v * 10);
  const m3 = map.filter(m2, (k: string, v: int) => v > 10);
  const sum = map.fold(m, 0, (acc: int, k: string, v: int) => acc + v);
  const f = str.toFloat("2.5");
  const n = toInt("42");
  const w = fs.writeString("out/a.txt", words.join("|"));
  const r = fs.readToString("out/a.txt");
  const ls = fs.listFiles("out");
  const bad = net.get("ftp://x");
  const page = net.get(unwrapOr(cli.args[0], ""));
  let pv = "";
  if (page.kind === "ok") {
    pv = `${page.value.status}:${page.value.body}`;
  }
  let fv = 0.0;
  if (f.kind === "some") {
    fv = f.value;
  }
  let sv = "";
  if (second.kind === "some") {
    sv = second.value;
  }
  let rv = "";
  if (r.kind === "ok") {
    rv = r.value;
  }
  let lv: string[] = [];
  if (ls.kind === "ok") {
    lv = ls.value;
  }
  let rep: string[] = [];
  if (replaced.kind === "some") {
    rep = replaced.value;
  }
  let be = "";
  if (bad.kind === "err") {
    be = bad.error;
  }
  return {
    code: 0,
    stdout: `${head} ${total(items)} ${doubled.join(",")} ${big.length === 1} ${sv} ${rep.join("/")} ${map.keys(m3).join(",")} ${sum} ${str.fromFloat(fv * 2)} ${unwrapOr(n, 0) + 1} ${rv} ${lv.join(",")} ${be} ${pv}\n`,
    stderr: "",
  };
}
