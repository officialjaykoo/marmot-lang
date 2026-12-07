import { describe, expect, test } from "bun:test";
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { runInitCommand } from "../../src/cli/commands/init.ts";
import { buildProject } from "../../src/transpiler/index.ts";

describe("Milestone 5: mmx init and custom/ isolation", () => {
  test("mmx init scaffolds strict project files and custom/ sample", async () => {
    const dir = resolve(process.cwd(), ".mmx-tmp/m5-init");
    rmSync(dir, { recursive: true, force: true });
    mkdirSync(dir, { recursive: true });

    try {
      const code = await runInitCommand(dir, { name: "sample-service" });
      expect(code).toBe(0);
      expect(existsSync(resolve(dir, "marmot.config.json"))).toBe(true);
      expect(existsSync(resolve(dir, "package.json"))).toBe(true);
      expect(existsSync(resolve(dir, ".gitignore"))).toBe(true);
      expect(existsSync(resolve(dir, "mmx.lock.json"))).toBe(true);
      expect(existsSync(resolve(dir, "tsconfig.json"))).toBe(true);
      expect(existsSync(resolve(dir, "biome.json"))).toBe(true);
      expect(existsSync(resolve(dir, "custom/sample.ts"))).toBe(true);
      expect(existsSync(resolve(dir, "ir/models"))).toBe(true);
      expect(existsSync(resolve(dir, "ir/endpoints"))).toBe(true);
      expect(existsSync(resolve(dir, "ir/jobs"))).toBe(true);

      const tsconfig = JSON.parse(readFileSync(resolve(dir, "tsconfig.json"), "utf8")) as {
        compilerOptions: Record<string, unknown>;
      };
      expect(tsconfig.compilerOptions.strict).toBe(true);
      expect(tsconfig.compilerOptions.noUncheckedIndexedAccess).toBe(true);
      expect(tsconfig.compilerOptions.exactOptionalPropertyTypes).toBe(true);
      expect(tsconfig.compilerOptions.noImplicitReturns).toBe(true);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test("rejects forbidden I/O, globals, any, and type assertions inside custom/", async () => {
    const dir = resolve(process.cwd(), ".mmx-tmp/m5-custom-guard");
    rmSync(dir, { recursive: true, force: true });
    mkdirSync(resolve(dir, "ir/models"), { recursive: true });
    mkdirSync(resolve(dir, "ir/endpoints"), { recursive: true });
    mkdirSync(resolve(dir, "custom"), { recursive: true });

    try {
      writeFileSync(
        resolve(dir, "ir/models/m.mmx.json"),
        JSON.stringify({ schema_version: "0.1", kind: "model", domain: "test_dom" }),
      );
      writeFileSync(
        resolve(dir, "ir/endpoints/ep.mmx.json"),
        JSON.stringify({
          schema_version: "0.1",
          kind: "endpoint",
          id: "ep_custom",
          uses: ["ir/models/m.mmx.json"],
          route: { method: "GET", path: "/ep" },
          output: { "200": { val: { type: "string" } } },
          steps: [
            {
              id: "call_c",
              op: "custom_call",
              module: "bad_mod",
              fn: "compute",
              args: {},
              returns: "string",
            },
            { id: "done", op: "return", status: 200, body: { val: "steps.call_c" } },
          ],
        }),
      );

      // 1. Forbidden 'fetch' global in custom/
      writeFileSync(
        resolve(dir, "custom/bad_mod.ts"),
        "export async function compute() { await fetch('https://evil.test'); return 'x'; }\n",
      );
      const resFetch = await buildProject(dir);
      expect(resFetch.exitCode).toBe(3);

      // 2. Forbidden 'as' cast in custom/
      writeFileSync(
        resolve(dir, "custom/bad_mod.ts"),
        "export function compute() { const x = 'ok' as string; return x; }\n",
      );
      const resCast = await buildProject(dir);
      expect(resCast.exitCode).toBe(3);

      // 3. Valid pure function passes
      writeFileSync(
        resolve(dir, "custom/bad_mod.ts"),
        "export function compute(_args: Record<string, never>): string { return 'ok'; }\n",
      );
      const resOk = await buildProject(dir);
      expect(resOk.exitCode).toBe(0);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  }, 25000);
});
