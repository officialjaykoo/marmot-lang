import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { buildMinimalKindSchema, buildMmxJsonSchema } from "../src/ir/json-schema.ts";
import { SCHEMA_VERSION } from "../src/ir/schema.ts";

export { buildMinimalKindSchema, buildMmxJsonSchema };

if (import.meta.main) {
  const outPath = resolve(process.cwd(), `schemas/mmx-ir-v${SCHEMA_VERSION}.schema.json`);
  mkdirSync(dirname(outPath), { recursive: true });
  const schemaObj = buildMmxJsonSchema();
  writeFileSync(outPath, `${JSON.stringify(schemaObj, null, 2)}\n`, "utf8");
  console.log(`Exported schema to ${outPath.replace(/\\/g, "/")}`);
}
