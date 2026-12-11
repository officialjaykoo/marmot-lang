// Driver side of project loading (docs/spec/06-self-hosting.md S0.1): this file only reads the disk.
// Parsing, schema checks, `uses` linking, and cycle detection live in the pure core (src/core/project.ts).
import { existsSync, readFileSync, readdirSync, statSync } from "node:fs";
import { relative, resolve } from "node:path";
import { normalizePosixPath } from "../core/paths.ts";
import { type LoadedMmxProject, listUseRefs, loadProjectFromSource } from "../core/project.ts";
import type { ProjectSource } from "../core/source.ts";
import { compareCodePoints } from "./ordering.ts";

export type { LoadedMmxFile, LoadedMmxProject, MissingUseRef } from "../core/project.ts";
export { normalizePosixPath };

/** Every file under assets/, in code point order of each folder's entries (work list, no recursion). */
function collectAssetFiles(assetsDir: string, rootDir: string, acc: string[]): void {
  if (!existsSync(assetsDir) || !statSync(assetsDir).isDirectory()) {
    return;
  }
  const work = [assetsDir];
  while (work.length > 0) {
    const dir = work.pop();
    if (dir === undefined) {
      break;
    }
    const entries = readdirSync(dir, { withFileTypes: true }).sort((a, b) =>
      compareCodePoints(a.name, b.name),
    );
    const subdirs: string[] = [];
    for (const entry of entries) {
      const full = resolve(dir, entry.name);
      if (entry.isDirectory()) {
        subdirs.push(full);
      } else if (entry.isFile()) {
        acc.push(normalizePosixPath(relative(rootDir, full)));
      }
    }
    work.push(...subdirs.reverse());
  }
  acc.sort(compareCodePoints);
}

function collectMmxFiles(dir: string, rootDir: string, acc: string[]): void {
  if (!existsSync(dir)) {
    return;
  }
  const entries = readdirSync(dir, { withFileTypes: true }).sort((a, b) =>
    compareCodePoints(a.name, b.name),
  );
  for (const entry of entries) {
    const full = resolve(dir, entry.name);
    if (entry.isDirectory()) {
      if (
        entry.name === "node_modules" ||
        entry.name === ".git" ||
        entry.name === "generated" ||
        entry.name === "dist"
      ) {
        continue;
      }
      collectMmxFiles(full, rootDir, acc);
    } else if (entry.isFile() && entry.name.endsWith(".mmx.json")) {
      acc.push(normalizePosixPath(relative(rootDir, full)));
    }
  }
}

/** Reads everything the compiler core needs from a project directory into a ProjectSource. */
export function readProjectSource(rootDirInput: string, targetFiles?: string[]): ProjectSource {
  const rootDir = resolve(process.cwd(), rootDirInput);
  const discovered: string[] = [];

  if (targetFiles && targetFiles.length > 0) {
    for (const tf of targetFiles) {
      const abs = resolve(rootDir, tf);
      if (existsSync(abs) && statSync(abs).isFile()) {
        discovered.push(normalizePosixPath(relative(rootDir, abs)));
      }
    }
  } else {
    const irDir = resolve(rootDir, "ir");
    if (existsSync(irDir)) {
      collectMmxFiles(irDir, rootDir, discovered);
    } else {
      collectMmxFiles(rootDir, rootDir, discovered);
    }
  }

  const files = new Map<string, string>();
  for (const relPath of discovered) {
    files.set(relPath, readFileSync(resolve(rootDir, relPath), "utf8"));
  }

  const customDir = resolve(rootDir, "custom");
  if (existsSync(customDir) && statSync(customDir).isDirectory()) {
    for (const name of readdirSync(customDir).sort(compareCodePoints)) {
      const abs = resolve(customDir, name);
      if (name.endsWith(".ts") && statSync(abs).isFile()) {
        files.set(`custom/${name}`, readFileSync(abs, "utf8"));
      }
    }
  }

  // M15: embedded text assets (assets/**), read as UTF-8 text.
  const assetFiles: string[] = [];
  collectAssetFiles(resolve(rootDir, "assets"), rootDir, assetFiles);
  for (const relPath of assetFiles) {
    files.set(relPath, readFileSync(resolve(rootDir, relPath), "utf8"));
  }

  const lockPath = resolve(rootDir, "mmx.lock.json");
  if (existsSync(lockPath)) {
    try {
      files.set("mmx.lock.json", readFileSync(lockPath, "utf8"));
    } catch {
      // An unreadable lockfile is treated as absent, as before S0.1.
    }
  }

  const existingPaths = new Set<string>(files.keys());
  for (const relPath of discovered) {
    let raw: unknown = null;
    try {
      raw = JSON.parse(files.get(relPath) ?? "") as unknown;
    } catch {
      continue;
    }
    for (const useRef of listUseRefs(raw)) {
      const normalizedUse = normalizePosixPath(useRef);
      if (existsSync(resolve(rootDir, normalizedUse))) {
        existingPaths.add(normalizedUse);
      }
    }
  }

  return { rootDir, irPaths: discovered, files, existingPaths };
}

export async function loadMmxProject(
  rootDirInput: string,
  targetFiles?: string[],
): Promise<LoadedMmxProject> {
  return loadProjectFromSource(readProjectSource(rootDirInput, targetFiles));
}
