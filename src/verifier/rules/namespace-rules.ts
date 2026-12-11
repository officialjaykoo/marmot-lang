import type { LoadedMmxProject } from "../../core/project.ts";
import {
  NAMESPACE_SEGMENT_REGEX,
  namespaceOf,
  namespaceOfName,
  qualifiedName,
} from "../../ir/namespaces.ts";
import { compareCodePoints } from "../../ir/ordering.ts";
import { collectTypeRefNames } from "../../ir/type-docs.ts";
import { type MmxDiagnostic, createDiagnostic } from "../diagnostics.ts";

// M15 (docs/spec/06-self-hosting.md G7): namespace folders and `export: false`.

/** fn names referenced by `call`, `map` and `reduce` anywhere in a document (work list). */
function collectFnRefNames(value: unknown): string[] {
  const names: string[] = [];
  const work: unknown[] = [value];
  while (work.length > 0) {
    const current = work.pop();
    if (Array.isArray(current)) {
      work.push(...current);
    } else if (typeof current === "object" && current !== null) {
      const op = "op" in current ? current.op : undefined;
      const fn = "fn" in current ? current.fn : undefined;
      if ((op === "call" || op === "map" || op === "reduce") && typeof fn === "string") {
        names.push(fn);
      }
      work.push(...Object.values(current));
    }
  }
  return names;
}

export function runNamespaceRules(project: LoadedMmxProject): MmxDiagnostic[] {
  const diagnostics: MmxDiagnostic[] = [];
  const privateFns = new Set<string>();
  const privateTypes = new Set<string>();
  const fnNames = new Set<string>();

  for (const relPath of project.orderedPaths) {
    const ns = namespaceOf(relPath);
    const bad = ns.split("/").filter((seg) => ns !== "" && !NAMESPACE_SEGMENT_REGEX.test(seg));
    if (bad.length > 0) {
      diagnostics.push(
        createDiagnostic({
          code: "MMX-E002",
          severity: "ERROR",
          file: relPath,
          node_id: "root",
          message: `Invalid namespace folder '${bad.join("', '")}'. Must match ${NAMESPACE_SEGMENT_REGEX.source}.`,
          expected: NAMESPACE_SEGMENT_REGEX.source,
          actual: bad,
        }),
      );
    }
    const doc = project.files.get(relPath)?.document;
    if (doc?.kind === "fn") {
      // Two fns with one qualified name would share a generated file (types: type-rules.ts).
      const name = qualifiedName(relPath, doc.id);
      if (fnNames.has(name)) {
        diagnostics.push(
          createDiagnostic({
            code: "MMX-E002",
            severity: "ERROR",
            file: relPath,
            node_id: doc.id,
            message: `Duplicate fn ID '${name}'.`,
            actual: name,
          }),
        );
      }
      fnNames.add(name);
    }
    if (doc?.kind === "fn" && doc.export === false) {
      privateFns.add(qualifiedName(relPath, doc.id));
    } else if (doc?.kind === "type" && doc.export === false) {
      privateTypes.add(qualifiedName(relPath, doc.id));
    }
  }

  for (const relPath of project.orderedPaths) {
    const doc = project.files.get(relPath)?.document;
    if (!doc) {
      continue;
    }
    const ns = namespaceOf(relPath);
    const nodeId = doc.kind === "model" ? doc.domain : doc.id;
    const hidden = [
      ...collectFnRefNames(doc).filter((name) => privateFns.has(name)),
      ...collectTypeRefNames(doc).filter((name) => privateTypes.has(name)),
    ].filter((name) => namespaceOfName(name) !== ns);
    for (const name of [...new Set(hidden)].sort(compareCodePoints)) {
      diagnostics.push(
        createDiagnostic({
          code: "MMX-E003",
          severity: "ERROR",
          file: relPath,
          node_id: nodeId,
          message: `'${name}' is not exported (export: false); only documents in namespace '${namespaceOfName(name)}' may use it.`,
          actual: name,
        }),
      );
    }
  }
  return diagnostics;
}
