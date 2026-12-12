// import/export end to end: a 3-file program builds to strict-tsc-clean TS and runs under Bun.
import { expect, test } from "bun:test";
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { MMX_BIN, buildMmx } from "../../benchmarks/ai-authoring/harness/adapter-mmx.ts";
import {
  REPO_ROOT,
  TMP_ROOT,
  resetDir,
  runProc,
} from "../../benchmarks/ai-authoring/harness/util.ts";

const SRC = resolve(TMP_ROOT, "mmx-modules/src");
const OUT = resolve(TMP_ROOT, "mmx-modules/out");

const FILES: Record<string, string> = {
  "app/main.mmx.ts": `import { Item, priced } from "./shop/price.mmx.ts";
import { MAX } from "./shop/limits.mmx.ts";
type Item2 = { label: string };
export function main(cli: Cli, fs: Fs): Exit {
  const item: Item = { name: unwrapOr(cli.args[0], "pen"), cents: 120 };
  const p = priced(item, 3);
  const tag: Item2 = { label: p.label };
  return { code: 0, stdout: \`\${tag.label} \${p.total} max=\${MAX}\\n\`, stderr: "" };
}
`,
  "app/shop/price.mmx.ts": `import { MAX } from "./limits.mmx.ts";
export type Item = { name: string; cents: int };
export type Priced = { label: string; total: int };
export function priced(item: Item, qty: int): Priced {
  const n = qty > MAX ? MAX : qty;
  return { label: item.name, total: item.cents * n };
}
`,
  "app/shop/limits.mmx.ts": "export const MAX = 5;\n",
};

test("a multi-file program builds, passes strict tsc and runs", async () => {
  resetDir(SRC);
  for (const [rel, text] of Object.entries(FILES)) {
    const p = resolve(SRC, rel);
    mkdirSync(dirname(p), { recursive: true });
    writeFileSync(p, text, "utf8");
  }
  const entry = resolve(SRC, "app/main.mmx.ts");
  expect(await buildMmx([entry], OUT)).toEqual([]);
  const run = await runProc([MMX_BIN, "run", entry, "box"], REPO_ROOT);
  expect(run.stderr).toBe("");
  expect(run.stdout).toBe("box 360 max=5\n");
  expect(run.exitCode).toBe(0);
}, 120_000);
