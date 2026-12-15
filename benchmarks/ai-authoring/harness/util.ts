// Shared helpers for the AI authoring benchmark harness (Node 24, no npm packages).
import { spawn } from "node:child_process";
import { cpSync, existsSync, mkdirSync, readdirSync, rmSync, statSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

export const HARNESS_DIR = dirname(fileURLToPath(import.meta.url));
export const AI_DIR = resolve(HARNESS_DIR, "..");
export const REPO_ROOT = resolve(AI_DIR, "../..");
export const TS_ENV = resolve(AI_DIR, "ts-env");

export const TASKS = [
  "t1_invoice_total",
  "t2_top_words",
  "t3_apply_events",
  "t4_check_config",
  "t5_csv_summary",
  "t6_docs_index",
  "t7_notes_api",
] as const;

export type Lang = "marmot" | "ts";

export function isLang(v: string | undefined): v is Lang {
  return v === "marmot" || v === "ts";
}

export function isRecord(v: unknown): v is Record<string, unknown> {
  return typeof v === "object" && v !== null && !Array.isArray(v);
}

export function toPosix(p: string): string {
  return p.split("\\").join("/");
}

export interface ProcResult {
  exitCode: number;
  stdout: string;
  stderr: string;
  timedOut: boolean;
}

export function runProc(
  cmd: string,
  args: readonly string[],
  opts: { cwd?: string; env?: NodeJS.ProcessEnv; timeoutMs?: number; input?: string } = {},
): Promise<ProcResult> {
  return new Promise((done) => {
    const child = spawn(cmd, args, {
      cwd: opts.cwd,
      env: opts.env ?? process.env,
      stdio: ["pipe", "pipe", "pipe"],
      windowsHide: true,
    });
    let stdout = "";
    let stderr = "";
    let timedOut = false;
    child.stdout.setEncoding("utf8").on("data", (d: string) => {
      stdout += d;
    });
    child.stderr.setEncoding("utf8").on("data", (d: string) => {
      stderr += d;
    });
    const timer =
      opts.timeoutMs === undefined
        ? undefined
        : setTimeout(() => {
            timedOut = true;
            child.kill();
          }, opts.timeoutMs);
    child.on("error", (e) => {
      stderr += String(e);
    });
    child.on("close", (code) => {
      if (timer !== undefined) clearTimeout(timer);
      done({ exitCode: code ?? -1, stdout, stderr, timedOut });
    });
    child.stdin.end(opts.input ?? "");
  });
}

/** Relative `/`-separated paths of all files below `dir`, skipping the given folder names. */
export function listFiles(dir: string, skip: readonly string[] = []): string[] {
  const out: string[] = [];
  const walk = (d: string): void => {
    for (const name of readdirSync(d).sort()) {
      if (skip.includes(name)) continue;
      const full = join(d, name);
      const st = statSync(full, { throwIfNoEntry: false });
      if (st === undefined) continue;
      if (st.isDirectory()) walk(full);
      else out.push(toPosix(relative(dir, full)));
    }
  };
  if (existsSync(dir)) walk(dir);
  return out;
}

export function resetDir(dir: string): void {
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
}

/** Copies the solver's source files (by extension) from `from` into a fresh `to`. */
export function copySources(from: string, to: string, exts: readonly string[]): string[] {
  resetDir(to);
  const files = listFiles(from, ["node_modules", "out", ".marmot-out", "docs", "ws"]).filter((f) =>
    exts.some((e) => f.endsWith(e)),
  );
  for (const f of files) {
    const dest = join(to, f);
    mkdirSync(dirname(dest), { recursive: true });
    cpSync(join(from, f), dest);
  }
  return files;
}

export function domainCode(err: unknown): string | undefined {
  if (isRecord(err) || err instanceof Error) {
    const code = (err as { code?: unknown }).code;
    if (typeof code === "string") return code;
  }
  return undefined;
}

export function withTimeout<T>(p: Promise<T>, ms: number, what: string): Promise<T> {
  return new Promise((ok, fail) => {
    const timer = setTimeout(() => fail(new Error(`${what}: timed out after ${ms} ms`)), ms);
    p.then(
      (v) => {
        clearTimeout(timer);
        ok(v);
      },
      (e: unknown) => {
        clearTimeout(timer);
        fail(e);
      },
    );
  });
}
