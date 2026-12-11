import { describe, expect, test } from "bun:test";
import { cpSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { compileProject } from "../../src/core/compile.ts";
import { loadMmxProject, readProjectSource } from "../../src/ir/loader.ts";
import { buildProject } from "../../src/transpiler/index.ts";
import { runSemanticRules } from "../../src/verifier/rules/semantic-rules.ts";

// M16 (docs/spec/06-self-hosting.md G10): a call argument whose type the verifier confirmed is not
// validated again by the callee's Zod schema; every other argument still is.

const MODEL = {
  schema_version: "0.1",
  kind: "model",
  domain: "m16calls",
  env: [{ name: "DATABASE_URL", type: "string", required: true }],
  capabilities: [{ id: "main_db", type: "sqlite", url: { $env: "DATABASE_URL" } }],
};

function fn(id: string, extra: Record<string, unknown>): Record<string, unknown> {
  return { schema_version: "0.1", kind: "fn", id, ...extra };
}

function write(dir: string, files: Record<string, unknown>): void {
  const all: Record<string, unknown> = { "ir/models/m16calls.mmx.json": MODEL, ...files };
  for (const [rel, doc] of Object.entries(all)) {
    mkdirSync(join(dir, rel, ".."), { recursive: true });
    writeFileSync(join(dir, rel), JSON.stringify(doc, null, 2), "utf8");
  }
}

function project(files: Record<string, unknown>): string {
  const dir = mkdtempSync(join(tmpdir(), "mmx-m16-"));
  write(dir, files);
  return dir;
}

const WORD = {
  schema_version: "0.1",
  kind: "type",
  id: "word",
  fields: { text: { type: "string" } },
};

// Parameter name -> [parameter type, caller input type]. `sink` takes all of them, `feed` hands
// each one its own input value.
const PARAMS: Record<string, [Record<string, unknown>, Record<string, unknown>]> = {
  ok_s: [{ type: "string" }, { type: "string" }],
  ok_i: [{ type: "int" }, { type: "int" }],
  ok_b: [{ type: "boolean" }, { type: "boolean" }],
  ok_a: [
    { type: "array", items: { type: "string" } },
    { type: "array", items: { type: "string" } },
  ],
  n_ok: [{ type: "string", nullable: true }, { type: "string" }],
  n_bad: [{ type: "string" }, { type: "string", nullable: true }],
  p_min: [{ type: "string", min: 1 }, { type: "string" }],
  p_max: [{ type: "int", max: 9 }, { type: "int" }],
  p_pat: [{ type: "string", pattern: "^a" }, { type: "string" }],
  p_def: [{ type: "string", default: "x" }, { type: "string" }],
  p_dec: [{ type: "decimal" }, { type: "decimal" }],
  p_json: [{ type: "json" }, { type: "json" }],
  p_enum: [
    { type: "enum", values: ["a", "b"] },
    { type: "enum", values: ["a", "b"] },
  ],
  p_ref: [
    { type: "ref", name: "word" },
    { type: "ref", name: "word" },
  ],
};

function mapOf(index: 0 | 1): Record<string, unknown> {
  return Object.fromEntries(Object.entries(PARAMS).map(([k, v]) => [k, v[index]]));
}

const SINK = fn("sink", {
  input: mapOf(0),
  output: { type: "string" },
  steps: [{ id: "done", op: "return", value: "'x'" }],
});

const FEED = fn("feed", {
  input: mapOf(1),
  output: { type: "string" },
  steps: [
    {
      id: "go",
      op: "call",
      fn: "sink",
      args: Object.fromEntries(Object.keys(PARAMS).map((k) => [k, `input.${k}`])),
    },
    { id: "done", op: "return", value: "steps.go" },
  ],
});

describe("M16: which call arguments the verifier confirms", () => {
  test("only plain string / int / boolean values of the same static type are confirmed", async () => {
    const dir = project({
      "ir/types/word.mmx.json": WORD,
      "ir/fns/sink.mmx.json": SINK,
      "ir/fns/feed.mmx.json": FEED,
    });
    try {
      const trusted = new Map<string, string[]>();
      const diagnostics = runSemanticRules(await loadMmxProject(dir), trusted);
      expect(diagnostics.filter((d) => d.severity === "ERROR")).toEqual([]);
      expect([...trusted.entries()]).toEqual([
        ["ir/fns/feed.mmx.json#go", ["n_ok", "ok_a", "ok_b", "ok_i", "ok_s"]],
      ]);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});

const INNER = fn("inner", {
  input: {
    s: { type: "string" },
    t: { type: "string", max: 1 },
    o: { type: "string", nullable: true },
  },
  output: { type: "string" },
  steps: [{ id: "done", op: "return", value: "input.s" }],
});

function caller(id: string, args: Record<string, string>): Record<string, unknown> {
  return fn(id, {
    input: { a: { type: "string" }, b: { type: "string" } },
    output: { type: "string" },
    steps: [
      { id: "go", op: "call", fn: "inner", args },
      { id: "done", op: "return", value: "steps.go" },
    ],
  });
}

const CODEGEN_FILES: Record<string, unknown> = {
  "ir/fns/inner.mmx.json": INNER,
  "ir/fns/mixed.mmx.json": caller("mixed", { s: "input.a", t: "input.b", o: "input.a" }),
  "ir/fns/limited.mmx.json": fn("limited", {
    input: { t: { type: "string", max: 1 } },
    output: { type: "string" },
    steps: [{ id: "done", op: "return", value: "input.t" }],
  }),
  "ir/fns/unconfirmed.mmx.json": fn("unconfirmed", {
    input: { b: { type: "string" } },
    output: { type: "string" },
    steps: [
      { id: "go", op: "call", fn: "limited", args: { t: "input.b" } },
      { id: "done", op: "return", value: "steps.go" },
    ],
  }),
  "ir/fns/omits.mmx.json": caller("omits", { s: "input.a", t: "input.b" }),
};

function generated(files: Record<string, unknown>): (path: string) => string {
  const dir = project(files);
  try {
    const result = compileProject(readProjectSource(dir));
    expect(result.exitCode).toBe(0);
    return (path) => result.outputs.find((f) => f.relPath === path)?.content ?? "";
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

describe("M16: generated code", () => {
  test("a callee keeps a validating execute_ and gets a run_ without the parse", () => {
    const file = generated(CODEGEN_FILES);
    const inner = file("generated/fns/inner.ts");
    expect(inner).toContain("export async function execute_inner(");
    expect(inner).toContain(
      "return run_inner({ ...deps, args: argsSchema_inner.parse(deps.args) });",
    );
    expect(inner).toContain("export async function run_inner(");
    expect(inner).toContain("const input = deps.args;");
    expect(inner.match(/argsSchema_inner\.parse\(/g)?.length).toBe(1);
    expect(file("generated/index.ts")).toContain("inner: execute_inner,");
  });

  test("confirmed arguments skip the callee parse, the others are checked at the call", () => {
    const mixed = generated(CODEGEN_FILES)("generated/fns/mixed.ts");
    expect(mixed).toContain("await fnRun_inner(");
    expect(mixed).not.toContain("fn_inner(");
    expect(mixed).toContain(
      "args: { o: input.a, s: input.a, t: fnArgs_inner.shape.t.parse(input.b) }",
    );
    expect(mixed.match(/\.shape\./g)?.length).toBe(1);
    expect(mixed).toContain(
      'import { argsSchema_inner as fnArgs_inner, run_inner as fnRun_inner } from "../fns/inner.ts";',
    );
  });

  test("a call with no confirmed argument, or one that omits a parameter, is unchanged", () => {
    const file = generated(CODEGEN_FILES);
    for (const name of ["unconfirmed", "omits"]) {
      const text = file(`generated/fns/${name}.ts`);
      const callee = name === "omits" ? "inner" : "limited";
      expect(text).toContain(`await fn_${callee}(`);
      expect(text).not.toContain(`fnRun_${callee}`);
      expect(text).not.toContain(`fnArgs_${callee}`);
      expect(text).toContain(
        `import { execute_${callee} as fn_${callee} } from "../fns/${callee}.ts";`,
      );
    }
  });
});

interface Deps {
  db: unknown;
  env: Record<string, unknown>;
  fetchImpl: typeof fetch;
  args: Record<string, unknown>;
}

interface Generated {
  createSqliteDatabase: (f?: string) => { close: () => void };
  loadEnv: (src: Record<string, string>) => Record<string, unknown>;
  fns: Record<string, (deps: Deps) => Promise<unknown>>;
}

async function load(dir: string): Promise<Generated> {
  return (await import(pathToFileURL(resolve(dir, "generated/index.ts")).href)) as Generated;
}

describe("M16: behavior", () => {
  test("the json scanner builds, passes its own tests and tokenizes as before", async () => {
    const dir = resolve(process.cwd(), ".mmx-tmp/m16-scanner");
    rmSync(dir, { recursive: true, force: true });
    cpSync(resolve("fixtures/scenario12_json_scanner"), dir, { recursive: true });
    const built = await buildProject(dir);
    expect(built.exitCode).toBe(0);
    const run = Bun.spawnSync(["bun", "run", "src/cli/index.ts", "test", dir], {
      cwd: process.cwd(),
    });
    expect(run.exitCode).toBe(0);

    const mod = await load(dir);
    const db = mod.createSqliteDatabase(":memory:");
    try {
      const env = mod.loadEnv({ DATABASE_URL: "sqlite://:memory:" });
      const tokenize = mod.fns.tokenize_json;
      expect(tokenize).toBeDefined();
      const out = await tokenize?.({
        db,
        env,
        fetchImpl: fetch,
        args: { text: '{"a": [1, true]}' },
      });
      expect(out).toEqual({
        tokens: [
          "punct:{",
          "string:a",
          "punct::",
          "punct:[",
          "number:1",
          "punct:,",
          "word:true",
          "punct:]",
          "punct:}",
        ],
        kinds: ["punct", "string", "punct", "punct", "number", "punct", "word", "punct", "punct"],
        error: null,
      });
    } finally {
      db.close();
    }
  }, 120000);

  test("an argument that is not confirmed is still validated at the call", async () => {
    const dir = resolve(process.cwd(), ".mmx-tmp/m16-checked");
    rmSync(dir, { recursive: true, force: true });
    write(dir, CODEGEN_FILES);
    const built = await buildProject(dir);
    expect(built.exitCode).toBe(0);
    const mod = await load(dir);
    const db = mod.createSqliteDatabase(":memory:");
    try {
      const env = mod.loadEnv({ DATABASE_URL: "sqlite://:memory:" });
      const mixed = mod.fns.mixed;
      expect(mixed).toBeDefined();
      const ok = await mixed?.({ db, env, fetchImpl: fetch, args: { a: "hello", b: "z" } });
      expect(ok).toBe("hello");
      let thrown: unknown = null;
      try {
        await mixed?.({ db, env, fetchImpl: fetch, args: { a: "hello", b: "zz" } });
      } catch (err) {
        thrown = err;
      }
      expect(thrown).not.toBeNull();
      expect(String((thrown as Error).name)).toBe("ZodError");
    } finally {
      db.close();
    }
  }, 120000);
});
