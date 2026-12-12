import { describe, expect, test } from "bun:test";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { verifyProject } from "../../src/verifier/index.ts";

// S1.R R7: reading the result of a step that has `when` is a WARNING, docs/spec/06 5.2.

const MODEL = {
  schema_version: "0.1",
  kind: "model",
  domain: "s1rwhen",
  env: [{ name: "DATABASE_URL", type: "string", required: true }],
  capabilities: [{ id: "main_db", type: "sqlite", url: { $env: "DATABASE_URL" } }],
  errors: [{ code: "BAD", http_status: 400, message: "Bad" }],
};

function fnDoc(steps: unknown[]): unknown {
  return {
    schema_version: "0.1",
    kind: "fn",
    id: "pick",
    uses: ["ir/models/s1rwhen.mmx.json"],
    input: { n: { type: "int" } },
    output: { type: "json", schema: { v: { type: "int" } } },
    steps,
  };
}

async function run(steps: unknown[]) {
  const dir = mkdtempSync(join(tmpdir(), "mmx-s1r-when-"));
  try {
    const files: Record<string, unknown> = {
      "ir/models/s1rwhen.mmx.json": MODEL,
      "ir/fns/pick.mmx.json": fnDoc(steps),
    };
    for (const [rel, doc] of Object.entries(files)) {
      mkdirSync(join(dir, rel, ".."), { recursive: true });
      writeFileSync(join(dir, rel), JSON.stringify(doc, null, 2), "utf8");
    }
    return await verifyProject(dir);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

const maybe = { id: "maybe", op: "let", when: "input.n > 0", value: "input.n + 1" };

describe("S1.R R7: reading a step that may be skipped", () => {
  test("a read in return warns once, and the report stays ok", async () => {
    const report = await run([maybe, { id: "done", op: "return", body: { v: "steps.maybe" } }]);
    const warns = report.diagnostics.filter((d) => d.severity === "WARN");
    expect(report.diagnostics.filter((d) => d.severity === "ERROR")).toEqual([]);
    expect(warns).toHaveLength(1);
    expect(warns[0]?.code).toBe("MMX-E004");
    expect(warns[0]?.node_id).toBe("done");
    expect(warns[0]?.message).toContain("'steps.maybe'");
    expect(report.ok).toBe(true);
  });

  test("a reader with the identical when does not warn", async () => {
    const report = await run([
      maybe,
      { id: "next", op: "let", when: "input.n > 0", value: "steps.maybe + 1" },
      { id: "done", op: "return", body: { v: "input.n" } },
    ]);
    expect(report.diagnostics).toEqual([]);
  });

  test("a step without when does not warn", async () => {
    const report = await run([
      { id: "always", op: "let", value: "input.n + 1" },
      { id: "done", op: "return", body: { v: "steps.always" } },
    ]);
    expect(report.diagnostics).toEqual([]);
  });
});
