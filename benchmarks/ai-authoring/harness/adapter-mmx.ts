// Turns MarmotLang `.mmx.ts` sources into TaskInstances: `mmx build` (Rust compiler, TS backend),
// strict tsc over the generated TS, then the judging cases run against the generated module.
// (adapter-marmot.ts is the v0.4 JSON IR adapter and is kept for comparison.)
import { Database } from "bun:sqlite";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { basename, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import type { Caps, ModuleMeta } from "../../../std/ts/rt.ts";
import type { CliResult, FnOutcome, TaskInstance } from "./types.ts";
import { REPO_ROOT, isRecord, resetDir, runProc, scrubPath, toPosix } from "./util.ts";

export const MMX_BIN = resolve(
  REPO_ROOT,
  "target/debug",
  process.platform === "win32" ? "mmx.exe" : "mmx",
);

export function mmxStem(file: string): string {
  return basename(file).replace(/\.mmx\.ts$/, "");
}

function isModuleMeta(v: unknown): v is ModuleMeta {
  return isRecord(v) && isRecord(v.rt) && isRecord(v.types) && isRecord(v.fns);
}

/** Builds every source into `outDir/<stem>/` and type-checks all output strictly in one tsc run. */
export async function buildMmx(files: readonly string[], outDir: string): Promise<string[]> {
  resetDir(outDir);
  const errors: string[] = [];
  for (const file of files) {
    const res = await runProc(
      [MMX_BIN, "build", file, "--out", resolve(outDir, mmxStem(file))],
      REPO_ROOT,
    );
    if (res.exitCode !== 0) {
      errors.push(`mmx build ${toPosix(file)} (exit ${res.exitCode}): ${res.stderr.trim()}`);
    }
  }
  if (errors.length > 0) {
    return errors;
  }
  const repoConfig: unknown = JSON.parse(readFileSync(resolve(REPO_ROOT, "tsconfig.json"), "utf8"));
  const options =
    isRecord(repoConfig) && isRecord(repoConfig.compilerOptions) ? repoConfig.compilerOptions : {};
  const config = { compilerOptions: options, include: ["**/*.ts"] };
  writeFileSync(resolve(outDir, "tsconfig.json"), `${JSON.stringify(config, null, 2)}\n`, "utf8");
  const tscBin = resolve(
    REPO_ROOT,
    "node_modules/.bin",
    process.platform === "win32" ? "tsc.exe" : "tsc",
  );
  const args = ["--noEmit", "-p", resolve(outDir, "tsconfig.json"), "--pretty", "false"];
  const res = await runProc(
    existsSync(tscBin) ? [tscBin, ...args] : ["bunx", "tsc", ...args],
    outDir,
  );
  if (res.exitCode !== 0) {
    const text = scrubPath(`${res.stdout}\n${res.stderr}`, outDir);
    return text
      .split(/\r?\n/)
      .filter((l) => l.trim() !== "")
      .map((l) => `generated TS (compiler bug): ${toPosix(l.trim())}`);
  }
  return [];
}

/** Instances of one built module: fresh workspace folder and fresh in-memory DB per instance. */
export function mmxInstances(outDir: string, stem: string): () => Promise<TaskInstance> {
  let metaPromise: Promise<ModuleMeta> | undefined;
  let counter = 0;
  return async () => {
    metaPromise ??= import(pathToFileURL(resolve(outDir, stem, `${stem}.ts`)).href).then(
      (mod: unknown) => {
        const meta = isRecord(mod) ? mod.__mmx : undefined;
        if (!isModuleMeta(meta)) {
          throw new Error(`${stem}.ts does not export __mmx`);
        }
        return meta;
      },
    );
    const meta = await metaPromise;
    const rt = meta.rt;
    counter += 1;
    const workspaceDir = resolve(outDir, "ws", `${stem}-${counter}`);
    resetDir(workspaceDir);
    const db = new Database(":memory:");
    const caps: Caps = {
      fs: new rt.Fs(workspaceDir),
      db: new rt.Db(db),
      rand: new rt.Rand(),
      clock: new rt.Clock(),
      net: new rt.Net(),
    };
    return {
      workspaceDir,
      async callFn(name, args): Promise<FnOutcome> {
        return rt.callExport(meta, name, args, caps);
      },
      async runCommand(_id, args, flags): Promise<CliResult> {
        const flagMap = new Map<string, string>();
        for (const [k, v] of Object.entries(flags)) {
          flagMap.set(k, String(v));
        }
        const cli = { args: Object.values(args).map((v) => String(v)), flags: flagMap };
        const exit = rt.runMain(meta, cli, caps);
        return { exitCode: exit.code, stdout: exit.stdout, stderr: exit.stderr };
      },
      request(path, init) {
        return rt.handleFetch(meta, new Request(`http://local${path}`, init), caps);
      },
      close() {
        db.close();
      },
    };
  };
}
