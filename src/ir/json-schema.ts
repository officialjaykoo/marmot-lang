import { zodToJsonSchema } from "zod-to-json-schema";
import {
  EndpointSchema,
  EndpointTestSchema,
  EnvRefSchema,
  ExprStringSchema,
  FilterOperatorSchema,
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

export function buildMinimalKindSchema(
  kind: "model" | "endpoint" | "job",
): Record<string, unknown> {
  const targetSchema =
    kind === "model" ? ModelSchema : kind === "endpoint" ? EndpointSchema : JobSchema;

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
          ...(kind === "endpoint" ? { EndpointTest: EndpointTestSchema } : {}),
        };

  const raw = zodToJsonSchema(targetSchema, {
    name: `Mmx_${kind}`,
    target: "jsonSchema2019-09",
    $refStrategy: "root",
    definitions: fullDefs,
  });

  const { $schema: _ignored, ...rest } = raw;
  return deduplicateSubschemas(deduplicateSubschemas(rest));
}
