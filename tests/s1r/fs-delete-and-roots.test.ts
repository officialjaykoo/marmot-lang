import { describe, expect, test } from "bun:test";
import {
  cpSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { buildProject } from "../../src/transpiler/index.ts";
import { verifyProject } from "../../src/verifier/index.ts";

// S1.R R2 (fs_delete.not_found_error) and R3 (fs_roots without the flag), docs/spec/06 5.2.

const MODEL = {
  schema_version: "0.1",
  kind: "model",
  domain: "s1rfs",
  env: [
    { name: "DATABASE_URL", type: "string", required: true },
    { name: "WORKSPACE_DIR", type: "string", required: true },
  ],
  capabilities: [
    { id: "main_db", type: "sqlite", url: { $env: "DATABASE_URL" } },
    { id: "workspace", type: "fs", url: { $env: "WORKSPACE_DIR" } },
  ],
  errors: [{ code: "NOT_THERE", http_status: 404, message: "Nothing to delete" }],
};

const REMOVE = {
  schema_version: "0.1",
  kind: "command",
  id: "remove",
  uses: ["ir/models/s1rfs.mmx.json"],
  cli: { name: "remove" },
  input: { flags: { target: { type: "string" } } },
  steps: [
    {
      id: "gone",
      op: "fs_delete",
      capability: "workspace",
      path: "input.flags.target",
      not_found_error: "NOT_THERE",
    },
    { id: "done", op: "return", exit_code: 0, body: { deleted: "steps.gone.deleted" } },
  ],
};

const STASH = {
  schema_version: "0.1",
  kind: "command",
  id: "stash",
  uses: ["ir/models/s1rfs.mmx.json"],
  cli: { name: "stash" },
  input: { flags: { root: { type: "string", nullable: true } } },
  fs_roots: { workspace: "root" },
  steps: [
    {
      id: "wrote",
      op: "fs_write",
      capability: "workspace",
      path: "'note.txt'",
      content: "'hello'",
    },
    { id: "text", op: "fs_read", capability: "workspace", path: "'note.txt'" },
    { id: "done", op: "return", exit_code: 0, body: { text: "steps.text.content" } },
  ],
};

function writeProject(dir: string, files: Record<string, unknown>): void {
  for (const [rel, doc] of Object.entries(files)) {
    mkdirSync(join(dir, rel, ".."), { recursive: true });
    writeFileSync(join(dir, rel), JSON.stringify(doc, null, 2), "utf8");
  }
}

interface CommandResult {
  exitCode: number;
  stdout?: string;
  json?: unknown;
  errorCode?: string;
}

type Command = (deps: {
  db: unknown;
  env: Record<string, unknown>;
  fetchImpl: typeof fetch;
  flags: Record<string, unknown>;
}) => Promise<CommandResult>;

async function build(name: string, files: Record<string, unknown>) {
  const dir = resolve(process.cwd(), `.mmx-tmp/${name}`);
  rmSync(dir, { recursive: true, force: true });
  const src = mkdtempSync(join(tmpdir(), "mmx-s1r-fs-"));
  writeProject(src, files);
  cpSync(join(src, "ir"), join(dir, "ir"), { recursive: true });
  rmSync(src, { recursive: true, force: true });
  const built = await buildProject(dir);
  expect(built.exitCode).toBe(0);
  const mod = (await import(pathToFileURL(resolve(dir, "generated/index.ts")).href)) as {
    createSqliteDatabase: (f?: string) => { close: () => void };
    loadEnv: (src: Record<string, string>) => Record<string, unknown>;
    commands: Record<string, Command>;
  };
  return { dir, mod };
}

describe("S1.R R2: fs_delete not_found_error", () => {
  test("a missing path fails with the domain error; an existing file is deleted", async () => {
    const { dir, mod } = await build("s1r-fs-delete", {
      "ir/models/s1rfs.mmx.json": MODEL,
      "ir/commands/remove.mmx.json": REMOVE,
    });
    const work = resolve(dir, "work");
    mkdirSync(work, { recursive: true });
    writeFileSync(join(work, "present.txt"), "x", "utf8");
    const db = mod.createSqliteDatabase(":memory:");
    try {
      const env = mod.loadEnv({ DATABASE_URL: "sqlite://:memory:", WORKSPACE_DIR: work });
      const remove = mod.commands.remove;
      expect(remove).toBeDefined();

      const missing = await remove?.({
        db,
        env,
        fetchImpl: fetch,
        flags: { target: "absent.txt" },
      });
      expect(missing?.errorCode).toBe("NOT_THERE");
      expect(missing?.exitCode).not.toBe(0);
      expect(missing?.exitCode).toBe(1);

      const existing = await remove?.({
        db,
        env,
        fetchImpl: fetch,
        flags: { target: "present.txt" },
      });
      expect(existing?.exitCode).toBe(0);
      expect(existing?.json).toEqual({ deleted: true });
      expect(existsSync(join(work, "present.txt"))).toBe(false);

      // The file is gone now, so the same call fails the second time.
      const again = await remove?.({
        db,
        env,
        fetchImpl: fetch,
        flags: { target: "present.txt" },
      });
      expect(again?.errorCode).toBe("NOT_THERE");
    } finally {
      db.close();
    }
  }, 120000);

  test("an undeclared not_found_error code is MMX-E003", async () => {
    const dir = mkdtempSync(join(tmpdir(), "mmx-s1r-fs-e003-"));
    try {
      const bad = {
        ...REMOVE,
        steps: REMOVE.steps.map((s) =>
          s.id === "gone" ? { ...s, not_found_error: "UNDECLARED_CODE" } : s,
        ),
      };
      writeProject(dir, {
        "ir/models/s1rfs.mmx.json": MODEL,
        "ir/commands/remove.mmx.json": bad,
      });
      const report = await verifyProject(dir);
      expect(report.diagnostics.map((d) => d.code)).toEqual(["MMX-E003"]);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});

describe("S1.R R3: fs_roots default (no flag) and flag override", () => {
  test("without the flag the env root is used; with the flag the flag root is used", async () => {
    const { dir, mod } = await build("s1r-fs-roots", {
      "ir/models/s1rfs.mmx.json": MODEL,
      "ir/commands/stash.mmx.json": STASH,
    });
    const rootA = resolve(dir, "rootA");
    const rootB = resolve(dir, "rootB");
    mkdirSync(rootA, { recursive: true });
    mkdirSync(rootB, { recursive: true });
    const db = mod.createSqliteDatabase(":memory:");
    try {
      const env = mod.loadEnv({ DATABASE_URL: "sqlite://:memory:", WORKSPACE_DIR: rootA });
      const stash = mod.commands.stash;
      expect(stash).toBeDefined();

      const withoutFlag = await stash?.({ db, env, fetchImpl: fetch, flags: {} });
      expect(withoutFlag?.exitCode).toBe(0);
      expect(withoutFlag?.json).toEqual({ text: "hello" });
      expect(readFileSync(join(rootA, "note.txt"), "utf8")).toBe("hello");
      expect(existsSync(join(rootB, "note.txt"))).toBe(false);

      rmSync(join(rootA, "note.txt"));
      const withFlag = await stash?.({ db, env, fetchImpl: fetch, flags: { root: rootB } });
      expect(withFlag?.exitCode).toBe(0);
      expect(withFlag?.json).toEqual({ text: "hello" });
      expect(readFileSync(join(rootB, "note.txt"), "utf8")).toBe("hello");
      expect(existsSync(join(rootA, "note.txt"))).toBe(false);
    } finally {
      db.close();
    }
  }, 120000);
});
