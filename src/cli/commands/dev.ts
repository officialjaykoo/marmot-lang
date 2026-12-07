import { existsSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { buildProject } from "../../transpiler/index.ts";

export interface DevCommandOptions {
  port?: number;
  build?: boolean;
}

interface LoadedServerModules {
  createApp: (opts: {
    db: unknown;
    env: Record<string, unknown>;
    publicDir?: string;
    corsOrigin?: string;
  }) => {
    app: { fetch: (req: Request) => Promise<Response> | Response };
  };
  createSqliteDatabase: (filename?: string) => { close(): void };
  loadEnv: () => Record<string, unknown>;
}

function isObject(v: unknown): v is Record<string, unknown> {
  return typeof v === "object" && v !== null;
}

export async function startDevServer(
  targetDirInput = ".",
  options: DevCommandOptions = {},
): Promise<{
  url: string;
  stop: () => void;
}> {
  const rootDir = resolve(process.cwd(), targetDirInput);
  if (options.build !== false) {
    const buildRes = await buildProject(rootDir);
    if (buildRes.exitCode !== 0) {
      throw new Error(buildRes.errorMessage ?? `Build failed with exit code ${buildRes.exitCode}`);
    }
  }

  const appPath = resolve(rootDir, "generated/app.ts");
  const clientPath = resolve(rootDir, "generated/db/client.ts");
  const envPath = resolve(rootDir, "generated/env.ts");
  if (!existsSync(appPath) || !existsSync(clientPath) || !existsSync(envPath)) {
    throw new Error(`Generated server artifacts missing under ${rootDir}. Run 'mmx build' first.`);
  }

  const appMod: unknown = await import(pathToFileURL(appPath).href);
  const clientMod: unknown = await import(pathToFileURL(clientPath).href);
  const envMod: unknown = await import(pathToFileURL(envPath).href);

  if (
    !isObject(appMod) ||
    typeof appMod.createApp !== "function" ||
    !isObject(clientMod) ||
    typeof clientMod.createSqliteDatabase !== "function" ||
    !isObject(envMod) ||
    typeof envMod.loadEnv !== "function"
  ) {
    throw new Error(
      "Generated modules do not expose expected createApp/createSqliteDatabase/loadEnv exports",
    );
  }

  const typedMods = {
    createApp: appMod.createApp as LoadedServerModules["createApp"],
    createSqliteDatabase:
      clientMod.createSqliteDatabase as LoadedServerModules["createSqliteDatabase"],
    loadEnv: envMod.loadEnv as LoadedServerModules["loadEnv"],
  };

  const env = typedMods.loadEnv();
  const dbUrl = typeof env.DATABASE_URL === "string" ? env.DATABASE_URL : "";
  const dbFile = dbUrl.startsWith("sqlite://") ? dbUrl.slice("sqlite://".length) : ":memory:";
  const db = typedMods.createSqliteDatabase(dbFile || ":memory:");
  const publicDir = resolve(rootDir, "public");
  const corsOrigin = process.env.CORS_ORIGIN ?? "*";
  const { app } = existsSync(publicDir)
    ? typedMods.createApp({ db, env, publicDir, corsOrigin })
    : typedMods.createApp({ db, env, corsOrigin });

  const port = options.port ?? Number.parseInt(process.env.PORT ?? "3000", 10);
  const server = Bun.serve({
    port,
    fetch: app.fetch,
  });

  const url = `http://localhost:${server.port}`;
  return {
    url,
    stop: () => {
      server.stop(true);
      db.close();
    },
  };
}

export async function runDevCommand(
  targetDirInput = ".",
  options: DevCommandOptions = {},
): Promise<number> {
  try {
    const started = await startDevServer(targetDirInput, options);
    console.log(`mmx dev: serving at ${started.url}`);
    console.log(`mmx dev: OpenAPI 3.1 spec available at ${started.url}/openapi.json`);

    await new Promise<void>((resolvePromise) => {
      const shutdown = (): void => {
        started.stop();
        resolvePromise();
      };
      process.once("SIGINT", shutdown);
      process.once("SIGTERM", shutdown);
    });
    return 0;
  } catch (err) {
    console.error(`mmx dev failed: ${err instanceof Error ? err.message : String(err)}`);
    return 1;
  }
}
