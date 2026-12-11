import { normalizePosixPath } from "../core/paths.ts";
import type { LoadedMmxFile, LoadedMmxProject } from "../core/project.ts";
import { qualifiedName } from "../ir/namespaces.ts";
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
  /** M16: `<file>#<step id>` -> call arguments whose type is statically confirmed (filled while verifying). */
  trustedCallArgs?: Map<string, string[]>;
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

  for (const [relPath, loaded] of project.files) {
    if (loaded.document?.kind === "fn") {
      // M15: keyed by qualified name (`folder/id` inside a namespace folder).
      fns.set(qualifiedName(relPath, loaded.document.id), loaded.document);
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
