import { zodToJsonSchema } from "zod-to-json-schema";
import {
  CommandSchema,
  CommandTestSchema,
  EndpointSchema,
  EndpointTestSchema,
  EnvRefSchema,
  ExprStringSchema,
  FilterOperatorSchema,
  FnSchema,
  FnTestSchema,
  JobSchema,
  LeafStepSchema,
  MmxDocumentSchema,
  ModelSchema,
  NodeIdSchema,
  ObjectSchema,
  PrimitiveTypeRefSchema,
  RetryPolicySchema,
  SCHEMA_VERSION,
  TopLevelStepSchema,
  TypeDocSchema,
  TypeRefSchema,
} from "./schema.ts";

export function buildMmxJsonSchema(): Record<string, unknown> {
  const generated = zodToJsonSchema(MmxDocumentSchema, {
    name: "MmxDocument",
    target: "jsonSchema2019-09",
    $refStrategy: "root",
    definitions: {
      NodeId: NodeIdSchema,
      Expr: ExprStringSchema,
      EnvRef: EnvRefSchema,
      PrimitiveType: PrimitiveTypeRefSchema,
      TypeRef: TypeRefSchema,
      ObjectSchema,
      FilterOperator: FilterOperatorSchema,
      RetryPolicy: RetryPolicySchema,
      LeafStep: LeafStepSchema,
      TopLevelStep: TopLevelStepSchema,
      EndpointTest: EndpointTestSchema,
    },
  });

  const { $schema: _ignored, ...rest } = generated;

  return {
    $schema: "https://json-schema.org/draft/2020-12/schema",
    $id: `https://marmotlang.dev/schemas/mmx-ir-v${SCHEMA_VERSION}.schema.json`,
    title: `MMX-IR v${SCHEMA_VERSION} Schema`,
    ...rest,
  };
}

function isPlainObject(v: unknown): v is Record<string, unknown> {
  return typeof v === "object" && v !== null && !Array.isArray(v);
}

function deduplicateSubschemas(root: Record<string, unknown>): Record<string, unknown> {
  const parsed: unknown = JSON.parse(JSON.stringify(root));
  if (!isPlainObject(parsed)) {
    return root;
  }
  const defs: Record<string, unknown> = isPlainObject(parsed.definitions) ? parsed.definitions : {};

  const canonicalToDefName = new Map<string, string>();
  for (const [name, defVal] of Object.entries(defs)) {
    const json = JSON.stringify(defVal);
    if (json.length >= 40) {
      canonicalToDefName.set(json, name);
    }
  }

  const counts = new Map<string, number>();
  function countNodes(node: unknown, isTopDefValue: boolean): void {
    if (Array.isArray(node)) {
      for (const item of node) {
        countNodes(item, false);
      }
      return;
    }
    if (!isPlainObject(node)) {
      return;
    }
    for (const [k, v] of Object.entries(node)) {
      if (k === "definitions" && isPlainObject(v)) {
        for (const dv of Object.values(v)) {
          countNodes(dv, true);
        }
      } else {
        countNodes(v, false);
      }
    }
    if (!isTopDefValue && !("$ref" in node) && !("definitions" in node)) {
      const json = JSON.stringify(node);
      if (json.length >= 80 && !canonicalToDefName.has(json)) {
        counts.set(json, (counts.get(json) ?? 0) + 1);
      }
    }
  }
  countNodes(parsed, false);

  let subIdx = 1;
  for (const [json, count] of [...counts.entries()].sort((a, b) => b[0].length - a[0].length)) {
    if (count >= 2) {
      const defName = `Shared_${subIdx}`;
      subIdx += 1;
      defs[defName] = JSON.parse(json);
      canonicalToDefName.set(json, defName);
    }
  }

  function replaceNodes(node: unknown, topDefKey?: string): unknown {
    if (Array.isArray(node)) {
      return node.map((item) => replaceNodes(item));
    }
    if (!isPlainObject(node)) {
      return node;
    }
    const out: Record<string, unknown> = {};
    for (const [k, v] of Object.entries(node)) {
      if (k === "definitions" && isPlainObject(v)) {
        const nextDefs: Record<string, unknown> = {};
        for (const [dk, dv] of Object.entries(v)) {
          nextDefs[dk] = replaceNodes(dv, dk);
        }
        out[k] = nextDefs;
      } else {
        out[k] = replaceNodes(v);
      }
    }
    if (!("$ref" in out) && !("definitions" in out)) {
      const json = JSON.stringify(out);
      const matchName = canonicalToDefName.get(json);
      if (matchName && matchName !== topDefKey) {
        return { $ref: `#/definitions/${matchName}` };
      }
    }
    return out;
  }

  parsed.definitions = defs;
  const replaced = replaceNodes(parsed);
  return isPlainObject(replaced) ? replaced : parsed;
}

