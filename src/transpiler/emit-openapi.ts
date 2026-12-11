import { compareCodePoints } from "../ir/ordering.ts";
import type { EndpointDocument, ModelDocument, ObjectTypeMap, TypeRef } from "../ir/schema.ts";
import type { EmittedFile } from "./emit-zod.ts";

function typeRefToOpenApiSchema(typeRef: TypeRef): Record<string, unknown> {
  let schema: Record<string, unknown>;
  switch (typeRef.type) {
    case "string":
      schema = { type: "string" };
      if (typeRef.min !== undefined) {
        schema.minLength = typeRef.min;
      }
      if (typeRef.max !== undefined) {
        schema.maxLength = typeRef.max;
      }
      if (typeRef.pattern !== undefined) {
        schema.pattern = typeRef.pattern;
      }
      break;
    case "int":
      schema = { type: "integer" };
      if (typeRef.min !== undefined) {
        schema.minimum = typeRef.min;
      }
      if (typeRef.max !== undefined) {
        schema.maximum = typeRef.max;
      }
      break;
    case "bigint":
      schema = { type: "string", pattern: "^-?\\d+$" };
      break;
    case "decimal":
      schema = {
        type: "string",
        pattern: "^-?\\d+(\\.\\d+)?$",
        description: `decimal(${typeRef.precision ?? 18},${typeRef.scale ?? 2})`,
      };
      break;
    case "boolean":
      schema = { type: "boolean" };
      break;
    case "uuid":
      schema = { type: "string", format: "uuid" };
      break;
    case "timestamp":
      schema = { type: "string", format: "date-time" };
      break;
    case "enum":
      schema = { type: "string", enum: [...typeRef.values] };
      break;
    case "ref":
      schema = { description: `mmx type '${typeRef.name}'` };
      break;
    case "json_any":
      schema = {};
      break;
    case "map":
      schema = { type: "object", additionalProperties: typeRefToOpenApiSchema(typeRef.values) };
      break;
    case "json":
      schema = typeRef.schema
        ? objectMapToOpenApiSchema(typeRef.schema)
        : { type: "object", additionalProperties: true };
      break;
    case "array":
      schema = {
        type: "array",
        items: typeRefToOpenApiSchema(typeRef.items),
      };
      if (typeRef.min !== undefined) {
        schema.minItems = typeRef.min;
      }
      if (typeRef.max !== undefined) {
        schema.maxItems = typeRef.max;
      }
      break;
  }
  if (typeRef.nullable) {
    return { anyOf: [schema, { type: "null" }] };
  }
  return schema;
}

function objectMapToOpenApiSchema(obj: ObjectTypeMap): Record<string, unknown> {
  const properties: Record<string, unknown> = {};
  const required: string[] = [];
  for (const key of Object.keys(obj).sort(compareCodePoints)) {
    const ref = obj[key];
    if (!ref) {
      continue;
    }
    properties[key] = typeRefToOpenApiSchema(ref);
    if (!ref.nullable) {
      required.push(key);
    }
  }
  const out: Record<string, unknown> = {
    type: "object",
    properties,
  };
  if (required.length > 0) {
    out.required = required;
  }
  return out;
}

function toOpenApiPath(honoPath: string): string {
  return honoPath.replace(/:([a-zA-Z0-9_]+)/g, "{$1}");
}

