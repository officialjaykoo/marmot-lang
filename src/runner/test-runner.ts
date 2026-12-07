import { existsSync } from "node:fs";
import { resolve } from "node:path";
import { type MappedCompilerError, parseCompilerAndTestErrors } from "../transpiler/sourcemap.ts";

export interface TestRunResult {
  ok: boolean;
  exitCode: 0 | 1 | 4;
  mappedErrors: MappedCompilerError[];
  rawOutput: string;
}

export interface RunProjectTestOptions {
  pg?: boolean;
  pgUrlOverride?: string;
}

function isDockerAvailable(): boolean {
  if (!Bun.which("docker")) {
    return false;
  }
  try {
    const proc = Bun.spawnSync(["docker", "info"], { stdout: "pipe", stderr: "pipe" });
    return proc.exitCode === 0;
  } catch {
    return false;
  }
}

async function runPostgresTestSuite(
  rootDir: string,
  pgUrlOverride?: string,
): Promise<TestRunResult> {
  const envUrl =
    pgUrlOverride !== undefined
      ? pgUrlOverride
      : (process.env.TEST_DATABASE_URL ?? process.env.DATABASE_URL ?? "");
  let connectionUrl = envUrl;
  let containerId: string | null = null;

  if (!connectionUrl) {
    if (!isDockerAvailable()) {
      return {
        ok: false,
        exitCode: 1,
        mappedErrors: [],
        rawOutput:
          "PostgreSQL test mode (--pg) requires Docker (Testcontainers) or TEST_DATABASE_URL, neither of which is available.",
      };
    }

    const startProc = Bun.spawnSync(
      [
        "docker",
        "run",
        "-d",
        "--rm",
        "-e",
        "POSTGRES_PASSWORD=postgres",
        "-e",
        "POSTGRES_DB=mmx_test",
        "-p",
        "0:5432",
        "postgres:16-alpine",
      ],
      { stdout: "pipe", stderr: "pipe" },
    );
    if (startProc.exitCode !== 0) {
      return {
        ok: false,
        exitCode: 1,
        mappedErrors: [],
        rawOutput: `Failed to start PostgreSQL container: ${startProc.stderr.toString()}`,
      };
    }
    containerId = startProc.stdout.toString().trim();
    const portProc = Bun.spawnSync(["docker", "port", containerId, "5432"], {
      stdout: "pipe",
      stderr: "pipe",
    });
    const portOut = portProc.stdout.toString().trim();
    const portMatch = /:(\d+)/.exec(portOut);
    const mappedPort = portMatch?.[1] ?? "5432";
    connectionUrl = `postgres://postgres:postgres@127.0.0.1:${mappedPort}/mmx_test`;
  }

  try {
    const proc = Bun.spawnSync(["bun", "test", "generated/tests"], {
      cwd: rootDir,
      env: { ...process.env, TEST_DATABASE_URL: connectionUrl, MMX_DIALECT: "postgres" },
      stdout: "pipe",
      stderr: "pipe",
    });
    const combined = `${proc.stdout.toString()}\n${proc.stderr.toString()}`.trim();
    if (proc.exitCode !== 0) {
      return {
        ok: false,
        exitCode: 4,
        mappedErrors: parseCompilerAndTestErrors(combined, rootDir),
        rawOutput: combined,
      };
    }
    return {
      ok: true,
      exitCode: 0,
      mappedErrors: [],
      rawOutput: combined,
    };
  } finally {
    if (containerId) {
      Bun.spawnSync(["docker", "stop", containerId], { stdout: "pipe", stderr: "pipe" });
    }
  }
}

export async function runProjectTests(
  rootDirInput = ".",
  options: RunProjectTestOptions = {},
): Promise<TestRunResult> {
  const rootDir = resolve(process.cwd(), rootDirInput);
  if (options.pg) {
    return runPostgresTestSuite(rootDir, options.pgUrlOverride);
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
