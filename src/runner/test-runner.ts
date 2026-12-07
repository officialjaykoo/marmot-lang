import { existsSync } from "node:fs";
import { resolve } from "node:path";
import { type MappedCompilerError, parseCompilerAndTestErrors } from "../transpiler/sourcemap.ts";

export interface TestRunResult {
  ok: boolean;
  exitCode: 0 | 1 | 4;
  mappedErrors: MappedCompilerError[];
  rawOutput: string;
}

export async function runProjectTests(
  rootDirInput = ".",
  options: { pg?: boolean } = {},
): Promise<TestRunResult> {
  const rootDir = resolve(process.cwd(), rootDirInput);
  if (options.pg) {
    const hasPgUrl = Boolean(process.env.TEST_DATABASE_URL || process.env.DATABASE_URL);
    if (!hasPgUrl) {
      return {
        ok: false,
        exitCode: 1,
        mappedErrors: [],
        rawOutput:
          "PostgreSQL test mode (--pg) requires Docker/Testcontainers or TEST_DATABASE_URL (scheduled in Milestone 5).",
      };
    }
  }

  const testsDir = resolve(rootDir, "generated/tests");
  if (!existsSync(testsDir)) {
    return {
      ok: false,
      exitCode: 1,
      mappedErrors: [],
      rawOutput: `Generated tests directory not found at ${testsDir}. Run 'mmx build' first.`,
    };
  }

  const proc = Bun.spawnSync(["bun", "test", "generated/tests"], {
    cwd: rootDir,
    stdout: "pipe",
    stderr: "pipe",
  });

  const combined = `${proc.stdout.toString()}\n${proc.stderr.toString()}`.trim();
  if (proc.exitCode !== 0) {
    const mapped = parseCompilerAndTestErrors(combined, rootDir);
    return {
      ok: false,
      exitCode: 4,
      mappedErrors: mapped,
      rawOutput: combined,
    };
  }

  return {
    ok: true,
    exitCode: 0,
    mappedErrors: [],
    rawOutput: combined,
  };
}
