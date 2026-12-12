// The 7 ai-authoring tasks, rewritten in MarmotLang (examples/*.mmx.ts), must pass the same
// judging cases as the reference solutions: `mmx build` → strict tsc → run every case.
// Needs the Rust compiler binary (`cargo build`, which `bun run check` runs first).
import { beforeAll, describe, expect, test } from "bun:test";
import { readdirSync } from "node:fs";
import { resolve } from "node:path";
import {
  buildMmx,
  mmxInstances,
  mmxStem,
} from "../../benchmarks/ai-authoring/harness/adapter-mmx.ts";
import { loadCases } from "../../benchmarks/ai-authoring/harness/prepare.ts";
import { runCases } from "../../benchmarks/ai-authoring/harness/run-cases.ts";
import { REPO_ROOT, TMP_ROOT } from "../../benchmarks/ai-authoring/harness/util.ts";

const EXAMPLES = resolve(REPO_ROOT, "examples");
const OUT = resolve(TMP_ROOT, "mmx-examples");
const files = readdirSync(EXAMPLES)
  .filter((f) => f.endsWith(".mmx.ts"))
  .sort()
  .map((f) => resolve(EXAMPLES, f));

describe("examples/*.mmx.ts pass the ai-authoring judging cases", () => {
  let buildErrors: string[] = [];

  beforeAll(async () => {
    buildErrors = await buildMmx(files, OUT);
  }, 120_000);

  test("there are 7 examples, and they build to strict-tsc-clean TS", () => {
    expect(files.length).toBe(7);
    expect(buildErrors).toEqual([]);
  });

  for (const file of files) {
    const stem = mmxStem(file);
    test(`${stem}: all judging cases pass`, async () => {
      expect(buildErrors).toEqual([]);
      const cases = await loadCases(stem);
      const summary = await runCases(
        {
          staticOk: true,
          staticErrors: 0,
          staticMessages: [],
          createInstance: mmxInstances(OUT, stem),
        },
        cases.cases,
      );
      expect(summary.failures).toEqual([]);
      expect(summary.total).toBeGreaterThan(0);
    }, 120_000);
  }
});
