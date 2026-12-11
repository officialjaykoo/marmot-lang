import { existsSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { buildProject } from "../../transpiler/index.ts";

export interface ExecCommandOptions {
  argsJson?: string;
  flagsJson?: string;
  db?: string;
  build?: boolean;
}

function isObject(v: unknown): v is Record<string, unknown> {
  return typeof v === "object" && v !== null;
}

type CommandExecutor = (opts: {
  db: { close(): void };
  env: Record<string, unknown>;
  fetchImpl: typeof fetch;
  args?: Record<string, unknown>;
  flags?: Record<string, unknown>;
}) => Promise<{ exitCode: number; stdout: string; stderr?: string }>;

export async function runExecCommand(
  cmdId: string,
  targetDirInput = ".",
  options: ExecCommandOptions = {},
): Promise<number> {
  const rootDir = resolve(process.cwd(), targetDirInput);
  if (options.build !== false) {
    const buildRes = await buildProject(rootDir);
    if (buildRes.exitCode !== 0) {
      console.error(`mmx exec build failed: ${buildRes.errorMessage ?? buildRes.exitCode}`);
      return buildRes.exitCode;
    }
  }

  const cmdFile = resolve(rootDir, `generated/commands/${cmdId}.ts`);
  const clientFile = resolve(rootDir, "generated/db/client.ts");
  const envFile = resolve(rootDir, "generated/env.ts");
  if (!existsSync(cmdFile) || !existsSync(clientFile) || !existsSync(envFile)) {
    console.error(`Generated command artifacts missing for '${cmdId}'. Run 'mmx build' first.`);
    return 1;
  }

  const cmdMod: unknown = await import(pathToFileURL(cmdFile).href);
  const clientMod: unknown = await import(pathToFileURL(clientFile).href);
  const envMod: unknown = await import(pathToFileURL(envFile).href);

  const fnKey = `run_${cmdId}`;
  if (
    !isObject(cmdMod) ||
    typeof cmdMod[fnKey] !== "function" ||
    !isObject(clientMod) ||
    typeof clientMod.createSqliteDatabase !== "function" ||
    !isObject(envMod) ||
    typeof envMod.loadEnv !== "function"
  ) {
    console.error(`Generated module missing expected exports (${fnKey})`);
    return 1;
  }

  const loadEnv = envMod.loadEnv as (
    src?: Record<string, string | undefined>,
  ) => Record<string, unknown>;
  const createSqliteDatabase = clientMod.createSqliteDatabase as (f?: string) => { close(): void };
  const runFn = cmdMod[fnKey] as CommandExecutor;

  let parsedArgs: Record<string, unknown> = {};
  let parsedFlags: Record<string, unknown> = {};
  if (options.argsJson) {
    const raw: unknown = JSON.parse(options.argsJson);
    if (isObject(raw)) {
      parsedArgs = raw;
    }
  }
  if (options.flagsJson) {
    const raw: unknown = JSON.parse(options.flagsJson);
    if (isObject(raw)) {
      parsedFlags = raw;
    }
  }

  const envInput = options.db ? { ...process.env, DATABASE_URL: options.db } : { ...process.env };
  const env = loadEnv(envInput);
  const dbUrl = options.db ?? (typeof env.DATABASE_URL === "string" ? env.DATABASE_URL : "");
  const dbPath = dbUrl.startsWith("sqlite://") ? dbUrl.slice("sqlite://".length) : ":memory:";
  const db = createSqliteDatabase(dbPath || ":memory:");

  try {
    const res = await runFn({
      db,
      env,
      fetchImpl: fetch,
      args: parsedArgs,
      flags: parsedFlags,
    });
    if (res.stdout.length > 0) {
      console.log(res.stdout);
    }
    if (res.stderr !== undefined && res.stderr.length > 0) {
      console.error(res.stderr);
    }
    return res.exitCode;
  } finally {
    db.close();
  }
}
