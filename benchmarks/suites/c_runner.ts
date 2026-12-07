import { cpSync, mkdirSync, rmSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { eq } from "drizzle-orm";
import type { SQLiteTableWithColumns } from "drizzle-orm/sqlite-core";
import type { Hono } from "hono";
import { buildProject } from "../../src/transpiler/index.ts";

export type FetchLike = (input: string | URL | Request, init?: RequestInit) => Promise<Response>;

export interface LoadedCAppFactory {
  readonly workDir: string;
  createInstance(
    envOverrides?: Record<string, string>,
    fetchImpl?: FetchLike,
  ): {
    app: Hono;
    seed(tableName: string, rows: Record<string, unknown>[]): void;
    getAccountBalance(id: string): Promise<string | undefined>;
    close(): void;
  };
  mintToken(claims: { sub: string; role: string }): Promise<string>;
  cleanup(): void;
}

interface GeneratedDb {
  readonly orm: {
    select(): {
      from(table: unknown): {
        where(cond: unknown): Promise<Record<string, unknown>[]>;
      };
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
    mintToken: (claims) => authMod.createAuthToken(claims, "mmx-dev-secret"),
    cleanup: () => rmSync(workDir, { recursive: true, force: true }),
  };
}
