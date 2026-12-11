import { compareCodePoints } from "../ir/ordering.ts";
import { buildProjectDepGraph, computeImpactedEndpoints } from "../verifier/dep-graph.ts";
import type { VerifyReport } from "../verifier/diagnostics.ts";
import { runAssetRules } from "../verifier/rules/asset-rules.ts";
import { runNamespaceRules } from "../verifier/rules/namespace-rules.ts";
import { runSemanticRules } from "../verifier/rules/semantic-rules.ts";
import { runStructureAndSecurityRules } from "../verifier/rules/structure-and-security.ts";
import { runTypeRules } from "../verifier/rules/type-rules.ts";
import type { LoadedMmxProject } from "./project.ts";

/**
 * L3 static verification of a loaded project (pure). `changedFiles` narrows the impacted endpoint
 * list; the driver decides where it comes from (e.g. `git status` for `mmx verify --changed`).
 */
export function verifyLoadedProject(
  project: LoadedMmxProject,
  changedFiles: readonly string[] = [],
  trustedCallArgs?: Map<string, string[]>,
): VerifyReport {
  const graph = buildProjectDepGraph(project);

  const structuralDiagnostics = runStructureAndSecurityRules(project);
  const semanticDiagnostics = runSemanticRules(project, trustedCallArgs);
  const typeDiagnostics = runTypeRules(project);
  const assetDiagnostics = runAssetRules(project);
  const namespaceDiagnostics = runNamespaceRules(project);
  const diagnostics = [
    ...structuralDiagnostics,
    ...semanticDiagnostics,
    ...typeDiagnostics,
    ...assetDiagnostics,
    ...namespaceDiagnostics,
  ];

  const impactedEndpoints =
    changedFiles.length > 0
      ? computeImpactedEndpoints(graph, [...changedFiles])
      : [...new Set(graph.endpointIdsByFile.values())].sort(compareCodePoints);

  const hasErrors = diagnostics.some((d) => d.severity === "ERROR");

  return {
    ok: !hasErrors,
    diagnostics,
    impacted_endpoints: impactedEndpoints,
  };
}
