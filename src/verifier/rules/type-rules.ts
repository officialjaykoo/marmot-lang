import type { LoadedMmxProject } from "../../core/project.ts";
import { namespaceOf, qualifiedName } from "../../ir/namespaces.ts";
import { compareCodePoints } from "../../ir/ordering.ts";
import type { TypeDocument, TypeRef } from "../../ir/schema.ts";
import { collectTypeRefNames, orderTypeDocs } from "../../ir/type-docs.ts";
import { type MmxDiagnostic, createDiagnostic } from "../diagnostics.ts";

// M13 (docs/spec/06-self-hosting.md G2): `kind: "type"` documents and `{ "type": "ref" }` refs.

function checkTypeShape(relPath: string, doc: TypeDocument, diagnostics: MmxDiagnostic[]): void {
  const fail = (message: string): void => {
    diagnostics.push(
      createDiagnostic({
        code: "MMX-E001",
        severity: "ERROR",
        file: relPath,
        node_id: doc.id,
        message,
      }),
    );
  };
  const isRecordType = doc.fields !== undefined;
  const isSumType = doc.tag !== undefined || doc.variants !== undefined;
  if (isRecordType === isSumType) {
    fail(
      `Type '${doc.id}' must declare either 'fields' (a record) or 'tag' + 'variants' (a tagged sum type).`,
    );
    return;
  }
  if (!isSumType) {
    return;
  }
  if (doc.tag === undefined || doc.variants === undefined) {
    fail(`Type '${doc.id}' needs both 'tag' and 'variants'.`);
    return;
  }
  const names = Object.keys(doc.variants).sort(compareCodePoints);
  if (names.length === 0) {
    fail(`Type '${doc.id}' must declare at least one variant.`);
    return;
  }
  for (const name of names) {
    const fields = doc.variants[name] ?? {};
    if (doc.tag in fields) {
      fail(
        `Variant '${name}' of type '${doc.id}' must not declare the tag field '${doc.tag}'; it holds the variant name.`,
      );
    }
  }
}

function isRuntimeOnlyType(t: TypeRef): boolean {
  if (t.type === "ref" || t.type === "json_any" || t.type === "map") {
    return true;
  }
  return t.type === "array" && (t.items.type === "ref" || t.items.type === "json_any");
}

export function runTypeRules(project: LoadedMmxProject): MmxDiagnostic[] {
  const diagnostics: MmxDiagnostic[] = [];
  const types: { relPath: string; doc: TypeDocument }[] = [];
  const typeIds = new Set<string>();

  for (const relPath of project.orderedPaths) {
    const doc = project.files.get(relPath)?.document;
    if (doc?.kind !== "type") {
      continue;
    }
    const name = qualifiedName(relPath, doc.id);
    if (typeIds.has(name)) {
      diagnostics.push(
        createDiagnostic({
          code: "MMX-E002",
          severity: "ERROR",
          file: relPath,
          node_id: doc.id,
          message: `Duplicate type ID '${name}'.`,
          actual: name,
        }),
      );
      continue;
    }
    typeIds.add(name);
    types.push({ relPath, doc });
    checkTypeShape(relPath, doc, diagnostics);
  }

  for (const relPath of project.orderedPaths) {
    const doc = project.files.get(relPath)?.document;
    if (!doc) {
      continue;
    }
    const nodeId = doc.kind === "model" ? doc.domain : doc.id;
    const unknown = [...new Set(collectTypeRefNames(doc))]
      .filter((name) => !typeIds.has(name))
      .sort(compareCodePoints);
    for (const name of unknown) {
      diagnostics.push(
        createDiagnostic({
          code: "MMX-E003",
          severity: "ERROR",
          file: relPath,
          node_id: nodeId,
          message: `Type reference '${name}' does not name a 'kind: "type"' document.`,
          expected: [...typeIds].sort(compareCodePoints),
          actual: name,
        }),
      );
    }
    if (doc.kind === "model") {
      for (const table of doc.tables ?? []) {
        for (const [column, typeRef] of Object.entries(table.columns).sort(([a], [b]) =>
          compareCodePoints(a, b),
        )) {
          if (isRuntimeOnlyType(typeRef)) {
            diagnostics.push(
              createDiagnostic({
                code: "MMX-E001",
                severity: "ERROR",
                file: relPath,
                node_id: table.id,
                message: `Column '${table.id}.${column}' cannot use a 'ref', 'json_any' or 'map' type; store it as 'json'.`,
                actual: typeRef.type,
              }),
            );
          }
        }
      }
    }
  }

  const { cyclic } = orderTypeDocs(types);
  const first = cyclic[0];
  if (first) {
    const ids = cyclic.map((item) => qualifiedName(item.relPath, item.doc.id));
    diagnostics.push(
      createDiagnostic({
        code: "MMX-E013",
        severity: "ERROR",
        file: first.relPath,
        node_id: first.doc.id,
        message: `Circular type reference: ${ids.join(", ")}. Represent trees as node tables (ids), not recursive types.`,
        actual: ids,
      }),
    );
  }

  return diagnostics;
}
