import { describe, expect, test } from "bun:test";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { loadMmxProject } from "../../src/ir/loader.ts";

describe("MMX-IR multi-file loader", () => {
  test("loads scenario1_transfer and resolves uses dependencies with forward-slash paths", async () => {
    const project = await loadMmxProject("fixtures/scenario1_transfer");
    expect(project.errors).toHaveLength(0);
    expect(project.files.size).toBe(2);

    const endpointFile = project.files.get("ir/endpoints/transfer_funds.mmx.json");
    expect(endpointFile).toBeDefined();
    expect(endpointFile?.resolvedUses).toEqual(["ir/models/banking.mmx.json"]);
  });

  test("reports missing uses file and cycle errors cleanly", async () => {
    const dir = mkdtempSync(join(tmpdir(), "mmx-loader-"));
    try {
      mkdirSync(join(dir, "ir/models"), { recursive: true });
      mkdirSync(join(dir, "ir/endpoints"), { recursive: true });
      writeFileSync(
        join(dir, "ir/models/a.mmx.json"),
        JSON.stringify({
          schema_version: "0.1",
          kind: "model",
          domain: "alpha",
          uses: ["ir/models/b.mmx.json"],
        }),
      );
      writeFileSync(
        join(dir, "ir/models/b.mmx.json"),
        JSON.stringify({
          schema_version: "0.1",
          kind: "model",
          domain: "beta",
          uses: ["ir/models/a.mmx.json"],
        }),
      );
      writeFileSync(
        join(dir, "ir/endpoints/ep.mmx.json"),
        JSON.stringify({
          schema_version: "0.1",
          kind: "endpoint",
          id: "ep",
          uses: ["ir/models/missing.mmx.json"],
          route: { method: "GET", path: "/ep" },
          output: { "200": { ok: { type: "boolean" } } },
          steps: [{ id: "done", op: "return", status: 200, body: { ok: "true" } }],
        }),
      );

      const project = await loadMmxProject(dir);
      expect(project.cycles.length).toBeGreaterThan(0);
      expect(project.missingUses.length).toBe(1);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});
