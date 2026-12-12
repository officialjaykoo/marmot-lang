// Minimal standard library end to end: str, list, map, number conversion, Fs and Net.get.
import { expect, test } from "bun:test";
import { writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { MMX_BIN } from "../../benchmarks/ai-authoring/harness/adapter-mmx.ts";
import { TMP_ROOT, resetDir, runProc } from "../../benchmarks/ai-authoring/harness/util.ts";

const DIR = resolve(TMP_ROOT, "mmx-stdlib");

const SRC = `type Item = { name: string; qty: int };

function total(items: Item[]): int {
  return list.fold(items, 0, (acc: int, it: Item) => acc + it.qty);
}

export function main(cli: Cli, fs: Fs, net: Net): Exit {
  const words = "  alpha,베타,gamma ".trim().split(",");
  const head = str.slice("한글abc", 1, 4);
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
  const w = fs.writeText("out/a.txt", words.join("|"));
  const r = fs.readText("out/a.txt");
  const ls = fs.listFiles("out");
  const bad = net.get("ftp://x");
  const page = net.get(unwrapOr(cli.args[0], ""));
  let pv = "";
  if (page.kind === "ok") {
    pv = \`\${page.value.status}:\${page.value.body}\`;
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
    stdout: \`\${head} \${total(items)} \${doubled.join(",")} \${big.length === 1} \${sv} \${rep.join("/")} \${map.keys(m3).join(",")} \${sum} \${str.fromFloat(fv * 2)} \${unwrapOr(n, 0) + 1} \${rv} \${lv.join(",")} \${be} \${pv}\\n\`,
    stderr: "",
  };
}
`;

test("standard library functions run with their documented results", async () => {
  resetDir(DIR);
  const file = resolve(DIR, "main.mmx.ts");
  writeFileSync(file, SRC, "utf8");
  const server = Bun.serve({ port: 0, fetch: () => new Response("hello") });
  try {
    const run = await runProc([MMX_BIN, "run", file, `http://127.0.0.1:${server.port}/`], DIR);
    expect(run.stderr).toBe("");
    expect(run.stdout).toBe(
      "글ab 7 4,10 true 베타 ALPHA/베타/gamma y 3 5 43 alpha|베타|gamma a.txt INVALID_URL 200:hello\n",
    );
  } finally {
    server.stop(true);
  }
}, 120_000);
