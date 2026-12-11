import { loadMmxProject } from "../ir/loader.ts";
import { compareCodePoints } from "../ir/ordering.ts";
import {
  buildProjectDepGraph,
  computeImpactedEndpoints,
  detectGitChangedFiles,
} from "./dep-graph.ts";
import type { VerifyReport } from "./diagnostics.ts";
import { runSemanticRules } from "./rules/semantic-rules.ts";
import { runStructureAndSecurityRules } from "./rules/structure-and-security.ts";

export interface VerifyOptions {
  changed?: boolean;
  changedFiles?: string[];
  targetFiles?: string[];
}

export async function verifyProject(
  rootDirInput = ".",
  options: VerifyOptions = {},
): Promise<VerifyReport> {
  const project = await loadMmxProject(rootDirInput, options.targetFiles);
  const graph = buildProjectDepGraph(project);

  const structuralDiagnostics = runStructureAndSecurityRules(project);
  const semanticDiagnostics = runSemanticRules(project);
  const diagnostics = [...structuralDiagnostics, ...semanticDiagnostics];

  let changedFiles = options.changedFiles ?? [];
  if (options.changed && changedFiles.length === 0) {
    changedFiles = detectGitChangedFiles(project.rootDir);
  }

  const impactedEndpoints =
    changedFiles.length > 0
      ? computeImpactedEndpoints(graph, changedFiles)
      : [...new Set(graph.endpointIdsByFile.values())].sort(compareCodePoints);

  const hasErrors = diagnostics.some((d) => d.severity === "ERROR");

  return {
    ok: !hasErrors,
    diagnostics,
    impacted_endpoints: impactedEndpoints,
  };
}
