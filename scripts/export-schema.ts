import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { zodToJsonSchema } from "zod-to-json-schema";
import {
  EndpointSchema,
  JobSchema,
  LeafStepSchema,
  MmxDocumentSchema,
  ModelSchema,
  ObjectSchema,
  SCHEMA_VERSION,
  TypeRefSchema,
} from "../src/ir/schema.ts";

export function buildMmxJsonSchema(): Record<string, unknown> {
  const generated = zodToJsonSchema(MmxDocumentSchema, {
    name: "MmxDocument",
    target: "jsonSchema2019-09",
    $refStrategy: "root",
    definitions: {
      TypeRef: TypeRefSchema,
      ObjectSchema,
      LeafStep: LeafStepSchema,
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

export function buildMinimalKindSchema(
  kind: "model" | "endpoint" | "job",
): Record<string, unknown> {
  const targetSchema =
    kind === "model" ? ModelSchema : kind === "endpoint" ? EndpointSchema : JobSchema;
  return zodToJsonSchema(targetSchema, {
    name: `Mmx_${kind}`,
    target: "jsonSchema2019-09",
    $refStrategy: "root",
    definitions: {
      TypeRef: TypeRefSchema,
      ObjectSchema,
      ...(kind !== "model" ? { LeafStep: LeafStepSchema } : {}),
    },
  }) as Record<string, unknown>;
}

if (import.meta.main) {
  const outPath = resolve(process.cwd(), `schemas/mmx-ir-v${SCHEMA_VERSION}.schema.json`);
  mkdirSync(dirname(outPath), { recursive: true });
  const schemaObj = buildMmxJsonSchema();
  writeFileSync(outPath, `${JSON.stringify(schemaObj, null, 2)}\n`, "utf8");
  console.log(`Exported schema to ${outPath.replace(/\\/g, "/")}`);
}
