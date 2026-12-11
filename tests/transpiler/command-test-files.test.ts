import { describe, expect, test } from "bun:test";
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { buildProject } from "../../src/transpiler/index.ts";

// A command contract test may seed several files (`tests[].files`). Each seeded file used to emit
// the same `const seedAbs_<test id>`, so two or more files made the generated test file fail to
// compile (TS2451: Cannot redeclare block-scoped variable).

const FILES: Record<string, unknown> = {
  "ir/models/seed.mmx.json": {
    schema_version: "0.1",
    kind: "model",
    domain: "seed",
    env: [
      { name: "DATABASE_URL", type: "string", required: true },
      { name: "WORKSPACE_DIR", type: "string", required: true },
    ],
    capabilities: [
      { id: "main_db", type: "sqlite", url: { $env: "DATABASE_URL" } },
      { id: "workspace", type: "fs", url: { $env: "WORKSPACE_DIR" } },
    ],
  },
  "ir/commands/count.mmx.json": {
    schema_version: "0.1",
    kind: "command",
    id: "count",
    uses: ["ir/models/seed.mmx.json"],
    cli: { name: "count" },
    steps: [
      { id: "listed", op: "fs_list", capability: "workspace", path: "'src'", recursive: true },
      {
        id: "done",
        op: "return",
        exit_code: 0,
        body: { count: "arr.len(steps.listed)" },
      },
    ],
    tests: [
      {
        id: "three_files",
        files: { "src/a.txt": "a", "src/b.txt": "b", "src/sub/c.txt": "c" },
        expect: { exit_code: 0, json_equals: { count: 3 } },
      },
    ],
  },
};

describe("command contract tests", () => {
  test("a test case may seed several files", async () => {
    const dir = resolve(process.cwd(), ".mmx-tmp/command-test-files");
    rmSync(dir, { recursive: true, force: true });
    for (const [rel, doc] of Object.entries(FILES)) {
      mkdirSync(join(dir, rel, ".."), { recursive: true });
      writeFileSync(join(dir, rel), JSON.stringify(doc, null, 2), "utf8");
    }
    const built = await buildProject(dir);
    expect(built.exitCode).toBe(0);
    const proc = Bun.spawn(["bun", "run", "src/cli/index.ts", "test", dir], {
      stdout: "pipe",
      stderr: "pipe",
    });
    expect(await proc.exited).toBe(0);
  }, 120000);
});
