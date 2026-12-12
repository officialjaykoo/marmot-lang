// User generics end to end: generic functions and aliases build to strict-tsc-clean TS and run.
import { expect, test } from "bun:test";
import { writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { MMX_BIN, buildMmx } from "../../benchmarks/ai-authoring/harness/adapter-mmx.ts";
import {
  REPO_ROOT,
  TMP_ROOT,
  resetDir,
  runProc,
} from "../../benchmarks/ai-authoring/harness/util.ts";

const DIR = resolve(TMP_ROOT, "mmx-generics");

const SRC = `type Pair<A, B> = { first: A; second: B };
type Tree<T> = { kind: "leaf"; value: T } | { kind: "pair"; left: T; right: T };
function swap<A, B>(p: Pair<A, B>): Pair<B, A> {
  return { first: p.second, second: p.first };
}
function leaves<T>(t: Tree<T>): T[] {
  switch (t.kind) {
    case "leaf":
      return [t.value];
    case "pair":
      return [t.left, t.right];
  }
}
function firstOr<T>(xs: T[], fallback: T): T {
  return unwrapOr(xs[0], fallback);
}
export function main(cli: Cli, fs: Fs): Exit {
  const p = swap({ first: 1, second: "one" });
  const t: Tree<string> = { kind: "pair", left: "a", right: "b" };
  const ls = leaves(t);
  const n = firstOr<int>([], 7);
  const out = json.encode({ p, ls, n });
  return { code: 0, stdout: \`\${json.stringify(out)}\\n\`, stderr: "" };
}
`;

test("generic functions and aliases build and run", async () => {
  resetDir(DIR);
  const file = resolve(DIR, "gen.mmx.ts");
  writeFileSync(file, SRC, "utf8");
  expect(await buildMmx([file], resolve(DIR, "out"))).toEqual([]);
  const run = await runProc([MMX_BIN, "run", file], REPO_ROOT);
  expect(run.stderr).toBe("");
  expect(JSON.parse(run.stdout)).toEqual({
    p: { first: "one", second: 1 },
    ls: ["a", "b"],
    n: 7,
  });
}, 120_000);