/** True for a union member whose `key` property (`op` of a step, `type` of a TypeRef) is excluded. */
function isExcludedVariant(node: unknown, key: string, exclude: ReadonlySet<string>): boolean {
  if (!isPlainObject(node) || !isPlainObject(node.properties)) {
    return false;
  }
  const tag = node.properties[key];
  return isPlainObject(tag) && typeof tag.const === "string" && exclude.has(tag.const);
}

/**
 * Removes excluded union members. zod-to-json-schema writes a repeated member as a ref by
 * position (`#/definitions/LeafStep/anyOf/16`), so the refs are renumbered to follow their member,
 * and a union member that refers to a removed variant is removed as well.
 */
function pruneVariants(root: unknown, tagKey: string, exclude: ReadonlySet<string>): unknown {
  // Pointer of each union array in `root` -> new index of each old index (undefined: removed).
  const remap = new Map<string, (number | undefined)[]>();

  function prune(node: unknown, pointer: string): unknown {
    if (Array.isArray(node)) {
      return node.map((item, i) => prune(item, `${pointer}/${i}`));
    }
    if (!isPlainObject(node)) {
      return node;
    }
    const out: Record<string, unknown> = {};
    for (const [key, value] of Object.entries(node)) {
      const at = `${pointer}/${key}`;
      if ((key === "anyOf" || key === "oneOf") && Array.isArray(value)) {
        const indexes: (number | undefined)[] = [];
        const kept: unknown[] = [];
        for (const [i, variant] of value.entries()) {
          if (isExcludedVariant(variant, tagKey, exclude)) {
            indexes.push(undefined);
          } else {
            indexes.push(kept.length);
            kept.push(prune(variant, `${at}/${i}`));
          }
        }
        remap.set(at, indexes);
        out[key] = kept;
      } else {
        out[key] = prune(value, at);
      }
    }
    return out;
  }

  /** The ref after pruning, or undefined when it points into a removed variant. */
  function movedRef(ref: string): string | undefined {
    const segs = ref.split("/");
    const out: string[] = [];
    let oldPointer = "";
    for (const [i, seg] of segs.entries()) {
      const indexes = i === 0 ? undefined : remap.get(oldPointer);
      if (indexes === undefined) {
        out.push(seg);
      } else {
        const next = indexes[Number(seg)];
        if (next === undefined) {
          return undefined;
        }
        out.push(String(next));
      }
      oldPointer = i === 0 ? seg : `${oldPointer}/${seg}`;
    }
    return out.join("/");
  }

  function fixRefs(node: unknown): unknown {
    if (Array.isArray(node)) {
      return node.map(fixRefs);
    }
    if (!isPlainObject(node)) {
      return node;
    }
    const out: Record<string, unknown> = {};
    for (const [key, value] of Object.entries(node)) {
      if ((key === "anyOf" || key === "oneOf") && Array.isArray(value)) {
        out[key] = value
          .filter((v) => !(isPlainObject(v) && typeof v.$ref === "string" && !movedRef(v.$ref)))
          .map(fixRefs);
      } else if (key === "$ref" && typeof value === "string") {
        out[key] = movedRef(value) ?? value;
      } else {
        out[key] = fixRefs(value);
      }
    }
    return out;
  }

  const pruned = prune(root, "#");
  return remap.size > 0 ? fixRefs(pruned) : pruned;
}

