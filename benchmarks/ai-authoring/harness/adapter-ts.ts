// TypeScript (Node 24) adapter: copies the solver's .ts files into a judge folder, runs strict
// `tsc --noEmit` plus the banned-pattern search, then loads index.ts in this process.
// The judge process runs with --experimental-transform-types, so any TS syntax loads.
import { readFileSync, symlinkSync, writeFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import type { CliResult, FnOutcome, TaskInstance } from "./types.ts";
import { TS_ENV, copySources, domainCode, isRecord, resetDir, runProc, toPosix } from "./util.ts";
import type { Prepared } from "./judge.ts";

export const TSCONFIG = {
  compilerOptions: {
    target: "ESNext",
    module: "ESNext",
    moduleResolution: "bundler",
    moduleDetection: "force",
    allowImportingTsExtensions: true,
    verbatimModuleSyntax: true,
    noEmit: true,
    strict: true,
    noUncheckedIndexedAccess: true,
    exactOptionalPropertyTypes: true,
    noImplicitReturns: true,
    noFallthroughCasesInSwitch: true,
    skipLibCheck: true,
    types: ["node"],
  },
  include: ["**/*.ts"],
  exclude: ["node_modules"],
};

const BANNED: readonly { readonly label: string; readonly pattern: RegExp }[] = [
  { label: ": any", pattern: /:\s*any\b/ },
  { label: "<any>", pattern: /<any\s*[>,]/ },
  { label: "as any", pattern: /\bas\s+any\b/ },
  { label: "as unknown as", pattern: /\bas\s+unknown\s+as\b/ },
  { label: "@ts-ignore", pattern: /@ts-ignore/ },
  { label: "@ts-expect-error", pattern: /@ts-expect-error/ },
];

function bannedPatternErrors(dir: string, files: readonly string[]): string[] {
  const errors: string[] = [];
  for (const file of files) {
    const lines = readFileSync(resolve(dir, file), "utf8").split(/\r?\n/);
    lines.forEach((line, i) => {
      for (const { label, pattern } of BANNED) {
        if (pattern.test(line)) errors.push(`${file}:${i + 1}: banned pattern '${label}'`);
      }
    });
  }
  return errors;
}

export function linkNodeModules(dir: string): void {
  symlinkSync(join(TS_ENV, "node_modules"), join(dir, "node_modules"), "junction");
}

async function tscErrors(dir: string): Promise<string[]> {
  const tsc = join(TS_ENV, "node_modules", "typescript", "bin", "tsc");
  const res = await runProc(process.execPath, [tsc, "--noEmit", "-p", "tsconfig.json", "--pretty", "false"], {
    cwd: dir,
    timeoutMs: 120_000,
  });
  const errors: string[] = [];
  for (const line of `${res.stdout}\n${res.stderr}`.split(/\r?\n/)) {
    if (/error TS\d+/.test(line)) errors.push(toPosix(line.trim()));
    else if (/^\s+\S/.test(line) && errors.length > 0) {
      const last = errors.length - 1;
      errors[last] = `${errors[last]} ${line.trim()}`.slice(0, 400);
    }
  }
  if (errors.length === 0 && res.exitCode !== 0) {
    return [`tsc failed (exit ${res.exitCode}): ${(res.stdout + res.stderr).trim().slice(0, 400)}`];
  }
  return errors;
}

interface FetchApp {
  fetch(req: Request): Response | Promise<Response>;
}

export async function prepareTs(workDir: string, judgeDir: string): Promise<Prepared> {
  const files = copySources(workDir, judgeDir, [".ts"]);
  if (!files.includes("index.ts")) {
    return { staticOk: false, staticMessages: ["index.ts is missing"], codes: [] };
  }
  writeFileSync(join(judgeDir, "tsconfig.json"), `${JSON.stringify(TSCONFIG, null, 2)}\n`);
  writeFileSync(join(judgeDir, "package.json"), '{ "type": "module" }\n');
  linkNodeModules(judgeDir);
  const errors = [...(await tscErrors(judgeDir)), ...bannedPatternErrors(judgeDir, files)];
  if (errors.length > 0) {
    const codes = errors.map((e) => /error (TS\d+)/.exec(e)?.[1] ?? "banned-pattern");
    return { staticOk: false, staticMessages: errors, codes };
  }
  let mod: Record<string, unknown>;
  try {
    const loaded: unknown = await import(pathToFileURL(join(judgeDir, "index.ts")).href);
    mod = isRecord(loaded) ? loaded : {};
  } catch (e) {
    return { staticOk: false, staticMessages: [`index.ts failed to load: ${String(e)}`], codes: ["load"] };
  }
  let counter = 0;
  return {
    staticOk: true,
    staticMessages: [],
    codes: [],
    async createInstance(): Promise<TaskInstance> {
      counter += 1;
      const workspaceDir = join(judgeDir, "ws", String(counter));
      resetDir(workspaceDir);
      const db = new DatabaseSync(":memory:");
      let app: FetchApp | undefined;
      return {
        workspaceDir,
        async callFn(name, args): Promise<FnOutcome> {
          const fn = mod[name];
          if (typeof fn !== "function") throw new Error(`function '${name}' is not exported by index.ts`);
          try {
            return { ok: true, value: await (fn as (a: unknown) => unknown)(args) };
          } catch (err) {
            const code = domainCode(err);
            if (code !== undefined) return { ok: false, code };
            throw err;
          }
        },
        async runCommand(id, args, flags): Promise<CliResult> {
          const cmd = mod[id];
          if (typeof cmd !== "function") throw new Error(`command '${id}' is not exported by index.ts`);
          const res: unknown = await (cmd as (a: unknown) => unknown)({ args, flags, workspaceDir });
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
            if (typeof factory !== "function") throw new Error("function 'createApp' is not exported by index.ts");
            const made: unknown = (factory as (d: unknown) => unknown)(db);
            if (!isRecord(made) || typeof made.fetch !== "function") {
              throw new Error("createApp(db) must return an object with a fetch(req) method");
            }
            app = made as unknown as FetchApp;
          }
          return app.fetch(new Request(`http://local${path}`, init));
        },
        close() {
          db.close();
        },
      };
    },
  };
}
