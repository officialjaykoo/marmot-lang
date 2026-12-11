import { existsSync, readFileSync, readdirSync, statSync } from "node:fs";
import { relative, resolve } from "node:path";
import { compareCodePoints } from "./ordering.ts";
import { mmxSchemaErrorMap } from "./schema-messages.ts";
import { type MmxDocument, MmxDocumentSchema } from "./schema.ts";

export interface LoadedMmxFile {
  relPath: string;
  absPath: string;
  rawText: string;
  rawJson: unknown;
  document: MmxDocument | null;
  parseError?: string;
  schemaIssues?: { path: string; message: string }[];
  resolvedUses: string[];
}

export interface MissingUseRef {
  file: string;
  target: string;
}

export interface LoadedMmxProject {
  rootDir: string;
  files: Map<string, LoadedMmxFile>;
  orderedPaths: string[];
  errors: { file: string; message: string }[];
  missingUses: MissingUseRef[];
  cycles: string[][];
}

export function normalizePosixPath(p: string): string {
  return p.replace(/\\/g, "/").replace(/^\.\//, "");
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

function extractUsesFromUnknown(raw: unknown): string[] {
  if (typeof raw !== "object" || raw === null || !("uses" in raw)) {
    return [];
  }
  const usesVal = (raw as { uses?: unknown }).uses;
  if (!Array.isArray(usesVal)) {
    return [];
  }
  return usesVal.filter((item): item is string => typeof item === "string");
}

function detectCycles(files: Map<string, LoadedMmxFile>): string[][] {
  const state = new Map<string, "visiting" | "visited">();
  const stack: string[] = [];
  const cycles: string[][] = [];

  function dfs(filePath: string): void {
    state.set(filePath, "visiting");
    stack.push(filePath);
    const loaded = files.get(filePath);
    if (loaded) {
      for (const dep of loaded.resolvedUses) {
        const depState = state.get(dep);
        if (depState === "visiting") {
          const idx = stack.indexOf(dep);
          if (idx >= 0) {
            cycles.push([...stack.slice(idx), dep]);
          }
        } else if (depState === undefined && files.has(dep)) {
          dfs(dep);
        }
      }
    }
    stack.pop();
    state.set(filePath, "visited");
  }

  for (const filePath of [...files.keys()].sort(compareCodePoints)) {
    if (!state.has(filePath)) {
      dfs(filePath);
    }
  }

  return cycles;
}

export async function loadMmxProject(
  rootDirInput: string,
  targetFiles?: string[],
): Promise<LoadedMmxProject> {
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

  const orderedPaths = [...new Set(discovered)].sort(compareCodePoints);
  const files = new Map<string, LoadedMmxFile>();
  const errors: { file: string; message: string }[] = [];
  const missingUses: MissingUseRef[] = [];

  for (const relPath of orderedPaths) {
    const absPath = resolve(rootDir, relPath);
    const rawText = readFileSync(absPath, "utf8");
    let rawJson: unknown = null;
    try {
      rawJson = JSON.parse(rawText) as unknown;
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      errors.push({ file: relPath, message: `Invalid JSON: ${message}` });
      files.set(relPath, {
        relPath,
        absPath,
        rawText,
        rawJson: null,
        document: null,
        parseError: message,
        resolvedUses: [],
      });
      continue;
    }

    const parsed = MmxDocumentSchema.safeParse(rawJson, { errorMap: mmxSchemaErrorMap });
    const rawUses = extractUsesFromUnknown(rawJson);
    const resolvedUses: string[] = [];

    for (const useRef of rawUses) {
      const normalizedUse = normalizePosixPath(useRef);
      const absUse = resolve(rootDir, normalizedUse);
      if (!existsSync(absUse)) {
        missingUses.push({ file: relPath, target: normalizedUse });
      } else {
        resolvedUses.push(normalizedUse);
      }
    }

    if (parsed.success) {
      files.set(relPath, {
        relPath,
        absPath,
        rawText,
        rawJson,
        document: parsed.data,
        resolvedUses,
      });
    } else {
      const schemaIssues = parsed.error.issues.map((issue) => ({
        path: issue.path.join(".") || "<root>",
        message: issue.message,
      }));
      files.set(relPath, {
        relPath,
        absPath,
        rawText,
        rawJson,
        document: null,
        schemaIssues,
        resolvedUses,
      });
    }
  }

  const cycles = detectCycles(files);

  return {
    rootDir,
    files,
    orderedPaths,
    errors,
    missingUses,
    cycles,
  };
}
