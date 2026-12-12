import { describe, expect, test } from "bun:test";
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { compareCodePoints } from "../../src/ir/ordering.ts";
import { buildProject } from "../../src/transpiler/index.ts";

// S1.R R1 (docs/spec/06 5.2): the 4 sorts inside generated programs use code point order.
// (File names avoid case-only differences so the test also runs on case-insensitive file systems.)

const MODEL = {
  schema_version: "0.1",
  kind: "model",
  domain: "s1rsort",
  env: [
    { name: "DATABASE_URL", type: "string", required: true },
    { name: "WORKSPACE_DIR", type: "string", required: true },
  ],
  capabilities: [
    { id: "main_db", type: "sqlite", url: { $env: "DATABASE_URL" } },
    { id: "workspace", type: "fs", url: { $env: "WORKSPACE_DIR" } },
  ],
  errors: [{ code: "NOT_FOUND", http_status: 404, message: "Not found" }],
  tables: [
    {
      id: "accounts",
      columns: { id: { type: "string", pk: true }, retries: { type: "int", nullable: false } },
    },
  ],
};

const LOCK = {
  schema_version: "0.1",
  kind: "endpoint",
  id: "lock_pair",
  uses: ["ir/models/s1rsort.mmx.json"],
  route: { method: "POST", path: "/lock" },
  input: { body: { a: { type: "string" }, b: { type: "string" } } },
  output: { "200": { ok: { type: "boolean" } } },
  steps: [
    {
      id: "tx",
      op: "transaction",
      capability: "main_db",
      steps: [
        {
          id: "lock_a",
          op: "db_get",
          capability: "main_db",
          table: "accounts",
          where: { id: "input.body.a" },
          lock: "for_update",
        },
        {
          id: "lock_b",
          op: "db_get",
          capability: "main_db",
          table: "accounts",
          where: { id: "input.body.b" },
          lock: "for_update",
        },
      ],
    },
    { id: "done", op: "return", status: 200, body: { ok: "true" } },
  ],
};

interface Runtime {
  arr: { sortAsc(items: readonly string[]): string[] };
  fsHelpers: {
    listFiles(root: string, relDir?: string, suffix?: string, recursive?: boolean): string[];
  };
  compareCodePoints(a: string, b: string): number;
}

async function build(name: string, files: Record<string, unknown>): Promise<string> {
  const dir = resolve(process.cwd(), `.mmx-tmp/${name}`);
  rmSync(dir, { recursive: true, force: true });
  const src = mkdtempSync(join(tmpdir(), "mmx-s1r-sort-"));
  for (const [rel, doc] of Object.entries(files)) {
    mkdirSync(join(src, rel, ".."), { recursive: true });
    writeFileSync(join(src, rel), JSON.stringify(doc, null, 2), "utf8");
  }
  cpSync(join(src, "ir"), join(dir, "ir"), { recursive: true });
  rmSync(src, { recursive: true, force: true });
  expect((await buildProject(dir)).exitCode).toBe(0);
  return dir;
}

describe("S1.R R1: generated programs sort by code point", () => {
  test("arr.sortAsc and fs_list listing use code point order", async () => {
    const dir = await build("s1r-codepoint-sorts", {
      "ir/models/s1rsort.mmx.json": MODEL,
      "ir/endpoints/lock_pair.mmx.json": LOCK,
    });
    const rt = (await import(pathToFileURL(resolve(dir, "generated/runtime.ts")).href)) as Runtime;

    const words = ["b", "B", "a", "é", "Z", "😀", "ﬀ"];
    expect(rt.arr.sortAsc(words)).toEqual([...words].sort(compareCodePoints));
    expect(rt.arr.sortAsc(words)).toEqual(["B", "Z", "a", "b", "é", "ﬀ", "😀"]);

    const work = resolve(dir, "work");
    mkdirSync(join(work, "sub"), { recursive: true });
    for (const name of ["b.txt", "C.txt", "a.txt", "é.txt", "sub/Z.txt", "sub/a.txt"]) {
      writeFileSync(join(work, name), "x", "utf8");
    }
    const flat = rt.fsHelpers.listFiles(work);
    expect(flat).toEqual(["C.txt", "a.txt", "b.txt", "é.txt"]);
    const deep = rt.fsHelpers.listFiles(work, "", "", true);
    expect(deep).toEqual([...deep].sort(compareCodePoints));
  }, 120000);

  test("the for_update lock order sorts with the code point comparator", async () => {
    const dir = await build("s1r-codepoint-lock", {
      "ir/models/s1rsort.mmx.json": MODEL,
      "ir/endpoints/lock_pair.mmx.json": LOCK,
    });
    const endpoint = readFileSync(join(dir, "generated/endpoints/lock_pair.ts"), "utf8");
    expect(endpoint).toContain(
      "_lockTargets_accounts.sort((a, b) => compareCodePoints(a.key, b.key));",
    );
    expect(endpoint).toMatch(
      /import \{[^}]*\bcompareCodePoints\b[^}]*\} from "\.\.\/runtime\.ts";/,
    );
    expect(endpoint).not.toContain("localeCompare");
    const runtime = readFileSync(join(dir, "generated/runtime.ts"), "utf8");
    expect(runtime).not.toContain("localeCompare");
    expect(runtime.split("function compareCodePoints(").length - 1).toBe(1);
  }, 120000);
});
