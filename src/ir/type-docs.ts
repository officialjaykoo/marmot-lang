import { qualifiedName } from "./namespaces.ts";
import { compareCodePoints } from "./ordering.ts";
import type { TypeDocument } from "./schema.ts";

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

/**
 * Every `{ "type": "ref", "name": ... }` inside a value (M13), in document order. Walks with an
 * explicit work list.
 */
export function collectTypeRefNames(value: unknown): string[] {
  const names: string[] = [];
  const work: unknown[] = [value];
  while (work.length > 0) {
    const current = work.pop();
    if (Array.isArray(current)) {
      for (let i = current.length - 1; i >= 0; i -= 1) {
        work.push(current[i]);
      }
    } else if (isRecord(current)) {
      if (current.type === "ref" && typeof current.name === "string") {
        names.push(current.name);
      }
      const values = Object.values(current);
      for (let i = values.length - 1; i >= 0; i -= 1) {
        work.push(values[i]);
      }
    }
  }
  return names;
}

/** The type names a type document refers to, sorted and deduplicated. */
export function typeDocDependencies(doc: TypeDocument): string[] {
  const names = collectTypeRefNames([doc.fields ?? {}, doc.variants ?? {}]);
  return [...new Set(names)].sort(compareCodePoints);
}

/**
 * Orders type documents so every type comes after the types it refers to (Kahn's algorithm, ties
 * broken by code-point order of the id). Types that sit on or behind a cycle are returned in
 * `cyclic` instead. Refs to unknown names are ignored here (they are MMX-E003).
 */
export function orderTypeDocs<T extends { relPath: string; doc: TypeDocument }>(
  items: readonly T[],
): { ordered: T[]; cyclic: T[] } {
  // Keyed by qualified name (M15: `folder/id` inside a namespace folder).
  const byId = new Map<string, T>();
  for (const item of items) {
    const name = qualifiedName(item.relPath, item.doc.id);
    if (!byId.has(name)) {
      byId.set(name, item);
    }
  }
  const deps = new Map<string, string[]>();
  for (const [id, item] of byId) {
    deps.set(
      id,
      typeDocDependencies(item.doc).filter((name) => byId.has(name)),
    );
  }
  const placed = new Set<string>();
  const ordered: T[] = [];
  const ids = [...byId.keys()].sort(compareCodePoints);
  let progressed = true;
  while (progressed) {
    progressed = false;
    for (const id of ids) {
      if (placed.has(id)) {
        continue;
      }
      if ((deps.get(id) ?? []).every((dep) => placed.has(dep))) {
        placed.add(id);
        const item = byId.get(id);
        if (item) {
          ordered.push(item);
        }
        progressed = true;
        break;
      }
    }
  }
  const cyclic: T[] = [];
  for (const id of ids) {
    const item = byId.get(id);
    if (item && !placed.has(id)) {
      cyclic.push(item);
    }
  }
  return { ordered, cyclic };
}
