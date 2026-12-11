import type { LoadedMmxProject } from "../../core/project.ts";
import { collectStrings, findAssetCalls } from "../../ir/assets.ts";
import { compareCodePoints } from "../../ir/ordering.ts";
import { type MmxDiagnostic, createDiagnostic } from "../diagnostics.ts";

// M15 (docs/spec/06-self-hosting.md G6): `asset.text('<name>')` names a file under assets/.

export function runAssetRules(project: LoadedMmxProject): MmxDiagnostic[] {
  const diagnostics: MmxDiagnostic[] = [];
  const assetNames = [...project.textFiles.keys()]
    .filter((path) => path.startsWith("assets/"))
    .map((path) => path.slice("assets/".length))
    .sort(compareCodePoints);
  const known = new Set(assetNames);

  for (const relPath of project.orderedPaths) {
    const doc = project.files.get(relPath)?.document;
    if (!doc) {
      continue;
    }
    const nodeId = doc.kind === "model" ? doc.domain : doc.id;
    for (const text of collectStrings(doc)) {
      for (const call of findAssetCalls(text)) {
        if (call.name === null) {
          diagnostics.push(
            createDiagnostic({
              code: "MMX-E004",
              severity: "ERROR",
              file: relPath,
              node_id: nodeId,
              message: `asset.text needs one string literal naming a file under assets/: '${text}'.`,
              actual: text,
            }),
          );
        } else if (!known.has(call.name)) {
          diagnostics.push(
            createDiagnostic({
              code: "MMX-E003",
              severity: "ERROR",
              file: relPath,
              node_id: nodeId,
              message: `Asset '${call.name}' does not exist under assets/.`,
              expected: assetNames,
              actual: call.name,
            }),
          );
        }
      }
    }
  }
  return diagnostics;
}

/** The asset names a project reads, sorted and deduplicated. */
export function referencedAssetNames(project: LoadedMmxProject): string[] {
  const names = new Set<string>();
  for (const relPath of project.orderedPaths) {
    const doc = project.files.get(relPath)?.document;
    for (const text of doc ? collectStrings(doc) : []) {
      for (const call of findAssetCalls(text)) {
        if (call.name !== null) {
          names.add(call.name);
        }
      }
    }
  }
  return [...names].sort(compareCodePoints);
}
