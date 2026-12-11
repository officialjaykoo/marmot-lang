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
import { MmxDocumentSchema } from "../../src/ir/schema.ts";
import { buildProject } from "../../src/transpiler/index.ts";
import { verifyProject } from "../../src/verifier/index.ts";

function makeTempProject(files: Record<string, unknown | string>): string {
  const dir = mkdtempSync(join(tmpdir(), "mmx-gpl-verify-"));
  for (const [relPath, content] of Object.entries(files)) {
    const absPath = join(dir, relPath);
    mkdirSync(join(absPath, ".."), { recursive: true });
    writeFileSync(
      absPath,
      typeof content === "string" ? content : JSON.stringify(content, null, 2),
      "utf8",
    );
  }
  return dir;
}

describe("General-Purpose MarmotLang Expansion (M11)", () => {
  test("schema supports kind:'fn', kind:'command', fs capability, and let/map/reduce/call/db_delete/fs_* ops", () => {
    const fnParsed = MmxDocumentSchema.safeParse({
      schema_version: "0.1",
      kind: "fn",
      id: "score_items",
      input: {
        items: { type: "array", items: { type: "int" } },
      },
      output: { type: "int" },
      steps: [
        {
          id: "doubled",
          op: "map",
          items: "input.items",
          item_var: "n",
          filter: "n > 0",
          expr: "math.clampInt(n, 1, 100)",
        },
        {
          id: "sum",
          op: "reduce",
          items: "steps.doubled",
          initial: "0",
          acc_var: "acc",
          item_var: "x",
          expr: "acc + x",
          returns: { type: "int" },
        },
        {
          id: "ret",
          op: "return",
          value: "steps.sum",
        },
      ],
    });
    expect(fnParsed.success).toBe(true);

    const cmdParsed = MmxDocumentSchema.safeParse({
      schema_version: "0.1",
      kind: "command",
      id: "hello_cli",
      cli: { name: "hello-cli", description: "Sample general CLI" },
      input: {
        args: { target: { type: "string", min: 1 } },
        flags: { upper: { type: "boolean", nullable: true } },
      },
      output: { type: "string" },
      steps: [
        {
          id: "msg",
          op: "let",
          type: { type: "string" },
          value:
            "input.flags.upper ? str.upper(input.args.target) : str.slugify(input.args.target)",
        },
        {
          id: "ret",
          op: "return",
          exit_code: 0,
          raw_body: "steps.msg",
        },
      ],
    });
    expect(cmdParsed.success).toBe(true);
  });

  test("verifier catches circular fn calls (MMX-E013), call arg mismatches (MMX-E004), and invalid fs capability types (MMX-E003)", async () => {
    const dir = makeTempProject({
      "ir/models/m.mmx.json": {
        schema_version: "0.1",
        kind: "model",
        domain: "m",
        env: [{ name: "DATABASE_URL", type: "string" }],
        capabilities: [{ id: "db_only", type: "sqlite", url: { $env: "DATABASE_URL" } }],
      },
      "ir/fns/fn_a.mmx.json": {
        schema_version: "0.1",
        kind: "fn",
        id: "fn_a",
        uses: ["ir/models/m.mmx.json"],
        input: { x: { type: "int" } },
        output: { type: "int" },
        steps: [
          { id: "c_b", op: "call", fn: "fn_b", args: { x: "input.x" } },
          { id: "r_a", op: "return", value: "steps.c_b" },
        ],
      },
      "ir/fns/fn_b.mmx.json": {
        schema_version: "0.1",
        kind: "fn",
        id: "fn_b",
        uses: ["ir/models/m.mmx.json"],
        input: { x: { type: "int" } },
        output: { type: "int" },
        steps: [
          { id: "c_a", op: "call", fn: "fn_a", args: { wrong_key: "input.x" } },
          { id: "bad_fs", op: "fs_read", capability: "db_only", path: "'note.txt'" },
          { id: "r_b", op: "return", value: "steps.c_a" },
        ],
      },
    });
    try {
      const report = await verifyProject(dir);
      expect(report.ok).toBe(false);
      expect(report.diagnostics.some((d) => d.code === "MMX-E013")).toBe(true);
      expect(report.diagnostics.some((d) => d.code === "MMX-E004")).toBe(true);
      expect(report.diagnostics.some((d) => d.code === "MMX-E003")).toBe(true);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test("verifies, builds, executes mmx test/exec/compile, jail checks, DB delete, library export, and scenario11_general_purpose end-to-end", async () => {
    const tmpDir = resolve(process.cwd(), ".mmx-tmp/m11-general");
    try {
      rmSync(tmpDir, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
    } catch {
      // Ignore transient Windows file lock
    }
    mkdirSync(tmpDir, { recursive: true });
    cpSync(resolve(process.cwd(), "fixtures/scenario11_general_purpose"), tmpDir, {
      recursive: true,
    });

    const workspaceDir = resolve(tmpDir, "workspace");
    mkdirSync(resolve(workspaceDir, "input"), { recursive: true });
    writeFileSync(
      resolve(workspaceDir, "input/spec.json"),
      JSON.stringify({
        name: "Marmot Core Service",
        version: "1.4.2",
        tags: ["cli", "api", "cli"],
      }),
      "utf8",
    );

    try {
      const verifyRes = await verifyProject(tmpDir);
      if (!verifyRes.ok) {
        console.error("Verify diagnostics:", verifyRes.diagnostics);
      }
      expect(verifyRes.ok).toBe(true);

      const buildRes = await buildProject(tmpDir);
      expect(buildRes.exitCode).toBe(0);

      // 1. Run `mmx test` including generated fn, command, and endpoint contract tests
      const testProc = Bun.spawn(["bun", "run", "src/cli/index.ts", "test", tmpDir], {
        stdout: "pipe",
        stderr: "pipe",
      });
      const testExit = await testProc.exited;
      if (testExit !== 0) {
        console.error("mmx test out:", await new Response(testProc.stdout).text());
        console.error("mmx test err:", await new Response(testProc.stderr).text());
      }
      expect(testExit).toBe(0);

      // 2. Import generated/index.ts library barrel directly and verify stdlib + fn + fs jail
      const indexMod = (await import(
        pathToFileURL(resolve(tmpDir, "generated/index.ts")).href
      )) as {
        createSqliteDatabase: (f?: string) => { close: () => void };
        loadEnv: (src: Record<string, string>) => Record<string, unknown>;
        createApp: (opts: { db: unknown; env: Record<string, unknown> }) => {
          app: { request: (p: string, init?: RequestInit) => Promise<Response> };
        };
        fns: {
          validate_and_hash_spec: (deps: {
            db: unknown;
            env: Record<string, unknown>;
            fetchImpl: typeof fetch;
            args: { name: string; version: string; tags: string[] };
          }) => Promise<{ slug: string; version: string; tag_count: number; digest: string }>;
        };
        str: { slugify: (s: string) => string };
        arr: { unique: <T>(a: readonly T[]) => T[]; sumInt: (a: readonly number[]) => number };
        math: { clampInt: (v: number, min: number, max: number) => number };
        fsHelpers: { resolveJailedPath: (root: string, rel: string) => string };
      };

      expect(indexMod.str.slugify("Hello Marmot 2.0")).toBe("hello-marmot-2-0");
      expect(indexMod.arr.unique(["a", "b", "a"])).toEqual(["a", "b"]);
      expect(indexMod.arr.sumInt([3, 4, 5])).toBe(12);
      expect(indexMod.math.clampInt(250, 0, 100)).toBe(100);
      expect(() => indexMod.fsHelpers.resolveJailedPath(workspaceDir, "../secret.txt")).toThrow();
      expect(() => indexMod.fsHelpers.resolveJailedPath(workspaceDir, "/etc/passwd")).toThrow();

      const dbPath = resolve(tmpDir, "gpl.sqlite");
      const db = indexMod.createSqliteDatabase(dbPath);
      try {
        const env = indexMod.loadEnv({
          DATABASE_URL: `sqlite://${dbPath}`,
          WORKSPACE_DIR: workspaceDir,
          AUTH_SECRET: "mmx-dev",
        });

        // Direct library fn call
        const fnOut = await indexMod.fns.validate_and_hash_spec({
          db,
          env,
          fetchImpl: fetch,
          args: { name: "Marmot Core", version: "2.0.1", tags: ["go", "ts", "go"] },
        });
        expect(fnOut.slug).toBe("marmot-core");
        expect(fnOut.tag_count).toBe(2);
        expect(fnOut.digest.length).toBe(64);

        // HTTP endpoint sharing same fn + db_delete CRUD
        const { app } = indexMod.createApp({ db, env });
        const postRes = await app.request("/api/artifacts", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({
            name: "Web Spec",
            version: "1.2.3",
            tags: ["api", "rest", "api"],
          }),
        });
        expect(postRes.status).toBe(201);
        const created = (await postRes.json()) as { id: string; slug: string; tag_count: number };
        expect(created.slug).toBe("web-spec");
        expect(created.tag_count).toBe(2);

        const delRes = await app.request(`/api/artifacts/${created.id}`, {
          method: "DELETE",
        });
        expect(delRes.status).toBe(200);
        const delBody = (await delRes.json()) as { deleted_count: number };
        expect(delBody.deleted_count).toBe(1);

        const delAgainRes = await app.request(`/api/artifacts/${created.id}`, {
          method: "DELETE",
        });
        expect(delAgainRes.status).toBe(404);
      } finally {
        db.close();
      }

      // 3. Execute CLI command via `mmx exec gen_artifact`
      const execProc = Bun.spawn(
        [
          "bun",
          "run",
          "src/cli/index.ts",
          "exec",
          "gen_artifact",
          tmpDir,
          "--no-build",
          "--args",
          JSON.stringify({ spec_path: "input/spec.json" }),
          "--flags",
          JSON.stringify({ out_dir: "out" }),
          "--db",
          `sqlite://${dbPath}`,
        ],
        {
          env: { ...process.env, WORKSPACE_DIR: workspaceDir },
          stdout: "pipe",
          stderr: "pipe",
        },
      );
      const execExit = await execProc.exited;
      const execOut = await new Response(execProc.stdout).text();
      if (execExit !== 0) {
        console.error("mmx exec err:", await new Response(execProc.stderr).text());
      }
      expect(execExit).toBe(0);
      expect(execOut).toContain("marmot-core-service");
      expect(existsSync(resolve(workspaceDir, "out/marmot-core-service.md"))).toBe(true);
      const mdText = readFileSync(resolve(workspaceDir, "out/marmot-core-service.md"), "utf8");
      expect(mdText).toContain("# Marmot Core Service (1.4.2)");
      expect(mdText).toContain("- `api`");

      // 4. Compile standalone native binary via `mmx compile --target cli` and invoke it
      const compiledBin = resolve(tmpDir, "bin/gpl-tool.exe");
      const compileProc = Bun.spawn(
        [
          "bun",
          "run",
          "src/cli/index.ts",
          "compile",
          tmpDir,
          "--no-build",
          "--target",
          "cli",
          "--outfile",
          compiledBin,
        ],
        { stdout: "pipe", stderr: "pipe" },
      );
      const compileExit = await compileProc.exited;
      if (compileExit !== 0) {
        console.error("mmx compile err:", await new Response(compileProc.stderr).text());
      }
      expect(compileExit).toBe(0);
      expect(existsSync(compiledBin)).toBe(true);

      const binHelpProc = Bun.spawn([compiledBin, "--help"], {
        stdout: "pipe",
        stderr: "pipe",
      });
      expect(await binHelpProc.exited).toBe(0);
      expect(await new Response(binHelpProc.stdout).text()).toContain("gen-artifact");
    } finally {
      try {
        rmSync(tmpDir, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
      } catch {
        // Ignore transient Windows cleanup timing
      }
    }
  }, 45000);
});
