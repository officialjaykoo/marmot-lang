import { describe, expect, test } from "bun:test";
import { cpSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { buildPromptBundle } from "../../src/cli/commands/prompt.ts";
import { compileProject } from "../../src/core/compile.ts";
import { readProjectSource } from "../../src/ir/loader.ts";
import { buildProject } from "../../src/transpiler/index.ts";
import { verifyProject } from "../../src/verifier/index.ts";

// M15 (docs/spec/06-self-hosting.md S1, G7): namespace folders (`ir/fns/text/x.mmx.json` is
// `text/x`), `export: false`, and the same id in two namespaces.

const MODEL = {
  schema_version: "0.1",
  kind: "model",
  domain: "m15ns",
  env: [{ name: "DATABASE_URL", type: "string", required: true }],
  capabilities: [{ id: "main_db", type: "sqlite", url: { $env: "DATABASE_URL" } }],
};

function fn(id: string, extra: Record<string, unknown>): Record<string, unknown> {
  return { schema_version: "0.1", kind: "fn", id, ...extra };
}

const FILES: Record<string, unknown> = {
  "ir/types/text/word.mmx.json": {
    schema_version: "0.1",
    kind: "type",
    id: "word",
    fields: { text: { type: "string" }, size: { type: "int" } },
  },
  "ir/fns/text/clean.mmx.json": fn("clean", {
    export: false,
    input: { s: { type: "string" } },
    output: { type: "string" },
    steps: [{ id: "done", op: "return", value: "str.lower(str.trim(input.s))" }],
  }),
  "ir/fns/text/norm.mmx.json": fn("norm", {
    input: { s: { type: "string" } },
    output: { type: "ref", name: "text/word" },
    steps: [
      { id: "cleaned", op: "call", fn: "text/clean", args: { s: "input.s" } },
      { id: "done", op: "return", body: { text: "steps.cleaned", size: "str.len(steps.cleaned)" } },
    ],
  }),
  "ir/fns/path_tools/norm.mmx.json": fn("norm", {
    input: { s: { type: "string" } },
    output: { type: "string" },
    steps: [{ id: "done", op: "return", value: "path.normalize(input.s)" }],
  }),
  "ir/fns/main.mmx.json": fn("main", {
    input: { items: { type: "array", items: { type: "string" } } },
    output: { type: "json" },
    steps: [
      {
        id: "words",
        op: "map",
        items: "input.items",
        item_var: "s",
        fn: "text/norm",
        args: { s: "s" },
      },
      { id: "where", op: "call", fn: "path_tools/norm", args: { s: "'a/./b/../c'" } },
      { id: "done", op: "return", body: { words: "steps.words", where: "steps.where" } },
    ],
  }),
};

function project(files: Record<string, unknown>): string {
  const dir = mkdtempSync(join(tmpdir(), "mmx-m15ns-"));
  const all: Record<string, unknown> = { "ir/models/m15ns.mmx.json": MODEL, ...files };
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

describe("M15: namespace folders and export", () => {
  test("qualified names resolve; the same id lives in two namespaces", async () => {
    expect(await codesFor(FILES)).toEqual([]);
  });

  test("an export: false fn or type is private to its namespace (MMX-E003)", async () => {
    const reachIn = fn("reach_in", {
      input: { s: { type: "string" } },
      output: { type: "string" },
      steps: [
        { id: "cleaned", op: "call", fn: "text/clean", args: { s: "input.s" } },
        { id: "done", op: "return", value: "steps.cleaned" },
      ],
    });
    expect(await codesFor({ ...FILES, "ir/fns/reach_in.mmx.json": reachIn })).toEqual(["MMX-E003"]);
    const privateType = {
      ...(FILES["ir/types/text/word.mmx.json"] as Record<string, unknown>),
      export: false,
    };
    // Inside `text` (text/norm returns it) a private type is fine; callers of text/norm may still
    // receive its values. Only a direct reference from another namespace is refused.
    expect(await codesFor({ ...FILES, "ir/types/text/word.mmx.json": privateType })).toEqual([]);
    const show = fn("show", {
      input: { w: { type: "ref", name: "text/word" } },
      output: { type: "string" },
      steps: [{ id: "done", op: "return", value: "'x'" }],
    });
    expect(
      await codesFor({
        ...FILES,
        "ir/types/text/word.mmx.json": privateType,
        "ir/fns/show.mmx.json": show,
      }),
    ).toEqual(["MMX-E003"]);
  });

  test("a plain id does not reach into a namespace (MMX-E003), bad folder names are MMX-E002", async () => {
    const plain = fn("plain", {
      input: { s: { type: "string" } },
      output: { type: "string" },
      steps: [
        { id: "cleaned", op: "call", fn: "norm", args: { s: "input.s" } },
        { id: "done", op: "return", value: "'x'" },
      ],
    });
    expect(await codesFor({ ...FILES, "ir/fns/plain.mmx.json": plain })).toEqual(["MMX-E003"]);
    expect(
      await codesFor({
        ...FILES,
        "ir/fns/Bad-Name/x.mmx.json": FILES["ir/fns/text/clean.mmx.json"],
      }),
    ).toEqual(["MMX-E002"]);
  });

  test("code generation keeps a flat folder: generated/fns/<folder>.<id>.ts", () => {
    const dir = project(FILES);
    try {
      const result = compileProject(readProjectSource(dir));
      expect(result.exitCode).toBe(0);
      const paths = result.outputs.map((f) => f.relPath);
      expect(paths).toContain("generated/fns/text.norm.ts");
      expect(paths).toContain("generated/fns/path_tools.norm.ts");
      const file = (p: string) => result.outputs.find((f) => f.relPath === p)?.content ?? "";
      expect(file("generated/fns/main.ts")).toContain(
        'import { execute_text$norm as fn_text$norm, run_text$norm as fnRun_text$norm } from "../fns/text.norm.ts";',
      );
      expect(file("generated/index.ts")).toContain('"text/norm": execute_text$norm,');
      expect(file("generated/types.ts")).toContain("export const type_text$word = z.object({");
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test("builds and runs", async () => {
    const dir = resolve(process.cwd(), ".mmx-tmp/m15-ns");
    rmSync(dir, { recursive: true, force: true });
    const src = project(FILES);
    cpSync(join(src, "ir"), join(dir, "ir"), { recursive: true });
    rmSync(src, { recursive: true, force: true });
    const built = await buildProject(dir);
    expect(built.exitCode).toBe(0);
    const mod = (await import(pathToFileURL(resolve(dir, "generated/index.ts")).href)) as {
      createSqliteDatabase: (f?: string) => { close: () => void };
      loadEnv: (src: Record<string, string>) => Record<string, unknown>;
      fns: Record<
        string,
        (deps: {
          db: unknown;
          env: Record<string, unknown>;
          fetchImpl: typeof fetch;
          args: Record<string, unknown>;
        }) => Promise<unknown>
      >;
    };
    const db = mod.createSqliteDatabase(":memory:");
    try {
      const env = mod.loadEnv({ DATABASE_URL: "sqlite://:memory:" });
      const main = mod.fns.main;
      expect(main).toBeDefined();
      const out = await main?.({ db, env, fetchImpl: fetch, args: { items: [" Hi ", "YO"] } });
      expect(out).toEqual({
        words: [
          { text: "hi", size: 2 },
          { text: "yo", size: 2 },
        ],
        where: "a/c",
      });
      expect(Object.keys(mod.fns).sort()).toEqual([
        "main",
        "path_tools/norm",
        "text/clean",
        "text/norm",
      ]);
    } finally {
      db.close();
    }
  }, 120000);

  test("two fns with one qualified name are a duplicate (MMX-E002)", async () => {
    const norm = FILES["ir/fns/text/norm.mmx.json"];
    expect(await codesFor({ ...FILES, "ir/fns/text/other.mmx.json": norm })).toEqual(["MMX-E002"]);
    const plain = fn("norm", {
      input: { s: { type: "string" } },
      output: { type: "string" },
      steps: [{ id: "done", op: "return", value: "input.s" }],
    });
    expect(await codesFor({ ...FILES, "ir/fns/norm.mmx.json": plain })).toEqual([]);
  });

  test("a call cycle across namespaces is MMX-E013 with qualified names", async () => {
    const caller = (target: string) => ({
      input: { s: { type: "string" } },
      output: { type: "string" },
      steps: [
        { id: "res", op: "call", fn: target, args: { s: "input.s" } },
        { id: "done", op: "return", value: "steps.res" },
      ],
    });
    const dir = project({
      "ir/fns/a/ping.mmx.json": fn("ping", caller("b/pong")),
      "ir/fns/b/pong.mmx.json": fn("pong", caller("a/ping")),
    });
    try {
      const report = await verifyProject(dir);
      const messages = report.diagnostics
        .filter((d) => d.code === "MMX-E013")
        .map((d) => d.message);
      expect(messages.length).toBeGreaterThan(0);
      expect(messages.some((m) => m.includes("a/ping -> b/pong -> a/ping"))).toBe(true);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test("mmx prompt lists qualified names and hides another namespace's private fns", async () => {
    const dir = project(FILES);
    try {
      const fromMain = await buildPromptBundle({ projectDir: dir, scope: "ir/fns/main.mmx.json" });
      expect(fromMain.text).toContain("- text/norm(");
      expect(fromMain.text).toContain("- path_tools/norm(");
      expect(fromMain.text).not.toContain("- text/clean(");
      const fromNorm = await buildPromptBundle({
        projectDir: dir,
        scope: "ir/fns/text/norm.mmx.json",
      });
      expect(fromNorm.text).toContain("- text/clean(");
      expect(fromNorm.text).not.toContain("- text/norm(");
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test("code generation is deterministic with namespaces", () => {
    const dir = project(FILES);
    try {
      const first = compileProject(readProjectSource(dir)).outputs.map((f) => ({
        relPath: f.relPath,
        content: f.content,
      }));
      const second = compileProject(readProjectSource(dir)).outputs.map((f) => ({
        relPath: f.relPath,
        content: f.content,
      }));
      expect(first).toEqual(second);
      expect(first.length).toBeGreaterThan(0);
      for (const { relPath, content } of first) {
        expect(relPath.includes("\\")).toBe(false);
        // Fixed templates (app.ts, middleware) carry legitimate regex escapes; check the rest.
        if (relPath.startsWith("generated/fns/") || relPath.endsWith("index.ts")) {
          expect(content.includes("\\")).toBe(false);
        }
      }
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});
