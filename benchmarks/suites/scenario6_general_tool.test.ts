import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import type { GeneralToolInstance, ToolRunResult } from "./general_tool_contract.ts";
import { GENERAL_TOOL_GROUPS } from "./general_tool_groups.ts";

// Scenario 6 — general-purpose tool (Step 0). Same black-box checks for A1, A2, B, and C.

const sha256 = (s: string): string => createHash("sha256").update(s, "utf8").digest("hex");
const HELLO_DIGEST = sha256("hello-marmot|1.2.0|cli,ir");
const HELLO_SPEC = JSON.stringify({
  name: "Hello Marmot",
  version: "1.2.0",
  tags: ["ir", "cli", "ir"],
});
const HELLO_MARKDOWN = `# Hello Marmot (1.2.0)\n\nDigest: ${HELLO_DIGEST}\n\n- \`cli\`\n- \`ir\`\n`;

interface SafeRun extends ToolRunResult {
  readonly crashed: boolean;
}

async function runSafe(
  tool: GeneralToolInstance,
  args: Record<string, unknown>,
  flags: Record<string, unknown> = {},
): Promise<SafeRun> {
  try {
    return { ...(await tool.genArtifact(args, flags)), crashed: false };
  } catch (err) {
    return { exitCode: -1, stdout: "", stderr: String(err), crashed: true };
  }
}

function writeWs(ws: string, rel: string, content: string): void {
  const abs = join(ws, rel);
  mkdirSync(dirname(abs), { recursive: true });
  writeFileSync(abs, content, "utf8");
}

function stderrCode(res: ToolRunResult): string {
  const parsed = JSON.parse(res.stderr.trim()) as { error: { code: string } };
  return parsed.error.code;
}

for (const group of GENERAL_TOOL_GROUPS) {
  describe(`Scenario 6 general tool — ${group.id} (${group.label})`, () => {
    let root: string;
    let ws: string;
    let tool: GeneralToolInstance;

    beforeAll(async () => {
      root = mkdtempSync(join(tmpdir(), `mmx-bench6-${group.id}-`));
      ws = join(root, "workspace");
      mkdirSync(ws, { recursive: true });
      writeWs(ws, "input/hello.json", HELLO_SPEC);
      writeWs(
        ws,
        "input/bad_version.json",
        JSON.stringify({ name: "Broken", version: "one.two.x", tags: [] }),
      );
      writeWs(ws, "input/malformed.json", "{ not json");
      writeFileSync(join(root, "outside.json"), HELLO_SPEC, "utf8");
      tool = await group.create(ws);
    }, 120_000);

    afterAll(() => {
      tool.close();
      rmSync(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
    });

    test("library: normalizes name and tags, hashes deterministically", async () => {
      const out = await tool.hashSpec({
        name: "  Hello, Marmot!  ",
        version: "1.2.0",
        tags: ["cli", " IR ", "cli", "  "],
      });
      expect(out).toEqual({
        ok: true,
        value: { slug: "hello-marmot", version: "1.2.0", tag_count: 2, digest: HELLO_DIGEST },
      });
    });

    test("library: rejects non-semantic versions with INVALID_VERSION", async () => {
      for (const version of ["one.two", "1.2.x", "v1.2.3"]) {
        expect(await tool.hashSpec({ name: "X", version, tags: [] })).toEqual({
          ok: false,
          code: "INVALID_VERSION",
        });
      }
    });

    test("command: writes markdown to dist/, prints JSON, records one row (in order)", async () => {
      const res = await runSafe(tool, { spec_path: "input/hello.json" });
      expect(res.exitCode).toBe(0);
      expect(JSON.parse(res.stdout)).toEqual({
        output_path: "dist/hello-marmot.md",
        digest: HELLO_DIGEST,
      });
      expect(readFileSync(join(ws, "dist/hello-marmot.md"), "utf8")).toBe(HELLO_MARKDOWN);
      expect(await tool.artifactRows()).toEqual([
        {
          slug: "hello-marmot",
          name: "Hello Marmot",
          version: "1.2.0",
          tag_count: 2,
          digest: HELLO_DIGEST,
        },
      ]);
    });

    test("command: --out-dir changes the output folder; rerun is byte-identical", async () => {
      const res = await runSafe(tool, { spec_path: "input/hello.json" }, { out_dir: "out/docs" });
      expect(res.exitCode).toBe(0);
      expect(JSON.parse(res.stdout)).toEqual({
        output_path: "out/docs/hello-marmot.md",
        digest: HELLO_DIGEST,
      });
      expect(readFileSync(join(ws, "out/docs/hello-marmot.md"), "utf8")).toBe(HELLO_MARKDOWN);
      expect(await tool.artifactRows()).toHaveLength(2);
    });

    test("command: missing spec file exits 1 with SPEC_NOT_FOUND on stderr", async () => {
      const res = await runSafe(tool, { spec_path: "input/missing.json" });
      expect(res.crashed).toBe(false);
      expect(res.exitCode).toBe(1);
      expect(res.stdout).toBe("");
      expect(stderrCode(res)).toBe("SPEC_NOT_FOUND");
    });

    test("command: invalid version in the spec exits 1 with INVALID_VERSION and writes nothing", async () => {
      const res = await runSafe(tool, { spec_path: "input/bad_version.json" });
      expect(res.crashed).toBe(false);
      expect(res.exitCode).toBe(1);
      expect(stderrCode(res)).toBe("INVALID_VERSION");
      expect(existsSync(join(ws, "dist/broken.md"))).toBe(false);
    });

    test("command: missing spec_path argument exits 2 with INVALID_ARGUMENTS", async () => {
      const res = await runSafe(tool, {});
      expect(res.crashed).toBe(false);
      expect(res.exitCode).toBe(2);
      expect(stderrCode(res)).toBe("INVALID_ARGUMENTS");
    });

    test("command: paths outside the workspace and malformed specs fail without side effects", async () => {
      const before = (await tool.artifactRows()).length;
      for (const spec_path of ["../outside.json", "input/malformed.json"]) {
        const res = await runSafe(tool, { spec_path });
        expect(res.crashed).toBe(false);
        expect(res.exitCode).toBe(1);
      }
      expect(await tool.artifactRows()).toHaveLength(before);
    });
  });
}
