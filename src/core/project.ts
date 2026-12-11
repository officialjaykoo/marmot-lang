import { compareCodePoints } from "../ir/ordering.ts";
import { mmxSchemaErrorMap } from "../ir/schema-messages.ts";
import { type MmxDocument, MmxDocumentSchema } from "../ir/schema.ts";
import { normalizePosixPath } from "./paths.ts";
import type { ProjectSource } from "./source.ts";

export interface LoadedMmxFile {
  relPath: string;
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
  /** Project text files the verifier may inspect (e.g. `custom/<module>.ts` for MMX-E012). */
  textFiles: ReadonlyMap<string, string>;
}

/** The `uses` entries of a parsed IR document (strings only). */
export function listUseRefs(raw: unknown): string[] {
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

/** Parses, schema-checks, and links every IR file of the source. Pure: reads only `source`. */
export function loadProjectFromSource(source: ProjectSource): LoadedMmxProject {
  const orderedPaths = [...new Set(source.irPaths.map(normalizePosixPath))].sort(compareCodePoints);
  const files = new Map<string, LoadedMmxFile>();
  const errors: { file: string; message: string }[] = [];
  const missingUses: MissingUseRef[] = [];

  for (const relPath of orderedPaths) {
    const rawText = source.files.get(relPath);
    if (rawText === undefined) {
      throw new Error(`ProjectSource has no text for IR file '${relPath}'`);
    }
    let rawJson: unknown = null;
    try {
      rawJson = JSON.parse(rawText) as unknown;
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      errors.push({ file: relPath, message: `Invalid JSON: ${message}` });
      files.set(relPath, {
        relPath,
        rawText,
        rawJson: null,
        document: null,
        parseError: message,
        resolvedUses: [],
      });
      continue;
    }

    const parsed = MmxDocumentSchema.safeParse(rawJson, { errorMap: mmxSchemaErrorMap });
    const resolvedUses: string[] = [];

    for (const useRef of listUseRefs(rawJson)) {
      const normalizedUse = normalizePosixPath(useRef);
      if (!source.existingPaths.has(normalizedUse)) {
        missingUses.push({ file: relPath, target: normalizedUse });
      } else {
        resolvedUses.push(normalizedUse);
      }
    }

    if (parsed.success) {
      files.set(relPath, { relPath, rawText, rawJson, document: parsed.data, resolvedUses });
    } else {
      const schemaIssues = parsed.error.issues.map((issue) => ({
        path: issue.path.join(".") || "<root>",
        message: issue.message,
      }));
      files.set(relPath, { relPath, rawText, rawJson, document: null, schemaIssues, resolvedUses });
    }
  }

  return {
    rootDir: source.rootDir,
    files,
    orderedPaths,
    errors,
    missingUses,
    cycles: detectCycles(files),
    textFiles: source.files,
  };
}
