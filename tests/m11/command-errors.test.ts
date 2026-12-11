import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { CommandSchema } from "../../src/ir/schema.ts";
import { buildProject } from "../../src/transpiler/index.ts";

// Contract: a command never crashes on an expected failure.
//  - declared domain error (guard, not_found_error, error raised inside a called fn) -> exit 1
//  - invalid args/flags -> exit 2, error code INVALID_ARGUMENTS
//  - bad input data (malformed JSON, value failing a typed `let`) -> exit 1, INVALID_INPUT
//  - fs path outside the declared root -> exit 1, PATH_OUTSIDE_WORKSPACE
//  stdout stays empty, stderr carries one JSON line {"error":{"code","message"}}, result.errorCode is set.

interface CommandResult {
  readonly exitCode: number;
  readonly stdout: string;
  readonly stderr?: string;
  readonly errorCode?: string;
}

type RunCommand = (deps: {
  db: unknown;
  env: Record<string, unknown>;
  fetchImpl: typeof fetch;
  args?: Record<string, unknown>;
  flags?: Record<string, unknown>;
}) => Promise<CommandResult>;

const PROJECT_DIR = resolve(process.cwd(), ".mmx-tmp/m11-command-errors");
const WORKSPACE = resolve(PROJECT_DIR, "workspace");

let runGenArtifact: RunCommand;
let createDb: () => { close(): void };
let env: Record<string, unknown>;

beforeAll(async () => {
  rmSync(PROJECT_DIR, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
  mkdirSync(PROJECT_DIR, { recursive: true });
  cpSync(resolve(process.cwd(), "fixtures/scenario11_general_purpose"), PROJECT_DIR, {
    recursive: true,
  });
  mkdirSync(resolve(WORKSPACE, "input"), { recursive: true });
  writeFileSync(
    resolve(WORKSPACE, "input/bad_version.json"),
    JSON.stringify({ name: "Broken", version: "one.two.x", tags: [] }),
    "utf8",
  );
  writeFileSync(resolve(WORKSPACE, "input/malformed.json"), "{ not json", "utf8");
  writeFileSync(resolve(WORKSPACE, "input/wrong_shape.json"), JSON.stringify({ name: 7 }), "utf8");
  const buildRes = await buildProject(PROJECT_DIR);
  expect(buildRes.exitCode).toBe(0);

  const cmdMod = (await import(
    pathToFileURL(resolve(PROJECT_DIR, "generated/commands/gen_artifact.ts")).href
  )) as { run_gen_artifact: RunCommand };
  const clientMod = (await import(
    pathToFileURL(resolve(PROJECT_DIR, "generated/db/client.ts")).href
  )) as { createSqliteDatabase: (f?: string) => { close(): void } };
  const envMod = (await import(pathToFileURL(resolve(PROJECT_DIR, "generated/env.ts")).href)) as {
    loadEnv: (src: Record<string, string>) => Record<string, unknown>;
  };
  runGenArtifact = cmdMod.run_gen_artifact;
  createDb = () => clientMod.createSqliteDatabase(":memory:");
  env = envMod.loadEnv({ DATABASE_URL: "sqlite://:memory:", WORKSPACE_DIR: WORKSPACE });
}, 120_000);

afterAll(() => {
  rmSync(PROJECT_DIR, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
});

async function run(args: Record<string, unknown>): Promise<CommandResult> {
  const db = createDb();
  try {
    return await runGenArtifact({ db, env, fetchImpl: fetch, args, flags: {} });
  } finally {
    db.close();
  }
}

function stderrError(res: CommandResult): { code: string; message: string } {
  const parsed = JSON.parse(res.stderr ?? "") as { error: { code: string; message: string } };
  return parsed.error;
}

describe("command error contract (exit codes instead of crashes)", () => {
  test("a declared not_found_error ends with exit 1 and the error code", async () => {
    const res = await run({ spec_path: "input/missing.json" });
    expect(res.exitCode).toBe(1);
    expect(res.errorCode).toBe("SPEC_NOT_FOUND");
    expect(res.stdout).toBe("");
    expect(stderrError(res)).toEqual({
      code: "SPEC_NOT_FOUND",
      message: "Spec file not found in workspace",
    });
  });

  test("a domain error raised inside a called fn surfaces the same way", async () => {
    const res = await run({ spec_path: "input/bad_version.json" });
    expect(res.exitCode).toBe(1);
    expect(res.errorCode).toBe("INVALID_VERSION");
  });

  test("missing or invalid arguments end with exit 2 and INVALID_ARGUMENTS", async () => {
    const res = await run({});
    expect(res.exitCode).toBe(2);
    expect(res.errorCode).toBe("INVALID_ARGUMENTS");
    expect(stderrError(res).message).toContain("spec_path");
  });

  test("malformed JSON and data that fails a typed let end with exit 1 and INVALID_INPUT", async () => {
    for (const spec_path of ["input/malformed.json", "input/wrong_shape.json"]) {
      const res = await run({ spec_path });
      expect(res.exitCode).toBe(1);
      expect(res.errorCode).toBe("INVALID_INPUT");
      expect(res.stdout).toBe("");
    }
  });

  test("a path outside the fs root ends with exit 1 and PATH_OUTSIDE_WORKSPACE", async () => {
    for (const spec_path of ["../outside.json", "/etc/passwd", "C:/Windows/win.ini"]) {
      const res = await run({ spec_path });
      expect(res.exitCode).toBe(1);
      expect(res.errorCode).toBe("PATH_OUTSIDE_WORKSPACE");
    }
  });

  test("the generated CLI prints stderr, and the generated contract test checks error_code", () => {
    const cli = readFileSync(resolve(PROJECT_DIR, "generated/cli.ts"), "utf8");
    expect(cli).toContain("console.error(res.stderr)");
    const cmdTest = readFileSync(
      resolve(PROJECT_DIR, "generated/tests/cmd_gen_artifact.test.ts"),
      "utf8",
    );
    expect(cmdTest).toContain('expect(res.errorCode).toBe("SPEC_NOT_FOUND")');
  });

  test("CommandTest.expect accepts error_code", () => {
    const parsed = CommandSchema.shape.tests.safeParse([
      { id: "fails", args: {}, expect: { exit_code: 1, error_code: "SPEC_NOT_FOUND" } },
    ]);
    expect(parsed.success).toBe(true);
  });
});
