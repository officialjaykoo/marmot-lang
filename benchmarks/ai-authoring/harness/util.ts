// Shared helpers for the adapters and runners (no benchmark logic here).
import { cpSync, mkdirSync, readdirSync, rmSync, statSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import type { TaskInstance } from "./types.ts";

export const REPO_ROOT = resolve(import.meta.dir, "../../..");
export const AI_DIR = resolve(REPO_ROOT, "benchmarks/ai-authoring");
export const TMP_ROOT = resolve(REPO_ROOT, ".mmx-tmp/ai-authoring");

export type Lang = "marmot" | "ts";

export interface Prepared {
  readonly staticOk: boolean;
  readonly staticErrors: number;
  readonly staticMessages: string[];
  readonly createInstance?: () => Promise<TaskInstance>;
}

export function isLang(v: string): v is Lang {
  return v === "marmot" || v === "ts";
}

export function toPosix(p: string): string {
  return p.replaceAll("\\", "/");
}

export function isRecord(v: unknown): v is Record<string, unknown> {
  return typeof v === "object" && v !== null && !Array.isArray(v);
}

export function resetDir(dir: string): void {
  rmSync(dir, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
  mkdirSync(dir, { recursive: true });
}

/** Copies the folder `src` into `dest` (created fresh) and skips tool output folders. */
export function copyFresh(src: string, dest: string): void {
  resetDir(dest);
  cpSync(src, dest, {
    recursive: true,
    filter: (p) => {
      const name = p.split(/[\\/]/).pop() ?? "";
      return name !== "node_modules" && name !== "generated" && name !== "mmx.lock.json";
    },
  });
}

/** All files below `dir`, relative with forward slashes, sorted by code point. */
export function listFiles(dir: string): string[] {
  const out: string[] = [];
  const walk = (d: string): void => {
    for (const entry of readdirSync(d, { withFileTypes: true })) {
      const full = join(d, entry.name);
      if (entry.isDirectory()) {
        walk(full);
      } else if (entry.isFile() || statSync(full).isFile()) {
        out.push(toPosix(relative(dir, full)));
      }
    }
  };
  walk(dir);
  return out.sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));
}

export interface ProcResult {
  readonly exitCode: number;
  readonly stdout: string;
  readonly stderr: string;
}

export async function runProc(cmd: string[], cwd: string): Promise<ProcResult> {
  const proc = Bun.spawn(cmd, { cwd, stdout: "pipe", stderr: "pipe", stdin: "ignore" });
  const [stdout, stderr, exitCode] = await Promise.all([
    new Response(proc.stdout).text(),
    new Response(proc.stderr).text(),
    proc.exited,
  ]);
  return { exitCode, stdout, stderr };
}

/** Replaces every occurrence of a temp folder path (either slash style) with `replacement`. */
export function scrubPath(text: string, dir: string, replacement = ""): string {
  const variants = [dir, toPosix(dir), dir.replaceAll("/", "\\")];
  let out = text;
  for (const v of variants) {
    out = out.replaceAll(`${v}/`, replacement).replaceAll(`${v}\\`, replacement);
    out = out.replaceAll(v, replacement || ".");
  }
  return out;
}

/** Shared error mapping: an error with a string `code` is a domain error, anything else rethrows. */
export function domainCode(err: unknown): string | undefined {
  if (typeof err === "object" && err !== null && "code" in err) {
    return typeof err.code === "string" ? err.code : undefined;
  }
  return undefined;
}

export function ensureDir(file: string): void {
  mkdirSync(dirname(file), { recursive: true });
}
