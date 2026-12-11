// Driver side of mmx.lock.json (docs/spec/06-self-hosting.md S0.1): file reads and writes only.
// Hashing and drift checks are pure core functions in src/core/lockfile.ts.
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import {
  type MmxLockfile,
  checkLockfile,
  computeLockfileFromTexts,
  parseLockfileText,
  serializeLockfile,
} from "../core/lockfile.ts";
import { normalizePosixPath } from "../core/paths.ts";

export { computeTemplateHash } from "../core/lockfile.ts";
export type { MmxLockfile } from "../core/lockfile.ts";

export function computeLockfileData(rootDir: string, irRelPaths: string[]): MmxLockfile {
  const texts = new Map<string, string>();
  for (const relPath of irRelPaths.map((p) => normalizePosixPath(p))) {
    const absPath = resolve(rootDir, relPath);
    if (existsSync(absPath)) {
      texts.set(relPath, readFileSync(absPath, "utf8"));
    }
  }
  return computeLockfileFromTexts(irRelPaths, texts);
}

export function readLockfile(rootDir: string): MmxLockfile | null {
  const lockPath = resolve(rootDir, "mmx.lock.json");
  if (!existsSync(lockPath)) {
    return null;
  }
  let text: string;
  try {
    text = readFileSync(lockPath, "utf8");
  } catch {
    return null;
  }
  return parseLockfileText(text);
}

export function writeLockfile(rootDir: string, lockfile: MmxLockfile): void {
  writeFileSync(resolve(rootDir, "mmx.lock.json"), serializeLockfile(lockfile), "utf8");
}

export function verifyLockfileMatches(
  rootDir: string,
  expected: MmxLockfile,
  checkIrHashes: boolean,
): { ok: boolean; reason?: string } {
  return checkLockfile(readLockfile(rootDir), expected, checkIrHashes);
}
