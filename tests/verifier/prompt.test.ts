import { describe, expect, test } from "bun:test";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { buildPromptBundle } from "../../src/cli/commands/prompt.ts";

describe("mmx prompt context bundler (Zero-API)", () => {
  test("bundles minimal endpoint schema, target IR, and compressed model summary", async () => {
    const bundle = await buildPromptBundle({
      projectDir: "fixtures/scenario1_transfer",
      scope: "ir/endpoints/transfer_funds.mmx.json",
    });

    expect(bundle.text).toContain("MMX-IR v0.1 Prompt Context");
    expect(bundle.text).toContain("transfer_funds");
    expect(bundle.text).toContain("accounts");
    expect(bundle.text).toContain("INSUFFICIENT_FUNDS");
    // Minimal schema should focus on endpoint, not include model/job root definitions
    expect(bundle.text).toContain("Mmx_endpoint");
    expect(bundle.text).not.toContain("Mmx_job");
    expect(bundle.estimatedTokens).toBeGreaterThan(100);
    // Budget history: 5200 before M11. M11 added general-purpose leaf ops (let/map/reduce/db_delete,
    // ~420 tokens) to every endpoint schema; fs_* and call are pruned when the project cannot use them.
    // M12 added `select` and `reduce.stop_when` (~140 tokens, usable everywhere); the fn-bodied
    // map/reduce fields are pruned without a callable fn. Budget 5500 -> 5600.
    // M13 added `json_any` (`ref` is pruned without type documents); M14 added the `map` TypeRef
    // (~50 tokens, usable in every document; pruned for models). Budget 5600 -> 5700.
    expect(bundle.estimatedTokens).toBeLessThan(5700);
  });

  test("includes error-log diagnostics when provided and prints token estimate on stderr via CLI", async () => {
    const dir = mkdtempSync(join(tmpdir(), "mmx-prompt-"));
    const errLogPath = join(dir, "last_verify.json");
    writeFileSync(
      errLogPath,
      JSON.stringify({
        ok: false,
        diagnostics: [
          {
            code: "MMX-E003",
            severity: "ERROR",
            file: "ir/endpoints/transfer_funds.mmx.json",
            node_id: "check_balance",
            message: "Undefined error code",
            fix_scope: "ir/endpoints/transfer_funds.mmx.json#check_balance",
          },
        ],
      }),
      "utf8",
    );

    try {
      const proc = Bun.spawn(
        [
          "bun",
          "run",
          "src/cli/index.ts",
          "prompt",
          "--project",
          "fixtures/scenario1_transfer",
          "--scope",
          "ir/endpoints/transfer_funds.mmx.json",
          "--error-log",
          errLogPath,
        ],
        { stdout: "pipe", stderr: "pipe" },
      );
      const exitCode = await proc.exited;
      const stdout = await new Response(proc.stdout).text();
      const stderr = await new Response(proc.stderr).text();

      expect(exitCode).toBe(0);
      expect(stdout).toContain("MMX-E003");
      expect(stdout).toContain("check_balance");
      expect(stderr).toMatch(/estimated tokens/i);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});
