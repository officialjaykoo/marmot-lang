import { type LoadedMmxFile, type LoadedMmxProject, normalizePosixPath } from "../ir/loader.ts";
import { compareCodePoints } from "../ir/ordering.ts";
import type { FnDocument, ModelDocument } from "../ir/schema.ts";

export type ModelEnvDecl = NonNullable<ModelDocument["env"]>[number];
export type ModelCapability = NonNullable<ModelDocument["capabilities"]>[number];
export type ModelError = NonNullable<ModelDocument["errors"]>[number];
export type ModelTable = NonNullable<ModelDocument["tables"]>[number];

export interface LinkedSymbols {
  envVars: Map<string, ModelEnvDecl>;
  capabilities: Map<string, ModelCapability>;
  errors: Map<string, ModelError>;
  tables: Map<string, ModelTable>;
  fns: Map<string, FnDocument>;
}

export interface ProjectDepGraph {
  usesEdges: Map<string, string[]>;
  reverseUses: Map<string, string[]>;
  endpointIdsByFile: Map<string, string>;
  jobIdsByFile: Map<string, string>;
}

export function buildProjectDepGraph(project: LoadedMmxProject): ProjectDepGraph {
  const usesEdges = new Map<string, string[]>();
  const reverseUses = new Map<string, string[]>();
  const endpointIdsByFile = new Map<string, string>();
  const jobIdsByFile = new Map<string, string>();

  for (const [relPath, file] of project.files.entries()) {
    usesEdges.set(relPath, file.resolvedUses);
    for (const dep of file.resolvedUses) {
      const list = reverseUses.get(dep) ?? [];
      list.push(relPath);
      reverseUses.set(dep, list);
    }
    if (file.document?.kind === "endpoint") {
      endpointIdsByFile.set(relPath, file.document.id);
    } else if (file.document?.kind === "job") {
      jobIdsByFile.set(relPath, file.document.id);
    }
  }

  return {
    usesEdges,
    reverseUses,
    endpointIdsByFile,
    jobIdsByFile,
  };
}

export function collectLinkedSymbols(
  file: LoadedMmxFile,
  project: LoadedMmxProject,
): LinkedSymbols {
  const envVars = new Map<string, ModelEnvDecl>();
  const capabilities = new Map<string, ModelCapability>();
  const errors = new Map<string, ModelError>();
  const tables = new Map<string, ModelTable>();
  const fns = new Map<string, FnDocument>();

  for (const loaded of project.files.values()) {
    if (loaded.document?.kind === "fn") {
      fns.set(loaded.document.id, loaded.document);
    }
  }

  const visited = new Set<string>();
  const queue: string[] = [file.relPath, ...file.resolvedUses];

  while (queue.length > 0) {
    const currentPath = queue.shift();
    if (!currentPath || visited.has(currentPath)) {
      continue;
    }
    visited.add(currentPath);

    const loaded = project.files.get(currentPath);
    if (!loaded?.document) {
      continue;
    }

    for (const dep of loaded.resolvedUses) {
      if (!visited.has(dep)) {
        queue.push(dep);
      }
    }

    if (loaded.document.kind === "model") {
      for (const envDecl of loaded.document.env ?? []) {
        envVars.set(envDecl.name, envDecl);
      }
      for (const cap of loaded.document.capabilities ?? []) {
        capabilities.set(cap.id, cap);
      }
      for (const err of loaded.document.errors ?? []) {
        errors.set(err.code, err);
      }
      for (const tbl of loaded.document.tables ?? []) {
        tables.set(tbl.id, tbl);
      }
    }
  }

  return { envVars, capabilities, errors, tables, fns };
}

export function computeImpactedEndpoints(graph: ProjectDepGraph, changedFiles: string[]): string[] {
  const normalizedChanged = changedFiles.map((f) => normalizePosixPath(f));
  const impactedFiles = new Set<string>();
  const queue = [...normalizedChanged];

  while (queue.length > 0) {
    const current = queue.shift();
    if (!current || impactedFiles.has(current)) {
      continue;
    }
    impactedFiles.add(current);
    const dependents = graph.reverseUses.get(current) ?? [];
    for (const dep of dependents) {
      if (!impactedFiles.has(dep)) {
        queue.push(dep);
      }
    }
  }

  const endpoints = new Set<string>();
  for (const filePath of impactedFiles) {
    const endpointId = graph.endpointIdsByFile.get(filePath);
    if (endpointId) {
      endpoints.add(endpointId);
    }
  }

  return [...endpoints].sort(compareCodePoints);
}

export function detectGitChangedFiles(rootDir: string): string[] {
  const proc = Bun.spawnSync(["git", "status", "--porcelain"], {
    cwd: rootDir,
    stdout: "pipe",
    stderr: "pipe",
  });
  if (proc.exitCode !== 0) {
    return [];
  }
  const out = proc.stdout.toString();
  const changed: string[] = [];
  for (const line of out.split(/\r?\n/)) {
    if (line.trim().length === 0) {
      continue;
    }
    const rawPath = line.slice(3).trim();
    const arrowIdx = rawPath.indexOf(" -> ");
    const targetPath = arrowIdx >= 0 ? rawPath.slice(arrowIdx + 4) : rawPath;
    if (targetPath.endsWith(".mmx.json")) {
      changed.push(normalizePosixPath(targetPath));
    }
  }
  return changed;
}
