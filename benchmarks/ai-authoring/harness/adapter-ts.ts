// Turns a TypeScript submission (index.ts plus helper .ts files) into a Prepared benchmark subject.
import { Database } from "bun:sqlite";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import type { CliResult, FnOutcome, TaskInstance } from "./types.ts";
import {
  type Prepared,
  REPO_ROOT,
  copyFresh,
  domainCode,
  isRecord,
  listFiles,
  resetDir,
  runProc,
  scrubPath,
  toPosix,
} from "./util.ts";

type ExportedFn = (arg: unknown) => unknown;

interface FetchApp {
  fetch(req: Request): Response | Promise<Response>;
}

function isExportedFn(v: unknown): v is ExportedFn {
  return typeof v === "function";
}

function isAppFactory(v: unknown): v is (db: Database) => unknown {
  return typeof v === "function";
}

function isFetchApp(v: unknown): v is FetchApp {
  return isRecord(v) && typeof v.fetch === "function";
}

const BANNED: readonly { readonly label: string; readonly pattern: RegExp }[] = [
  { label: ": any", pattern: /:\s*any\b/ },
  { label: "<any>", pattern: /<any\s*[>,]/ },
  { label: "as any", pattern: /\bas\s+any\b/ },
  { label: "as unknown as", pattern: /\bas\s+unknown\s+as\b/ },
  { label: "@ts-ignore", pattern: /@ts-ignore/ },
  { label: "@ts-expect-error", pattern: /@ts-expect-error/ },
];

function bannedPatternErrors(dir: string): string[] {
  const errors: string[] = [];
  for (const file of listFiles(dir)) {
    if (!file.endsWith(".ts")) {
      continue;
    }
    const lines = readFileSync(resolve(dir, file), "utf8").split(/\r?\n/);
    lines.forEach((line, i) => {
      for (const { label, pattern } of BANNED) {
        if (pattern.test(line)) {
          errors.push(`${file}:${i + 1}: banned pattern '${label}'`);
        }
      }
    });
  }
  return errors;
}

function writeTsconfig(workDir: string): void {
  const repoConfig: unknown = JSON.parse(readFileSync(resolve(REPO_ROOT, "tsconfig.json"), "utf8"));
  const options =
    isRecord(repoConfig) && isRecord(repoConfig.compilerOptions) ? repoConfig.compilerOptions : {};
  const config = { compilerOptions: options, include: ["**/*.ts"], exclude: ["node_modules"] };
  writeFileSync(resolve(workDir, "tsconfig.json"), `${JSON.stringify(config, null, 2)}\n`, "utf8");
}

async function tscErrors(workDir: string): Promise<string[]> {
  const tscBin = resolve(
    REPO_ROOT,
    "node_modules/.bin",
    process.platform === "win32" ? "tsc.exe" : "tsc",
  );
  const args = ["--noEmit", "-p", resolve(workDir, "tsconfig.json"), "--pretty", "false"];
  const cmd = existsSync(tscBin) ? [tscBin, ...args] : ["bunx", "tsc", ...args];
  const res = await runProc(cmd, workDir);
  const text = scrubPath(`${res.stdout}\n${res.stderr}`, workDir);
  const errors: string[] = [];
  for (const line of text.split(/\r?\n/)) {
    if (/error TS\d+/.test(line)) {
      errors.push(toPosix(line.trim()));
    } else if (/^\s+\S/.test(line) && errors.length > 0) {
      const last = errors.length - 1;
      errors[last] = `${errors[last]} ${line.trim()}`.slice(0, 400);
    }
  }
  if (errors.length === 0 && res.exitCode !== 0) {
    return [`tsc failed (exit ${res.exitCode}): ${text.trim().slice(0, 400)}`];
  }
  return errors;
}

function makeCreateInstance(workDir: string): () => Promise<TaskInstance> {
  let modPromise: Promise<Record<string, unknown>> | undefined;
  let counter = 0;
  return async () => {
    modPromise ??= import(pathToFileURL(resolve(workDir, "index.ts")).href).then((mod: unknown) =>
      isRecord(mod) ? mod : {},
    );
    const mod = await modPromise;
    counter += 1;
    const workspaceDir = resolve(workDir, `ws-${counter}`);
    resetDir(workspaceDir);
    const db = new Database(":memory:");
    let app: FetchApp | undefined;

    return {
      workspaceDir,
      async callFn(name, args): Promise<FnOutcome> {
        const fn = mod[name];
        if (!isExportedFn(fn)) {
          throw new Error(`function '${name}' is not exported by the submission`);
        }
        try {
          return { ok: true, value: await fn(args) };
        } catch (err) {
          const code = domainCode(err);
          if (code !== undefined) {
            return { ok: false, code };
          }
          throw err;
        }
      },
      async runCommand(id, args, flags): Promise<CliResult> {
        const cmd = mod[id];
        if (!isExportedFn(cmd)) {
          throw new Error(`command '${id}' is not exported by the submission`);
        }
        const res = await cmd({ args, flags, workspaceDir });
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
        if (app === undefined) {
          const factory = mod.createApp;
          if (!isAppFactory(factory)) {
            throw new Error("function 'createApp' is not exported by the submission");
          }
          const made = factory(db);
          if (!isFetchApp(made)) {
            throw new Error("createApp(db) must return an object with a fetch(req) method");
          }
          app = made;
        }
        return app.fetch(new Request(`http://local${path}`, init));
      },
      close() {
        db.close();
      },
    };
  };
}

export async function prepareTs(submissionDir: string, workDir: string): Promise<Prepared> {
  copyFresh(submissionDir, workDir);
  writeTsconfig(workDir);

  const errors = [...(await tscErrors(workDir)), ...bannedPatternErrors(workDir)];
  if (errors.length > 0) {
    return { staticOk: false, staticErrors: errors.length, staticMessages: errors };
  }
  return {
    staticOk: true,
    staticErrors: 0,
    staticMessages: [],
    createInstance: makeCreateInstance(workDir),
  };
}
