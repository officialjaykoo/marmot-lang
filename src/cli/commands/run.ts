import { existsSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { buildProject } from "../../transpiler/index.ts";

export interface RunCommandOptions {
  source?: string;
  dlq?: string;
  manifest?: string;
  db?: string;
  build?: boolean;
}

function isObject(v: unknown): v is Record<string, unknown> {
  return typeof v === "object" && v !== null;
}

type JobFn = (opts: {
  db?: { close(): void };
  env?: Record<string, string | undefined>;
  sourcePath?: string;
  dlqPath?: string;
  manifestPath?: string;
}) => Promise<{
  total_rows: number;
  succeeded: number;
  skipped: number;
  failed: number;
  duration_ms: number;
  input_sha256: string;
  db: { close(): void };
}>;

export async function runJobCommand(
  jobId: string,
  targetDirInput = ".",
  options: RunCommandOptions = {},
): Promise<number> {
  const rootDir = resolve(process.cwd(), targetDirInput);
  if (options.build !== false) {
    const buildRes = await buildProject(rootDir);
    if (buildRes.exitCode !== 0) {
      console.error(`mmx run build failed: ${buildRes.errorMessage ?? buildRes.exitCode}`);
      return buildRes.exitCode;
    }
  }

  const jobFile = resolve(rootDir, `generated/jobs/${jobId}.ts`);
  const clientFile = resolve(rootDir, "generated/db/client.ts");
  const envFile = resolve(rootDir, "generated/env.ts");
  if (!existsSync(jobFile) || !existsSync(clientFile) || !existsSync(envFile)) {
    console.error(`Generated job artifacts missing for '${jobId}'. Run 'mmx build' first.`);
    return 1;
  }

  const jobMod: unknown = await import(pathToFileURL(jobFile).href);
  const clientMod: unknown = await import(pathToFileURL(clientFile).href);
  const envMod: unknown = await import(pathToFileURL(envFile).href);

  const fnKey = `run_${jobId}`;
  if (
    !isObject(jobMod) ||
    typeof jobMod[fnKey] !== "function" ||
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
  ) => Record<string, string>;
  const createSqliteDatabase = clientMod.createSqliteDatabase as (f?: string) => { close(): void };
  const runFn = jobMod[fnKey] as JobFn;

  const envInput = options.db ? { ...process.env, DATABASE_URL: options.db } : { ...process.env };
  const env = loadEnv(envInput);
  const dbUrl = options.db ?? (typeof env.DATABASE_URL === "string" ? env.DATABASE_URL : "");
  const dbPath = dbUrl.startsWith("sqlite://") ? dbUrl.slice("sqlite://".length) : ":memory:";
  const db = createSqliteDatabase(dbPath || ":memory:");

  try {
    const runOpts: Parameters<JobFn>[0] = { db, env };
    if (options.source !== undefined) {
      runOpts.sourcePath = resolve(process.cwd(), options.source);
    }
    if (options.dlq !== undefined) {
      runOpts.dlqPath = resolve(process.cwd(), options.dlq);
    }
    if (options.manifest !== undefined) {
      runOpts.manifestPath = resolve(process.cwd(), options.manifest);
    }
    const res = await runFn(runOpts);
    console.log(
      JSON.stringify(
        {
          job_id: jobId,
          total_rows: res.total_rows,
          succeeded: res.succeeded,
          skipped: res.skipped,
          failed: res.failed,
          duration_ms: res.duration_ms,
          input_sha256: res.input_sha256,
        },
        null,
        2,
      ),
    );
    return 0;
  } catch (err) {
    console.error(`mmx run failed: ${err instanceof Error ? err.message : String(err)}`);
    return 1;
  } finally {
    db.close();
  }
}
