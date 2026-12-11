import { describe, expect, test } from "bun:test";
import { cpSync, existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { compileProject } from "../../src/core/compile.ts";
import { readProjectSource } from "../../src/ir/loader.ts";
import { buildProject } from "../../src/transpiler/index.ts";
import { verifyProject } from "../../src/verifier/index.ts";

// M15 (docs/spec/06-self-hosting.md S1, G6): fs_exists / fs_delete, path.*, embedded text
// assets (assets/ -> asset.text('name')), and a command flag that sets an fs root (fs_roots).

const MODEL = {
  schema_version: "0.1",
  kind: "model",
  domain: "m15",
  env: [
    { name: "DATABASE_URL", type: "string", required: true },
    { name: "WORKSPACE_DIR", type: "string", required: true },
  ],
  capabilities: [
    { id: "main_db", type: "sqlite", url: { $env: "DATABASE_URL" } },
    { id: "workspace", type: "fs", url: { $env: "WORKSPACE_DIR" } },
  ],
};

const TIDY = {
  schema_version: "0.1",
  kind: "command",
  id: "tidy",
  uses: ["ir/models/m15.mmx.json"],
  cli: { name: "tidy" },
  input: { flags: { root: { type: "string", nullable: true } } },
  fs_roots: { workspace: "root" },
  steps: [
    {
      id: "target",
      op: "let",
      value: "path.join('out', './nested/../deep', 'note.txt')",
    },
    {
      id: "wrote",
      op: "fs_write",
      capability: "workspace",
      path: "steps.target",
      content: "asset.text('banner.txt')",
    },
    { id: "before", op: "fs_exists", capability: "workspace", path: "steps.target" },
    {
      id: "removed",
      op: "fs_delete",
      capability: "workspace",
      path: "path.dirname(path.dirname(steps.target))",
      recursive: true,
    },
    { id: "after", op: "fs_exists", capability: "workspace", path: "'out'" },
    {
      id: "again",
      op: "fs_delete",
      capability: "workspace",
      path: "'out'",
      recursive: true,
    },
    {
      id: "done",
      op: "return",
      exit_code: 0,
      body: {
        target: "steps.target",
        before: "steps.before",
        removed: "steps.removed.deleted",
        after: "steps.after",
        again: "steps.again.deleted",
        base: "path.basename(steps.target)",
        rel: "path.relative('out/deep', 'out/x/y.txt')",
        norm: "path.normalize('a\\\\b//c/./d/..')",
      },
    },
  ],
};

function project(files: Record<string, unknown>, assets: Record<string, string> = {}): string {
  const dir = mkdtempSync(join(tmpdir(), "mmx-m15-"));
  const all: Record<string, unknown> = { "ir/models/m15.mmx.json": MODEL, ...files };
  for (const [rel, doc] of Object.entries(all)) {
    mkdirSync(join(dir, rel, ".."), { recursive: true });
    writeFileSync(join(dir, rel), JSON.stringify(doc, null, 2), "utf8");
  }
  for (const [name, text] of Object.entries(assets)) {
    mkdirSync(join(dir, "assets", name, ".."), { recursive: true });
    writeFileSync(join(dir, "assets", name), text, "utf8");
  }
  return dir;
}

async function codesFor(files: Record<string, unknown>, assets?: Record<string, string>) {
  const dir = project(files, assets);
  try {
    const report = await verifyProject(dir);
    return report.diagnostics.map((d) => d.code);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

const BANNER = { "banner.txt": "hello\r\nworld\n" };

describe("M15: fs_exists, fs_delete, path.*, assets, fs_roots", () => {
  test("accepts the new ops, path.*, asset.text and fs_roots", async () => {
    expect(await codesFor({ "ir/commands/tidy.mmx.json": TIDY }, BANNER)).toEqual([]);
  });

  test("fs ops need an fs capability (MMX-E003)", async () => {
    const steps = [
      { id: "probe", op: "fs_exists", capability: "main_db", path: "'x'" },
      { id: "done", op: "return", exit_code: 0, body: { ok: "steps.probe" } },
    ];
    expect(
      await codesFor({ "ir/commands/tidy.mmx.json": { ...TIDY, fs_roots: undefined, steps } }),
    ).toEqual(["MMX-E003"]);
  });

  test("asset.text takes one literal name of a file under assets/ (MMX-E003, MMX-E004)", async () => {
    const withContent = (content: string) => ({
      ...TIDY,
      steps: TIDY.steps.map((s) => (s.id === "wrote" ? { ...s, content } : s)),
    });
    expect(
      await codesFor(
        { "ir/commands/tidy.mmx.json": withContent("asset.text('missing.txt')") },
        BANNER,
      ),
    ).toEqual(["MMX-E003"]);
    expect(
      await codesFor(
        { "ir/commands/tidy.mmx.json": withContent("asset.text(steps.target)") },
        BANNER,
      ),
    ).toEqual(["MMX-E004"]);
  });

  test("fs_roots names an fs capability and a string flag (MMX-E003, MMX-E004)", async () => {
    expect(
      await codesFor(
        { "ir/commands/tidy.mmx.json": { ...TIDY, fs_roots: { main_db: "root" } } },
        BANNER,
      ),
    ).toEqual(["MMX-E003"]);
    expect(
      await codesFor(
        { "ir/commands/tidy.mmx.json": { ...TIDY, fs_roots: { workspace: "nope" } } },
        BANNER,
      ),
    ).toEqual(["MMX-E004"]);
  });

  test("code generation: assets embedded once, only referenced assets, new members only when used", () => {
    const dir = project({ "ir/commands/tidy.mmx.json": TIDY }, { ...BANNER, "unused.txt": "x" });
    try {
      const result = compileProject(readProjectSource(dir));
      expect(result.exitCode).toBe(0);
      const file = (p: string) => result.outputs.find((f) => f.relPath === p)?.content ?? "";
      const assets = file("generated/assets.ts");
      expect(assets).toContain('"banner.txt": "hello\\nworld\\n",');
      expect(assets).not.toContain("unused.txt");
      const cmd = file("generated/commands/tidy.ts");
      expect(cmd).toContain('import { asset } from "../assets.ts";');
      expect(cmd).toContain(
        "const env = { ...deps.env, WORKSPACE_DIR: input.flags.root ?? deps.env.WORKSPACE_DIR };",
      );
      const runtime = file("generated/runtime.ts");
      expect(runtime).toContain("export const path = {");
      expect(runtime).toContain("exists(rootDir: string, relPath: string): boolean {");
      expect(runtime).toContain("rmSync as fsRmSync");
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test("runs: writes, checks, deletes inside the root given by a flag", async () => {
    const dir = resolve(process.cwd(), ".mmx-tmp/m15-tidy");
    rmSync(dir, { recursive: true, force: true });
    const src = project({ "ir/commands/tidy.mmx.json": TIDY }, BANNER);
    mkdirSync(dir, { recursive: true });
    for (const sub of ["ir", "assets"]) {
      cpSync(join(src, sub), join(dir, sub), { recursive: true });
    }
    rmSync(src, { recursive: true, force: true });
    const built = await buildProject(dir);
    expect(built.exitCode).toBe(0);

    const work = resolve(dir, "work");
    mkdirSync(work, { recursive: true });
    const mod = (await import(pathToFileURL(resolve(dir, "generated/index.ts")).href)) as {
      createSqliteDatabase: (f?: string) => { close: () => void };
      loadEnv: (src: Record<string, string>) => Record<string, unknown>;
      commands: {
        tidy: (deps: {
          db: unknown;
          env: Record<string, unknown>;
          fetchImpl: typeof fetch;
          flags: Record<string, unknown>;
        }) => Promise<{ exitCode: number; json?: unknown }>;
      };
    };
    const db = mod.createSqliteDatabase(":memory:");
    try {
      const env = mod.loadEnv({ DATABASE_URL: "sqlite://:memory:", WORKSPACE_DIR: "/nonexistent" });
      const out = await mod.commands.tidy({ db, env, fetchImpl: fetch, flags: { root: work } });
      expect(out.exitCode).toBe(0);
      expect(out.json).toEqual({
        target: "out/deep/note.txt",
        before: true,
        removed: true,
        after: false,
        again: false,
        base: "note.txt",
        rel: "../x/y.txt",
        norm: "a/b/c",
      });
      expect(existsSync(resolve(work, "out"))).toBe(false);
    } finally {
      db.close();
    }
  }, 120000);
});
