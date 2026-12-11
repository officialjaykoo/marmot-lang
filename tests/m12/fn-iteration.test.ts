import { describe, expect, test } from "bun:test";
import { cpSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { compileProject } from "../../src/core/compile.ts";
import { readProjectSource } from "../../src/ir/loader.ts";
import { buildProject } from "../../src/transpiler/index.ts";
import { verifyProject } from "../../src/verifier/index.ts";

// M12 (docs/spec/06-self-hosting.md S1, G1): map/reduce bodies that reference a separate fn,
// reduce.stop_when, and the select leaf op. All flat: a reference is not a nested node.

const MODEL = {
  schema_version: "0.1",
  kind: "model",
  domain: "m12",
  env: [{ name: "DATABASE_URL", type: "string", required: true }],
  capabilities: [{ id: "main_db", type: "sqlite", url: { $env: "DATABASE_URL" } }],
};

const DOUBLE_FN = {
  schema_version: "0.1",
  kind: "fn",
  id: "double_it",
  input: { n: { type: "int" } },
  output: { type: "int" },
  steps: [{ id: "done", op: "return", value: "input.n * 2" }],
};

function fnDoc(id: string, steps: unknown[], extra: Record<string, unknown> = {}): unknown {
  return {
    schema_version: "0.1",
    kind: "fn",
    id,
    uses: ["ir/fns/double_it.mmx.json"],
    input: { items: { type: "array", items: { type: "int" } } },
    output: { type: "json" },
    steps: [...steps, { id: "done", op: "return", value: "json.parse('{}')" }],
    ...extra,
  };
}

function project(files: Record<string, unknown>): string {
  const dir = mkdtempSync(join(tmpdir(), "mmx-m12-"));
  const all: Record<string, unknown> = {
    "ir/models/m12.mmx.json": MODEL,
    "ir/fns/double_it.mmx.json": DOUBLE_FN,
    ...files,
  };
  for (const [rel, doc] of Object.entries(all)) {
    mkdirSync(join(dir, rel, ".."), { recursive: true });
    writeFileSync(join(dir, rel), JSON.stringify(doc, null, 2), "utf8");
  }
  return dir;
}

async function codesFor(steps: unknown[]): Promise<string[]> {
  const dir = project({ "ir/fns/subject.mmx.json": fnDoc("subject", steps) });
  try {
    const report = await verifyProject(dir);
    return report.diagnostics.map((d) => d.code);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

describe("M12: fn-bodied map/reduce, stop_when, select", () => {
  test("accepts fn bodies, stop_when and select", async () => {
    expect(
      await codesFor([
        {
          id: "doubled",
          op: "map",
          items: "input.items",
          item_var: "x",
          fn: "double_it",
          args: { n: "x" },
        },
        {
          id: "total",
          op: "reduce",
          items: "steps.doubled",
          initial: "0",
          acc_var: "acc",
          item_var: "x",
          expr: "acc + x",
          stop_when: "acc > 100",
          returns: { type: "int" },
        },
        {
          id: "size",
          op: "select",
          cases: [
            { condition: "steps.total > 50", value: "'big'" },
            { condition: "steps.total > 0", value: "'small'" },
          ],
          default: "'empty'",
        },
      ]),
    ).toEqual([]);
  });

  test("a map/reduce body is exactly one of expr and fn, and args need fn (MMX-E001)", async () => {
    const base = { id: "mp", op: "map", items: "input.items", item_var: "x" };
    expect(await codesFor([{ ...base, expr: "x", fn: "double_it", args: { n: "x" } }])).toEqual([
      "MMX-E001",
    ]);
    expect(await codesFor([base])).toEqual(["MMX-E001"]);
    expect(await codesFor([{ ...base, expr: "x", args: { n: "x" } }])).toEqual(["MMX-E001"]);
  });

  test("fn references are checked like call steps (MMX-E003, MMX-E004)", async () => {
    const base = { id: "mp", op: "map", items: "input.items", item_var: "x" };
    expect(await codesFor([{ ...base, fn: "missing_fn", args: {} }])).toEqual(["MMX-E003"]);
    expect(await codesFor([{ ...base, fn: "double_it", args: {} }])).toEqual(["MMX-E004"]);
    expect(
      await codesFor([
        {
          id: "rd",
          op: "reduce",
          items: "input.items",
          initial: "'x'",
          item_var: "x",
          fn: "double_it",
          args: { n: "x" },
          returns: { type: "string" },
        },
      ]),
    ).toEqual(["MMX-E004"]);
  });

  test("stop_when must be boolean and select checks every expression", async () => {
    const reduce = {
      id: "rd",
      op: "reduce",
      items: "input.items",
      initial: "0",
      expr: "acc + item",
      returns: { type: "int" },
    };
    expect(await codesFor([{ ...reduce, stop_when: "'yes'" }])).toEqual(["MMX-E004"]);
    expect(
      await codesFor([
        {
          id: "sel",
          op: "select",
          cases: [{ condition: "steps.nope", value: "1" }],
          default: "0",
        },
      ]),
    ).toEqual(["MMX-E004"]);
  });

  test("an fn reached from its own map/reduce body is a cycle (MMX-E013)", async () => {
    const dir = project({
      "ir/fns/loop_a.mmx.json": {
        schema_version: "0.1",
        kind: "fn",
        id: "loop_a",
        uses: ["ir/fns/loop_b.mmx.json"],
        input: { n: { type: "int" } },
        output: { type: "array", items: { type: "int" } },
        steps: [
          {
            id: "mp",
            op: "map",
            items: "[input.n]",
            item_var: "x",
            fn: "loop_b",
            args: { n: "x" },
          },
          { id: "done", op: "return", value: "steps.mp" },
        ],
      },
      "ir/fns/loop_b.mmx.json": {
        schema_version: "0.1",
        kind: "fn",
        id: "loop_b",
        uses: ["ir/fns/loop_a.mmx.json"],
        input: { n: { type: "int" } },
        output: { type: "int" },
        steps: [
          {
            id: "rd",
            op: "reduce",
            items: "[input.n]",
            initial: "0",
            item_var: "x",
            fn: "loop_a",
            args: { n: "x" },
            returns: { type: "int" },
          },
          { id: "done", op: "return", value: "steps.rd" },
        ],
      },
    });
    try {
      const report = await verifyProject(dir);
      expect(report.diagnostics.map((d) => d.code)).toContain("MMX-E013");
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test("code generation: loops for fn bodies and stop_when, a conditional chain for select", () => {
    const dir = project({
      "ir/fns/subject.mmx.json": fnDoc("subject", [
        {
          id: "dbl",
          op: "map",
          items: "input.items",
          item_var: "x",
          fn: "double_it",
          args: { n: "x" },
        },
        {
          id: "tot",
          op: "reduce",
          items: "input.items",
          initial: "0",
          expr: "acc + item",
          stop_when: "acc > 9",
          returns: { type: "int" },
        },
        {
          id: "plain",
          op: "reduce",
          items: "input.items",
          initial: "0",
          expr: "acc + item",
          returns: { type: "int" },
        },
        {
          id: "sel",
          op: "select",
          cases: [{ condition: "steps.tot > 1", value: "'a'" }],
          default: "'b'",
        },
      ]),
    });
    try {
      const result = compileProject(readProjectSource(dir));
      expect(result.exitCode).toBe(0);
      const code =
        result.outputs.find((f) => f.relPath === "generated/fns/subject.ts")?.content ?? "";
      expect(code).toContain("_out_dbl.push(await fnRun_double_it({");
      expect(code).toContain("if (_stop_tot(_acc_tot, _item, index)) {");
      expect(code).toContain("runReduce(input.items, 0, (acc, item, index) => (acc + item));");
      expect(code).toContain("const step_sel = (step_tot > 1) ? ('a') : ('b');");
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test("scenario12_json_scanner: a JSON tokenizer built from flat steps verifies, builds and runs", async () => {
    const dir = resolve(process.cwd(), ".mmx-tmp/m12-scanner");
    rmSync(dir, { recursive: true, force: true });
    mkdirSync(dir, { recursive: true });
    cpSync(resolve(process.cwd(), "fixtures/scenario12_json_scanner"), dir, { recursive: true });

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
      fns: {
        tokenize_json: (deps: {
          db: unknown;
          env: Record<string, unknown>;
          fetchImpl: typeof fetch;
          args: { text: string };
        }) => Promise<{ tokens: string[]; kinds: string[]; error: string | null }>;
      };
    };
    const db = mod.createSqliteDatabase(":memory:");
    try {
      const env = mod.loadEnv({ DATABASE_URL: "sqlite://:memory:" });
      const out = await mod.fns.tokenize_json({
        db,
        env,
        fetchImpl: fetch,
        args: { text: '{"k": [false, 12]}' },
      });
      expect(out).toEqual({
        tokens: [
          "punct:{",
          "string:k",
          "punct::",
          "punct:[",
          "word:false",
          "punct:,",
          "number:12",
          "punct:]",
          "punct:}",
        ],
        kinds: ["punct", "string", "punct", "punct", "word", "punct", "number", "punct", "punct"],
        error: null,
      });
    } finally {
      db.close();
    }
  }, 120000);
});
