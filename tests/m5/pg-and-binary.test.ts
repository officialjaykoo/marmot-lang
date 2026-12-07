import { describe, expect, test } from "bun:test";
import { existsSync, rmSync } from "node:fs";
import { resolve } from "node:path";
import { runProjectTests } from "../../src/runner/test-runner.ts";

describe("Milestone 5: PG test mode and single binary compile", () => {
  test("mmx test --pg cleanly handles missing Docker/TEST_DATABASE_URL without crashing", async () => {
    const res = await runProjectTests("fixtures/scenario1_transfer", {
      pg: true,
      pgUrlOverride: "",
    });
    expect(res.ok).toBe(false);
    expect(res.rawOutput).toContain("PostgreSQL");
  });

  test("bun build --compile produces standalone dist/mmx binary that executes --version and verify", async () => {
    const outBinary = resolve(
      process.cwd(),
      process.platform === "win32" ? "dist/mmx.exe" : "dist/mmx",
    );
    rmSync(resolve(process.cwd(), "dist"), { recursive: true, force: true });

    const compileProc = Bun.spawn(
      ["bun", "build", "--compile", "src/cli/index.ts", "--outfile", "dist/mmx"],
      { stdout: "pipe", stderr: "pipe" },
    );
    const compileExit = await compileProc.exited;
    expect(compileExit).toBe(0);
    expect(existsSync(outBinary)).toBe(true);

    const verProc = Bun.spawn([outBinary, "--version"], { stdout: "pipe", stderr: "pipe" });
    const verExit = await verProc.exited;
    const verOut = await new Response(verProc.stdout).text();
    expect(verExit).toBe(0);
    expect(verOut.trim()).toBe("0.1.0");

    const verifyProc = Bun.spawn([outBinary, "verify", "fixtures/scenario1_transfer"], {
      stdout: "pipe",
      stderr: "pipe",
    });
    const verifyExit = await verifyProc.exited;
    expect(verifyExit).toBe(0);
  }, 30000);
});