export interface MinimalKindSchemaOptions {
  /** Step ops the target project cannot use (e.g. `fs_*` without an `fs` capability); dropped to save prompt tokens. */
  readonly excludeOps?: readonly string[];
  /** Fields of a step op the target project cannot use (e.g. `map.fn` without a callable fn); dropped likewise. */
  readonly excludeOpFields?: Readonly<Record<string, readonly string[]>>;
  /** TypeRef kinds the target cannot use (e.g. `ref` in a project without `type` documents, M13). */
  readonly excludeTypeRefs?: readonly string[];
}

/** Removes the given properties (and their `required` entries) from the op variants named in `fields`. */
function pruneOpFields(
  node: unknown,
  fields: Readonly<Record<string, readonly string[]>>,
): unknown {
  if (Array.isArray(node)) {
    return node.map((item) => pruneOpFields(item, fields));
  }
  if (!isPlainObject(node)) {
    return node;
  }
  const props = node.properties;
  const op = isPlainObject(props) ? props.op : undefined;
  const drop = isPlainObject(op) && typeof op.const === "string" ? fields[op.const] : undefined;
  const out: Record<string, unknown> = {};
  for (const [key, value] of Object.entries(node)) {
    if (drop && key === "properties" && isPlainObject(value)) {
      const kept: Record<string, unknown> = {};
      for (const [name, sub] of Object.entries(value)) {
        if (!drop.includes(name)) {
          kept[name] = pruneOpFields(sub, fields);
        }
      }
      out[key] = kept;
    } else if (drop && key === "required" && Array.isArray(value)) {
      out[key] = value.filter((name) => typeof name !== "string" || !drop.includes(name));
    } else {
      out[key] = pruneOpFields(value, fields);
    }
  }
  return out;
}

export type MmxDocumentKind = "model" | "endpoint" | "job" | "fn" | "command" | "type";

const KIND_SCHEMAS = {
  model: ModelSchema,
  endpoint: EndpointSchema,
  job: JobSchema,
  fn: FnSchema,
  command: CommandSchema,
  type: TypeDocSchema,
} as const;

const KIND_TEST_DEFS = {
  model: {},
  endpoint: { EndpointTest: EndpointTestSchema },
  job: {},
  fn: { FnTest: FnTestSchema },
  command: { CommandTest: CommandTestSchema },
  type: {},
} as const;

export function buildMinimalKindSchema(
  kind: MmxDocumentKind,
  options: MinimalKindSchemaOptions = {},
): Record<string, unknown> {
  const targetSchema = KIND_SCHEMAS[kind];

  const baseDefs = {
    NodeId: NodeIdSchema,
    EnvRef: EnvRefSchema,
    PrimitiveType: PrimitiveTypeRefSchema,
    TypeRef: TypeRefSchema,
    ObjectSchema,
  };

  const fullDefs =
    kind === "model"
      ? baseDefs
      : {
          ...baseDefs,
          Expr: ExprStringSchema,
          FilterOperator: FilterOperatorSchema,
          RetryPolicy: RetryPolicySchema,
          LeafStep: LeafStepSchema,
          TopLevelStep: TopLevelStepSchema,
          ...KIND_TEST_DEFS[kind],
        };

  const raw = zodToJsonSchema(targetSchema, {
    name: `Mmx_${kind}`,
    target: "jsonSchema2019-09",
    $refStrategy: "root",
    definitions: fullDefs,
  });

  const { $schema: _ignored, ...rest } = raw;
  const excludeOps = new Set(options.excludeOps ?? []);
  const excludeTypeRefs = new Set(options.excludeTypeRefs ?? []);
  const withoutTypeRefs =
    excludeTypeRefs.size > 0 ? pruneVariants(rest, "type", excludeTypeRefs) : rest;
  const withoutOps =
    excludeOps.size > 0 ? pruneVariants(withoutTypeRefs, "op", excludeOps) : withoutTypeRefs;
  const opFields = options.excludeOpFields ?? {};
  const pruned =
    Object.keys(opFields).length > 0 ? pruneOpFields(withoutOps, opFields) : withoutOps;
  const prunedRoot = isPlainObject(pruned) ? pruned : rest;
  return deduplicateSubschemas(deduplicateSubschemas(prunedRoot));
}