export function buildOpenApiDocument(
  endpoints: { relPath: string; doc: EndpointDocument }[],
  models: { relPath: string; doc: ModelDocument }[],
): Record<string, unknown> {
  const sortedEndpoints = [...endpoints].sort((a, b) => compareCodePoints(a.doc.id, b.doc.id));
  const paths: Record<string, Record<string, unknown>> = {};
  let usesBearer = false;

  const modelErrors = new Map<string, { http_status: number; message: string }>();
  for (const m of models) {
    for (const err of m.doc.errors ?? []) {
      modelErrors.set(err.code, { http_status: err.http_status, message: err.message });
    }
  }

  for (const ep of sortedEndpoints) {
    const oaPath = toOpenApiPath(ep.doc.route.path);
    const methodLower = ep.doc.route.method.toLowerCase();
    const parameters: Record<string, unknown>[] = [];

    for (const [name, ref] of Object.entries(ep.doc.input?.params ?? {}).sort(([a], [b]) =>
      compareCodePoints(a, b),
    )) {
      parameters.push({
        name,
        in: "path",
        required: true,
        schema: typeRefToOpenApiSchema(ref),
      });
    }
    for (const [name, ref] of Object.entries(ep.doc.input?.query ?? {}).sort(([a], [b]) =>
      compareCodePoints(a, b),
    )) {
      parameters.push({
        name,
        in: "query",
        required: !ref.nullable,
        schema: typeRefToOpenApiSchema(ref),
      });
    }
    for (const [name, ref] of Object.entries(ep.doc.input?.headers ?? {}).sort(([a], [b]) =>
      compareCodePoints(a, b),
    )) {
      parameters.push({
        name,
        in: "header",
        required: !ref.nullable,
        schema: typeRefToOpenApiSchema(ref),
      });
    }

    const responses: Record<string, unknown> = {};
    const lastStep = ep.doc.steps[ep.doc.steps.length - 1];
    const retContentType =
      lastStep?.op === "return" && lastStep.content_type
        ? lastStep.content_type
        : "application/json";
    const isBinaryRet = lastStep?.op === "return" && lastStep.body_base64 !== undefined;
    const isRawTextRet = lastStep?.op === "return" && lastStep.raw_body !== undefined;
    for (const [status, schemaMap] of Object.entries(ep.doc.output).sort(([a], [b]) =>
      compareCodePoints(a, b),
    )) {
      responses[status] = {
        description: `HTTP ${status} response`,
        content: {
          [retContentType]: {
            schema: isBinaryRet
              ? { type: "string", format: "binary" }
              : isRawTextRet
                ? retContentType.includes("json")
                  ? { type: ["array", "object"] }
                  : { type: "string" }
                : objectMapToOpenApiSchema(schemaMap),
          },
        },
      };
    }

    const operation: Record<string, unknown> = {
      operationId: ep.doc.id,
      responses,
    };
    if (ep.doc.auth?.required) {
      usesBearer = true;
      operation.security = [{ bearerAuth: [] }];
      if (!responses["401"]) {
        responses["401"] = { description: "Unauthorized" };
      }
      if (!responses["403"] && (ep.doc.auth.roles?.length ?? 0) > 0) {
        responses["403"] = { description: "Forbidden" };
      }
    }
    if (parameters.length > 0) {
      operation.parameters = parameters;
    }
    if (ep.doc.input?.body) {
      operation.requestBody = {
        required: true,
        content: {
          "application/json": {
            schema: objectMapToOpenApiSchema(ep.doc.input.body),
          },
        },
      };
    }

    const existingPathItem = paths[oaPath] ?? {};
    existingPathItem[methodLower] = operation;
    paths[oaPath] = existingPathItem;
  }

  const doc: Record<string, unknown> = {
    openapi: "3.1.0",
    info: {
      title: "MarmotLang Service API",
      version: "0.1.0",
    },
    paths,
  };
  if (usesBearer) {
    doc.components = {
      securitySchemes: {
        bearerAuth: {
          type: "http",
          scheme: "bearer",
          bearerFormat: "JWT",
        },
      },
    };
  }
  return doc;
}

export function emitOpenApiFiles(
  endpoints: { relPath: string; doc: EndpointDocument }[],
  models: { relPath: string; doc: ModelDocument }[],
): EmittedFile[] {
  const doc = buildOpenApiDocument(endpoints, models);
  const jsonText = `${JSON.stringify(doc, null, 2)}\n`;
  return [
    {
      relPath: "generated/openapi.json",
      content: jsonText,
    },
    {
      relPath: "generated/openapi.ts",
      content: [
        "// DO NOT EDIT. Auto-generated by mmx build.",
        `export const OPENAPI_SPEC = ${jsonText.trimEnd()} as const;`,
        "",
      ].join("\n"),
    },
  ];
}
