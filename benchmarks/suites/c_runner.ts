import { cpSync, mkdirSync, rmSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { eq } from "drizzle-orm";
import type { SQLiteTableWithColumns } from "drizzle-orm/sqlite-core";
import type { Hono } from "hono";
import { buildProject } from "../../src/transpiler/index.ts";

export type FetchLike = (input: string | URL | Request, init?: RequestInit) => Promise<Response>;

export interface RequestApp {
  request(path: string, init?: RequestInit): Response | Promise<Response>;
}

export function wrapFetchAsRequestApp(fetchFn: (req: Request) => Promise<Response>): RequestApp {
  return {
    request(path: string, init?: RequestInit): Promise<Response> {
      const normalized = path.startsWith("http")
        ? path
        : `http://local${path.startsWith("/") ? path : `/${path}`}`;
      return fetchFn(new Request(normalized, init));
    },
  };
}

export interface LoadedCAppFactory {
  readonly workDir: string;
  createInstance(
    envOverrides?: Record<string, string>,
    fetchImpl?: FetchLike,
  ): {
    app: Hono;
    orm: GeneratedDb["orm"];
    seed(tableName: string, rows: Record<string, unknown>[]): void;
    getAccountBalance(id: string): Promise<string | undefined>;
    close(): void;
  };
  readonly schema: Record<string, unknown>;
  mintToken(claims: { sub: string; role: string }): Promise<string>;
  cleanup(): void;
}

export interface LoadedCJobRunner {
  readonly workDir: string;
  runJob(opts: {
    sourcePath: string;
    dlqPath: string;
    env: Record<string, string>;
  }): Promise<{
    total_rows: number;
    succeeded: number;
    skipped: number;
    failed: number;
    duration_ms: number;
    db: GeneratedDb;
  }>;
  readonly schema: Record<string, unknown>;
  cleanup(): void;
}

interface GeneratedDb {
  readonly orm: {
    select(): {
      from(table: unknown): {
        where(cond: unknown): Promise<Record<string, unknown>[]>;
      } & PromiseLike<Record<string, unknown>[]>;
    };
  };
  seed(tableName: string, rows: Record<string, unknown>[]): void;
  close(): void;
}

interface GeneratedModuleSet {
  createApp: (opts: {
    db: GeneratedDb;
    env: Record<string, unknown>;
    fetchImpl?: FetchLike;
  }) => { app: Hono };
  createSqliteDatabase: (filename?: string) => GeneratedDb;
  loadEnv: (src: Record<string, string | undefined>) => Record<string, unknown>;
  createAuthToken: (claims: { sub: string; role: string }, secret?: string) => Promise<string>;
  sqliteSchema?: {
    accounts?: SQLiteTableWithColumns<{
      name: "accounts";
      schema: undefined;
      columns: Record<string, never>;
      dialect: "sqlite";
    }>;
  };
}

function isObject(val: unknown): val is Record<string, unknown> {
  return typeof val === "object" && val !== null;
}

function isGeneratedAppModule(val: unknown): val is Pick<GeneratedModuleSet, "createApp"> {
  return isObject(val) && "createApp" in val;
}

function isGeneratedClientModule(
  val: unknown,
): val is Pick<GeneratedModuleSet, "createSqliteDatabase"> {
  return isObject(val) && "createSqliteDatabase" in val;
}

function isGeneratedEnvModule(val: unknown): val is Pick<GeneratedModuleSet, "loadEnv"> {
  return isObject(val) && "loadEnv" in val;
}

function isGeneratedAuthModule(val: unknown): val is Pick<GeneratedModuleSet, "createAuthToken"> {
  return isObject(val) && "createAuthToken" in val;
}

export async function buildAndLoadCApp(
  sourceIrProjectDir: string,
  tmpName: string,
): Promise<LoadedCAppFactory> {
  const workDir = resolve(process.cwd(), ".mmx-tmp", tmpName);
  rmSync(workDir, { recursive: true, force: true });
  mkdirSync(workDir, { recursive: true });
  cpSync(resolve(process.cwd(), sourceIrProjectDir), workDir, { recursive: true });

  const buildRes = await buildProject(workDir);
  if (buildRes.exitCode !== 0) {
    throw new Error(
      `Failed to build MMX-IR project '${sourceIrProjectDir}': exitCode=${buildRes.exitCode} ${buildRes.typecheck?.rawOutput ?? buildRes.errorMessage ?? ""}`,
    );
  }

  const appMod: unknown = await import(pathToFileURL(resolve(workDir, "generated/app.ts")).href);
  const clientMod: unknown = await import(
    pathToFileURL(resolve(workDir, "generated/db/client.ts")).href
  );
  const envMod: unknown = await import(pathToFileURL(resolve(workDir, "generated/env.ts")).href);
  const authMod: unknown = await import(
    pathToFileURL(resolve(workDir, "generated/middleware/auth.ts")).href
  );
  const schemaMod: unknown = await import(
    pathToFileURL(resolve(workDir, "generated/db/schema.ts")).href
  );

  if (
    !isGeneratedAppModule(appMod) ||
    !isGeneratedClientModule(clientMod) ||
    !isGeneratedEnvModule(envMod) ||
    !isGeneratedAuthModule(authMod)
  ) {
    throw new Error(`Loaded generated modules from '${workDir}' did not match expected exports`);
  }

  return {
    workDir,
    createInstance(envOverrides?: Record<string, string>, fetchImpl?: FetchLike) {
      const env = envMod.loadEnv({
        DATABASE_URL: "sqlite://:memory:",
        AUTH_SECRET: "mmx-dev-secret",
        ...(envOverrides ?? {}),
      });
      const db = clientMod.createSqliteDatabase(":memory:");
      const opts: {
        db: GeneratedDb;
        env: Record<string, unknown>;
        fetchImpl?: FetchLike;
      } = { db, env };
      if (fetchImpl !== undefined) {
        opts.fetchImpl = fetchImpl;
      }
      const { app } = appMod.createApp(opts);

      return {
        app,
        orm: db.orm,
        seed: (table, rows) => db.seed(table, rows),
        async getAccountBalance(id: string): Promise<string | undefined> {
          if (!isObject(schemaMod) || !isObject(schemaMod.sqliteSchema)) {
            return undefined;
          }
          const accountsTbl = schemaMod.sqliteSchema.accounts;
          if (!isObject(accountsTbl) || !("id" in accountsTbl)) {
            return undefined;
          }
          const idCol = (accountsTbl as { id: Parameters<typeof eq>[0] }).id;
          const rows = await db.orm.select().from(accountsTbl).where(eq(idCol, id));
          const first = rows[0];
          if (!first || typeof first.balance !== "string") {
            return undefined;
          }
          return first.balance;
        },
        close: () => db.close(),
      };
    },
    schema: isObject(schemaMod) && isObject(schemaMod.sqliteSchema) ? schemaMod.sqliteSchema : {},
    mintToken: (claims) => authMod.createAuthToken(claims, "mmx-dev-secret"),
    cleanup: () => rmSync(workDir, { recursive: true, force: true }),
  };
}

type RunJobFn = (opts: {
  sourcePath: string;
  dlqPath: string;
  env: Record<string, string>;
}) => Promise<{
  total_rows: number;
  succeeded: number;
  skipped: number;
  failed: number;
  duration_ms: number;
  db: GeneratedDb;
}>;

interface QueryableOrm {
  select(): {
    from(table: unknown): {
      where(cond: unknown): Promise<Record<string, unknown>[]>;
    } & PromiseLike<Record<string, unknown>[]>;
  };
}

export async function queryTableRows(
  orm: QueryableOrm,
  schema: Record<string, unknown>,
  tableName: string,
  filter?: { col: string; value: string },
): Promise<Record<string, unknown>[]> {
  const tbl = schema[tableName];
  if (!isObject(tbl)) {
    return [];
  }
  if (!filter) {
    return orm.select().from(tbl);
  }
  const colVal = tbl[filter.col];
  if (!colVal) {
    return [];
  }
  return orm
    .select()
    .from(tbl)
    .where(eq(colVal as Parameters<typeof eq>[0], filter.value));
}

export async function buildAndLoadCJob(
  sourceIrProjectDir: string,
  tmpName: string,
  jobId: string,
): Promise<LoadedCJobRunner> {
  const workDir = resolve(process.cwd(), ".mmx-tmp", tmpName);
  rmSync(workDir, { recursive: true, force: true });
  mkdirSync(workDir, { recursive: true });
  cpSync(resolve(process.cwd(), sourceIrProjectDir), workDir, { recursive: true });

  const buildRes = await buildProject(workDir);
  if (buildRes.exitCode !== 0) {
    throw new Error(
      `Failed to build MMX-IR job project '${sourceIrProjectDir}': exitCode=${buildRes.exitCode} ${buildRes.typecheck?.rawOutput ?? buildRes.errorMessage ?? ""}`,
    );
  }

  const jobMod: unknown = await import(
    pathToFileURL(resolve(workDir, `generated/jobs/${jobId}.ts`)).href
  );
  const schemaMod: unknown = await import(
    pathToFileURL(resolve(workDir, "generated/db/schema.ts")).href
  );

  const fnKey = `run_${jobId}`;
  if (!isObject(jobMod) || typeof jobMod[fnKey] !== "function") {
    throw new Error(`Generated job module missing export '${fnKey}'`);
  }
  const runFn = jobMod[fnKey] as RunJobFn;

  return {
    workDir,
    runJob: (opts) => runFn(opts),
    schema: isObject(schemaMod) && isObject(schemaMod.sqliteSchema) ? schemaMod.sqliteSchema : {},
    cleanup: () => rmSync(workDir, { recursive: true, force: true }),
  };
}
