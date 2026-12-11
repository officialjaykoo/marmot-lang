import { describe, expect, test } from "bun:test";
import { cpSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { compileProject } from "../../src/core/compile.ts";
import { readProjectSource } from "../../src/ir/loader.ts";
import { buildProject } from "../../src/transpiler/index.ts";
import { verifyProject } from "../../src/verifier/index.ts";

// M13 (docs/spec/06-self-hosting.md S1, G2/G3/G8): the `type` document kind (records and tagged
// sum types), `{ "type": "ref" }` / `{ "type": "json_any" }` type refs, and json.kind / get / has /
// flatten / tryParse.

const MODEL = {
  schema_version: "0.1",
  kind: "model",
  domain: "m13",
  env: [{ name: "DATABASE_URL", type: "string", required: true }],
  capabilities: [{ id: "main_db", type: "sqlite", url: { $env: "DATABASE_URL" } }],
};

const ISSUE_TYPE = {
  schema_version: "0.1",
  kind: "type",
  id: "issue",
  fields: { path: { type: "string" }, message: { type: "string" } },
};

const OUTCOME_TYPE = {
  schema_version: "0.1",
  kind: "type",
  id: "outcome",
  tag: "status",
  variants: {
    ok: { count: { type: "int" } },
    failed: { issues: { type: "array", items: { type: "ref", name: "issue" } } },
  },
};

const USER_FN = {
  schema_version: "0.1",
  kind: "fn",
  id: "classify",
  input: { raw: { type: "json_any" }, first: { type: "ref", name: "issue", nullable: true } },
  output: { type: "ref", name: "outcome" },
  steps: [
    { id: "kind_of", op: "let", value: "json.kind(input.raw)" },
    {
      id: "done",
      op: "return",
      body: {
        status: "steps.kind_of === 'array' ? 'ok' : 'failed'",
        count: "arr.len(json.flatten(input.raw))",
        issues: "[]",
      },
    },
  ],
};

function project(files: Record<string, unknown>): string {
  const dir = mkdtempSync(join(tmpdir(), "mmx-m13-"));
  const all: Record<string, unknown> = { "ir/models/m13.mmx.json": MODEL, ...files };
  for (const [rel, doc] of Object.entries(all)) {
    mkdirSync(join(dir, rel, ".."), { recursive: true });
    writeFileSync(join(dir, rel), JSON.stringify(doc, null, 2), "utf8");
  }
  return dir;
}

async function codesFor(files: Record<string, unknown>): Promise<string[]> {
  const dir = project(files);
  try {
    const report = await verifyProject(dir);
    return report.diagnostics.map((d) => d.code);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

const BASE = {
  "ir/types/issue.mmx.json": ISSUE_TYPE,
  "ir/types/outcome.mmx.json": OUTCOME_TYPE,
  "ir/fns/classify.mmx.json": USER_FN,
};

describe("M13: named types, json_any, json helpers", () => {
  test("accepts records, tagged sum types and refs to them", async () => {
    expect(await codesFor(BASE)).toEqual([]);
  });

  test("a type is either fields or tag + variants, and a variant cannot redeclare the tag (MMX-E001)", async () => {
    const bad = (extra: Record<string, unknown>) =>
      codesFor({
        "ir/types/bad.mmx.json": { schema_version: "0.1", kind: "type", id: "bad", ...extra },
      });
    expect(await bad({})).toEqual(["MMX-E001"]);
    expect(await bad({ fields: { a: { type: "int" } }, tag: "k", variants: { x: {} } })).toEqual([
      "MMX-E001",
    ]);
    expect(await bad({ tag: "k" })).toEqual(["MMX-E001"]);
    expect(await bad({ tag: "k", variants: {} })).toEqual(["MMX-E001"]);
    expect(await bad({ tag: "k", variants: { x: { k: { type: "string" } } } })).toEqual([
      "MMX-E001",
    ]);
  });

  test("a ref to an unknown type is a broken reference (MMX-E003)", async () => {
    expect(
      await codesFor({
        ...BASE,
        "ir/fns/classify.mmx.json": {
          ...USER_FN,
          input: { raw: { type: "ref", name: "nowhere" } },
        },
      }),
    ).toEqual(["MMX-E003"]);
  });

  test("types referring to each other in a cycle are rejected (MMX-E013)", async () => {
    const codes = await codesFor({
      "ir/types/node_a.mmx.json": {
        schema_version: "0.1",
        kind: "type",
        id: "node_a",
        fields: { next: { type: "ref", name: "node_b", nullable: true } },
      },
      "ir/types/node_b.mmx.json": {
        schema_version: "0.1",
        kind: "type",
        id: "node_b",
        fields: { back: { type: "array", items: { type: "ref", name: "node_a" } } },
      },
    });
    expect(codes).toContain("MMX-E013");
  });

  test("model columns cannot be ref or json_any (MMX-E001)", async () => {
    const codes = await codesFor({
      "ir/types/issue.mmx.json": ISSUE_TYPE,
      "ir/models/m13.mmx.json": {
        ...MODEL,
        tables: [
          {
            id: "notes",
            columns: { id: { type: "uuid" }, body: { type: "json_any" } },
            primary_key: ["id"],
          },
        ],
      },
    });
    expect(codes).toEqual(["MMX-E001"]);
  });

  test("code generation: generated/types.ts, the mmxTypes import, and a validated return", () => {
    const dir = project(BASE);
    try {
      const result = compileProject(readProjectSource(dir));
      expect(result.exitCode).toBe(0);
      const file = (p: string) => result.outputs.find((f) => f.relPath === p)?.content ?? "";
      const types = file("generated/types.ts");
      expect(types).toContain("export const type_issue = z.object({");
      expect(types).toContain('export const type_outcome = z.discriminatedUnion("status", [');
      expect(types).toContain('"status": z.literal("failed"),');
      expect(types).toContain('"issues": z.array(type_issue),');
      expect(types).toContain("export type Type_outcome = z.infer<typeof type_outcome>;");
      expect(types.indexOf("const type_issue")).toBeLessThan(types.indexOf("const type_outcome"));
      const fnCode = file("generated/fns/classify.ts");
      expect(fnCode).toContain('import * as mmxTypes from "../types.ts";');
      expect(fnCode).toContain("export const outputSchema_classify = mmxTypes.type_outcome;");
      expect(fnCode).toContain('"raw": z.unknown(),');
      expect(fnCode).toContain("return outputSchema_classify.parse({");
      const runtime = file("generated/runtime.ts");
      expect(runtime).toContain("flatten(root: unknown): JsonNode[] {");
      expect(runtime).toContain("kind(value: unknown): JsonKind {");
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test("the json helpers are emitted only for projects that call them", () => {
    const dir = project({ "ir/types/issue.mmx.json": ISSUE_TYPE });
    try {
      const result = compileProject(readProjectSource(dir));
      expect(result.exitCode).toBe(0);
      const runtime =
        result.outputs.find((f) => f.relPath === "generated/runtime.ts")?.content ?? "";
      expect(runtime).not.toContain("tryParse");
      expect(runtime).not.toContain("JsonNode");
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test("scenario13_json_checker: a checker for JSON documents before validation", async () => {
    const dir = resolve(process.cwd(), ".mmx-tmp/m13-checker");
    rmSync(dir, { recursive: true, force: true });
    mkdirSync(dir, { recursive: true });
    cpSync(resolve(process.cwd(), "fixtures/scenario13_json_checker"), dir, { recursive: true });

    const report = await verifyProject(dir);
    expect(report.diagnostics).toEqual([]);
    const built = await buildProject(dir);
    expect(built.exitCode).toBe(0);

    const testProc = Bun.spawn(["bun", "run", "src/cli/index.ts", "test", dir], {
      stdout: "pipe",
      stderr: "pipe",
    });
    expect(await testProc.exited).toBe(0);

    const mod = (await import(pathToFileURL(resolve(dir, "generated/index.ts")).href)) as {
      createSqliteDatabase: (f?: string) => { close: () => void };
      loadEnv: (src: Record<string, string>) => Record<string, unknown>;
      json: {
        flatten: (v: unknown) => unknown[];
        get: (v: unknown, path: readonly (string | number)[]) => unknown;
        has: (v: unknown, path: readonly (string | number)[]) => boolean;
        kind: (v: unknown) => string;
        tryParse: (text: string) => { ok: boolean; value: unknown; error: string | null };
      };
      fns: {
        check_document: (deps: {
          db: unknown;
          env: Record<string, unknown>;
          fetchImpl: typeof fetch;
          args: { text: string };
        }) => Promise<unknown>;
      };
    };

    const { json } = mod;
    expect(json.flatten({ a: [1, null], b: "x" })).toEqual([
      { id: 0, parent: null, key: null, path: "", kind: "object", value: null },
      { id: 1, parent: 0, key: "a", path: "a", kind: "array", value: null },
      { id: 2, parent: 1, key: "0", path: "a.0", kind: "number", value: 1 },
      { id: 3, parent: 1, key: "1", path: "a.1", kind: "null", value: null },
      { id: 4, parent: 0, key: "b", path: "b", kind: "string", value: "x" },
    ]);
    expect(json.get({ a: [1, { b: true }] }, ["a", 1, "b"])).toBe(true);
    expect(json.get({ a: [1] }, ["a", "0"])).toBe(1);
    expect(json.get({ a: 1 }, ["missing"])).toBeNull();
    expect(json.has({ a: null }, ["a"])).toBe(true);
    expect(json.has({ a: null }, ["b"])).toBe(false);
    expect(json.has([1], ["length"])).toBe(false);
    expect(json.has({}, ["toString"])).toBe(false);
    expect(json.kind(1.5)).toBe("number");
    expect(json.kind([])).toBe("array");
    expect(json.tryParse('{"a":1}')).toEqual({ ok: true, value: { a: 1 }, error: null });
    const bad = json.tryParse("{");
    expect(bad.ok).toBe(false);
    expect(bad.value).toBeNull();
    expect(typeof bad.error).toBe("string");

    const db = mod.createSqliteDatabase(":memory:");
    try {
      const env = mod.loadEnv({ DATABASE_URL: "sqlite://:memory:" });
      const check = (text: string) =>
        mod.fns.check_document({ db, env, fetchImpl: fetch, args: { text } });
      expect(await check('{"schema_version":"0.1","kind":"fn","id":"a"}')).toEqual({
        status: "ok",
        node_count: 4,
      });
      expect(await check('{"schema_version":"0.2","kind":1,"tags":[null]}')).toEqual({
        status: "invalid",
        issues: [
          { path: "id", message: "missing field 'id'" },
          { path: "kind", message: "expected string, got number" },
          { path: "schema_version", message: "expected '0.1'" },
          { path: "tags.0", message: "null is not allowed" },
        ],
      });
      const parseError = (await check("{")) as { status: string; message: string };
      expect(parseError.status).toBe("parse_error");
      expect(parseError.message.length).toBeGreaterThan(0);
    } finally {
      db.close();
    }
  }, 120000);
});
