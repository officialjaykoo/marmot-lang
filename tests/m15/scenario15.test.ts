import { describe, expect, test } from "bun:test";
import { cpSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync } from "node:fs";
import { join, resolve } from "node:path";
import { buildProject } from "../../src/transpiler/index.ts";
import { verifyProject } from "../../src/verifier/index.ts";

function readTree(root: string, rel = ""): Record<string, string> {
  const out: Record<string, string> = {};
  for (const name of readdirSync(join(root, rel)).sort()) {
    const sub = rel === "" ? name : `${rel}/${name}`;
    if (statSync(join(root, sub)).isDirectory()) {
      Object.assign(out, readTree(root, sub));
    } else {
      out[sub] = readFileSync(join(root, sub), "utf8");
    }
  }
  return out;
}

describe("M15 reference fixture", () => {
  test("scenario15_file_tools: a file tool split across several modules", async () => {
    const dir = resolve(process.cwd(), ".mmx-tmp/m15-file-tools");
    rmSync(dir, { recursive: true, force: true });
    mkdirSync(dir, { recursive: true });
    cpSync(resolve(process.cwd(), "fixtures/scenario15_file_tools"), dir, { recursive: true });

    const report = await verifyProject(dir);
    expect(report.diagnostics).toEqual([]);

    const first = await buildProject(dir);
    expect(first.exitCode).toBe(0);
    const before = readTree(join(dir, "generated"));
    expect(Object.keys(before).length).toBeGreaterThan(0);

    const second = await buildProject(dir);
    expect(second.exitCode).toBe(0);
    expect(readTree(join(dir, "generated"))).toEqual(before);

    const testProc = Bun.spawn(["bun", "run", "src/cli/index.ts", "test", dir], {
      stdout: "pipe",
      stderr: "pipe",
    });
    expect(await testProc.exited).toBe(0);
  }, 120000);
});
