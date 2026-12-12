// Turns a marmot submission (ir/ and optionally assets/) into a Prepared benchmark subject.
import { existsSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import type { CliResult, FnOutcome, TaskInstance } from "./types.ts";
import {
  type Prepared,
  REPO_ROOT,
  copyFresh,
  domainCode,
  isRecord,
  resetDir,
  runProc,
  scrubPath,
  toPosix,
} from "./util.ts";

const MMX_CLI = resolve(REPO_ROOT, "src/cli/index.ts");

type LibFn = (deps: Record<string, unknown>) => Promise<unknown>;

interface CreatedApp {
  readonly app: { request(path: string, init?: RequestInit): Response | Promise<Response> };
}

interface Lib {
  readonly fns: Record<string, unknown>;
  readonly commands: Record<string, unknown>;
  readonly createApp: unknown;
  readonly createSqliteDatabase: unknown;
  readonly loadEnv: unknown;
}

function isLibFn(v: unknown): v is LibFn {
  return typeof v === "function";
}

function isCreateApp(v: unknown): v is (deps: Record<string, unknown>) => CreatedApp {
  return typeof v === "function";
}

function isDbFactory(v: unknown): v is (file: string) => { close?: unknown } {
  return typeof v === "function";
}

function isEnvLoader(v: unknown): v is (src: Record<string, string>) => Record<string, unknown> {
  return typeof v === "function";
}

function readLib(mod: unknown): Lib {
  if (!isRecord(mod)) {
    throw new Error("generated/index.ts did not load as a module");
  }
  return {
    fns: isRecord(mod.fns) ? mod.fns : {},
    commands: isRecord(mod.commands) ? mod.commands : {},
    createApp: mod.createApp,
    createSqliteDatabase: mod.createSqliteDatabase,
    loadEnv: mod.loadEnv,
  };
}

function isDiagnostic(
  v: unknown,
): v is { code: string; severity: string; file: string; node_id: string; message: string } {
  return (
    isRecord(v) &&
    typeof v.code === "string" &&
    typeof v.severity === "string" &&
    typeof v.file === "string" &&
    typeof v.node_id === "string" &&
    typeof v.message === "string"
  );
}

function isMappedError(v: unknown): v is { fix_scope: string; compiler_error: string } {
  return isRecord(v) && typeof v.fix_scope === "string" && typeof v.compiler_error === "string";
}

function fail(messages: string[]): Prepared {
  return { staticOk: false, staticErrors: messages.length, staticMessages: messages };
}

async function staticVerify(workDir: string): Promise<string[]> {
  const res = await runProc(
    [process.execPath, MMX_CLI, "verify", workDir, "--format", "json"],
    REPO_ROOT,
  );
  let report: unknown;
  try {
    report = JSON.parse(res.stdout);
  } catch {
    return [`mmx verify crashed: ${scrubPath(res.stderr || res.stdout, workDir).slice(0, 400)}`];
  }
  if (!isRecord(report) || !Array.isArray(report.diagnostics)) {
    return ["mmx verify produced an unexpected report"];
  }
  const errors: string[] = [];
  for (const d of report.diagnostics) {
    if (isDiagnostic(d) && d.severity === "ERROR") {
      const file = toPosix(scrubPath(d.file, workDir));
      errors.push(`${d.code} ${file}#${d.node_id}: ${scrubPath(d.message, workDir)}`);
    }
  }
  if (errors.length === 0 && res.exitCode !== 0) {
    return [`mmx verify failed (exit ${res.exitCode})`];
  }
  return errors;
}

async function staticBuild(workDir: string): Promise<string[]> {
  const res = await runProc([process.execPath, MMX_CLI, "build", workDir], REPO_ROOT);
  if (res.exitCode === 0) {
    return [];
  }
  const stderr = scrubPath(res.stderr, workDir);
  try {
    const parsed: unknown = JSON.parse(stderr);
    if (isRecord(parsed) && Array.isArray(parsed.errors)) {
      const mapped = parsed.errors.filter(isMappedError);
      if (mapped.length > 0) {
        return mapped.map((e) => `${toPosix(e.fix_scope)}: ${e.compiler_error}`);
      }
    }
  } catch {
    // not JSON: fall through to raw lines
  }
  const lines = `${res.stdout}\n${stderr}`
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter((l) => /error TS\d+|lint\/|\bERROR\b/.test(l));
  if (lines.length > 0) {
    return lines;
  }
  return [`mmx build failed (exit ${res.exitCode}): ${stderr.trim().slice(0, 400)}`];
}

function makeCreateInstance(workDir: string): () => Promise<TaskInstance> {
  let libPromise: Promise<Lib> | undefined;
  let counter = 0;
  return async () => {
    libPromise ??= import(pathToFileURL(resolve(workDir, "generated/index.ts")).href).then(
      (mod: unknown) => readLib(mod),
    );
    const lib = await libPromise;
    counter += 1;
    const workspaceDir = resolve(workDir, `ws-${counter}`);
    resetDir(workspaceDir);

    const db = isDbFactory(lib.createSqliteDatabase)
      ? lib.createSqliteDatabase(":memory:")
      : undefined;
    const env = isEnvLoader(lib.loadEnv)
      ? lib.loadEnv({ DATABASE_URL: "sqlite://:memory:", WORKSPACE_DIR: workspaceDir })
      : {};
    const base = { db, env, fetchImpl: fetch };
    let created: CreatedApp | undefined;

    return {
      workspaceDir,
      async callFn(name, args): Promise<FnOutcome> {
        const fn = lib.fns[name];
        if (!isLibFn(fn)) {
          throw new Error(`function '${name}' is not exported by the submission`);
        }
        try {
          return { ok: true, value: await fn({ ...base, args }) };
        } catch (err) {
          const code = domainCode(err);
          if (code !== undefined) {
            return { ok: false, code };
          }
          throw err;
        }
      },
      async runCommand(id, args, flags): Promise<CliResult> {
        const cmd = lib.commands[id];
        if (!isLibFn(cmd)) {
          throw new Error(`command '${id}' is not exported by the submission`);
        }
        const res = await cmd({ ...base, args, flags });
        if (!isRecord(res) || typeof res.exitCode !== "number" || typeof res.stdout !== "string") {
          throw new Error(`command '${id}' returned an invalid result`);
        }
        return {
          exitCode: res.exitCode,
          stdout: res.stdout,
          stderr: typeof res.stderr === "string" ? res.stderr : "",
        };
      },
      async request(path, init) {
        if (!isCreateApp(lib.createApp)) {
          throw new Error("the submission does not define any HTTP endpoint (no app)");
        }
        created ??= lib.createApp(base);
        return created.app.request(path, init);
      },
      close() {
        if (isRecord(db) && typeof db.close === "function") {
          db.close();
        }
      },
    };
  };
}

export async function prepareMarmot(submissionDir: string, workDir: string): Promise<Prepared> {
  if (existsSync(resolve(submissionDir, "custom"))) {
    return fail(["custom/ is not allowed in this benchmark"]);
  }
  copyFresh(submissionDir, workDir);

  const verifyErrors = await staticVerify(workDir);
  if (verifyErrors.length > 0) {
    return fail(verifyErrors);
  }
  const buildErrors = await staticBuild(workDir);
  if (buildErrors.length > 0) {
    return fail(buildErrors);
  }
  return {
    staticOk: true,
    staticErrors: 0,
    staticMessages: [],
    createInstance: makeCreateInstance(workDir),
  };
}
