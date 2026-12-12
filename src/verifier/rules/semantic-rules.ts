import type { LoadedMmxFile, LoadedMmxProject } from "../../core/project.ts";
import { extractTemplateInterpolations, validateExpr } from "../../ir/expr-guard.ts";
import { type RpnNode, parseExpr } from "../../ir/expr-parser.ts";
import { compareCodePoints } from "../../ir/ordering.ts";
import type {
  CommandDocument,
  EndpointDocument,
  FnDocument,
  JobDocument,
  LeafStep,
  ModelDocument,
  ObjectTypeMap,
  TopLevelStep,
  TypeRef,
} from "../../ir/schema.ts";
import { type LinkedSymbols, collectLinkedSymbols } from "../dep-graph.ts";
import { type MmxDiagnostic, createDiagnostic } from "../diagnostics.ts";

type ScalarKind =
  | "string"
  | "int"
  | "bigint"
  | "decimal"
  | "boolean"
  | "uuid"
  | "timestamp"
  | "enum"
  | "json"
  | "array"
  | "float_literal"
  | "null"
  | "unknown";

interface FieldTypeInfo {
  kind: ScalarKind;
  nullable: boolean;
  isNumericStringLiteral?: boolean;
  nested?: Map<string, FieldTypeInfo>;
  itemInfo?: FieldTypeInfo;
}

type StepValueType =
  | { tag: "scalar"; info: FieldTypeInfo }
  | { tag: "record"; fields: Map<string, FieldTypeInfo> }
  | {
      tag: "parallel";
      branches: Map<
        string,
        {
          data: FieldTypeInfo;
          fields: Map<string, FieldTypeInfo>;
        }
      >;
    };

function typeRefToFieldInfo(typeRef: TypeRef): FieldTypeInfo {
  const nullable = Boolean(typeRef.nullable);
  if (typeRef.type === "json") {
    const nested = new Map<string, FieldTypeInfo>();
    if (typeRef.schema) {
      for (const [k, v] of Object.entries(typeRef.schema)) {
        nested.set(k, typeRefToFieldInfo(v));
      }
    }
    return { kind: "json", nullable, nested };
  }
  if (typeRef.type === "array") {
    const items = typeRef.items;
    const itemNullable = Boolean(items.nullable);
    if (items.type === "json") {
      const nested = new Map<string, FieldTypeInfo>();
      if (items.schema) {
        for (const [k, v] of Object.entries(items.schema)) {
          nested.set(k, typeRefToFieldInfo(v));
        }
      }
      return {
        kind: "array",
        nullable,
        itemInfo: { kind: "json", nullable: itemNullable, nested },
      };
    }
    return {
      kind: "array",
      nullable,
      itemInfo: { kind: scalarKindOf(items.type), nullable: itemNullable },
    };
  }
  return { kind: scalarKindOf(typeRef.type), nullable };
}

/** Named types (`ref`) and `json_any` are JSON values whose fields are checked at runtime (M13). */
function scalarKindOf(type: TypeRef["type"]): ScalarKind {
  return type === "ref" || type === "json_any" || type === "map" ? "json" : type;
}

function objectMapToFields(obj?: ObjectTypeMap): Map<string, FieldTypeInfo> {
  const map = new Map<string, FieldTypeInfo>();
  if (!obj) {
    return map;
  }
  for (const [k, v] of Object.entries(obj)) {
    map.set(k, typeRefToFieldInfo(v));
  }
  return map;
}

interface InputEnv {
  params: Map<string, FieldTypeInfo>;
  query: Map<string, FieldTypeInfo>;
  headers: Map<string, FieldTypeInfo>;
  body: Map<string, FieldTypeInfo>;
  args?: Map<string, FieldTypeInfo>;
  flags?: Map<string, FieldTypeInfo>;
  jobRow?: Map<string, FieldTypeInfo>;
  fnInputs?: Map<string, FieldTypeInfo>;
  localVars?: Map<string, FieldTypeInfo>;
  envVars?: Set<string>;
  allowSummary?: boolean;
  allowErrorRef?: boolean;
  returnMode?: "endpoint" | "fn" | "command" | "job";
  fnOutput?: TypeRef;
}

interface InferResult {
  info: FieldTypeInfo;
  hasDecimalOperand: boolean;
  missingRef?: string;
  /** A binary `+`, `-`, `*`, `/` or `%` appears anywhere in the expression. */
  rawArithmetic?: boolean;
  /** A floating-point number literal appears anywhere in the expression. */
  floatLiteral?: boolean;
}

function resolvePathInfo(
  pathExpr: string,
  inputEnv: InputEnv,
  stepEnv: Map<string, StepValueType>,
): { found: boolean; info: FieldTypeInfo; label: string } {
  const parts = pathExpr.split(".");
  const root = parts[0];

  if (root === "auth") {
    const field = parts[1];
    if (field === "sub" || field === "role") {
      return { found: true, info: { kind: "string", nullable: false }, label: pathExpr };
    }
    return { found: false, info: { kind: "unknown", nullable: false }, label: pathExpr };
  }

  if (root === "env") {
    const envKey = parts[1];
    if (envKey && inputEnv.envVars?.has(envKey)) {
      return { found: true, info: { kind: "string", nullable: false }, label: pathExpr };
    }
    return { found: false, info: { kind: "unknown", nullable: false }, label: pathExpr };
  }

  if (root === "summary" && inputEnv.allowSummary) {
    const field = parts[1];
    if (
      field === "total_rows" ||
      field === "succeeded" ||
      field === "skipped" ||
      field === "failed" ||
      field === "duration_ms"
    ) {
      return { found: true, info: { kind: "int", nullable: false }, label: pathExpr };
    }
    if (field === "input_sha256") {
      return { found: true, info: { kind: "string", nullable: false }, label: pathExpr };
    }
    return { found: false, info: { kind: "unknown", nullable: false }, label: pathExpr };
  }

  if (root === "error" && inputEnv.allowErrorRef) {
    if (parts[1] === "message") {
      return { found: true, info: { kind: "string", nullable: false }, label: pathExpr };
    }
    return { found: false, info: { kind: "unknown", nullable: false }, label: pathExpr };
  }

  if (root === "input") {
    const directSource = inputEnv.fnInputs ?? inputEnv.jobRow;
    if (directSource && parts.length >= 2) {
      const topField = parts[1];
      const field = topField ? directSource.get(topField) : undefined;
      if (field) {
        let current = field;
        for (let i = 2; i < parts.length; i += 1) {
          const sub = parts[i];
          if (!sub || !current.nested) {
            return {
              found: current.kind === "json",
              info: { kind: "unknown", nullable: current.nullable },
              label: pathExpr,
            };
          }
          const next = current.nested.get(sub);
          if (!next) {
            return { found: false, info: { kind: "unknown", nullable: false }, label: pathExpr };
          }
          current = next;
        }
        return { found: true, info: current, label: pathExpr };
      }
      if (!inputEnv.args && !inputEnv.flags) {
        return { found: false, info: { kind: "unknown", nullable: false }, label: pathExpr };
      }
    }

    const section = parts[1];
    const fieldName = parts[2];
    const sectionMap =
      section === "params"
        ? inputEnv.params
        : section === "query"
          ? inputEnv.query
          : section === "headers"
            ? inputEnv.headers
            : section === "body"
              ? inputEnv.body
              : section === "args"
                ? inputEnv.args
                : section === "flags"
                  ? inputEnv.flags
                  : undefined;
    if (!sectionMap) {
      return { found: false, info: { kind: "unknown", nullable: false }, label: pathExpr };
    }
    if (!fieldName) {
      return { found: true, info: { kind: "json", nullable: false }, label: pathExpr };
    }
    const field = sectionMap.get(fieldName);
    if (!field) {
      return { found: false, info: { kind: "unknown", nullable: false }, label: pathExpr };
    }
    let current = field;
    for (let i = 3; i < parts.length; i += 1) {
      const sub = parts[i];
      if (!sub || !current.nested) {
        return {
          found: current.kind === "json",
          info: { kind: "unknown", nullable: current.nullable },
          label: pathExpr,
        };
      }
      const next = current.nested.get(sub);
      if (!next) {
        return { found: false, info: { kind: "unknown", nullable: false }, label: pathExpr };
      }
      current = next;
    }
    return { found: true, info: current, label: pathExpr };
  }

  if (root === "steps") {
    const stepId = parts[1];
    if (!stepId) {
      return { found: false, info: { kind: "unknown", nullable: false }, label: pathExpr };
    }
    const stepVal = stepEnv.get(stepId);
    if (!stepVal) {
      return { found: false, info: { kind: "unknown", nullable: false }, label: pathExpr };
    }

    if (parts.length === 2) {
      if (stepVal.tag === "scalar") {
        return { found: true, info: stepVal.info, label: pathExpr };
      }
      return { found: true, info: { kind: "json", nullable: false }, label: pathExpr };
    }

    if (stepVal.tag === "scalar") {
      let current = stepVal.info;
      for (let i = 2; i < parts.length; i += 1) {
        const sub = parts[i];
        if (!sub || !current.nested) {
          if (current.kind === "json") {
            return {
              found: true,
              info: { kind: "unknown", nullable: current.nullable },
              label: pathExpr,
            };
          }
          return { found: false, info: { kind: "unknown", nullable: false }, label: pathExpr };
        }
        const next = current.nested.get(sub);
        if (!next) {
          if (current.kind === "json" && current.nested.size === 0) {
            return {
              found: true,
              info: { kind: "unknown", nullable: current.nullable },
              label: pathExpr,
            };
          }
          return { found: false, info: { kind: "unknown", nullable: false }, label: pathExpr };
        }
        current = next;
      }
      return { found: true, info: current, label: pathExpr };
    }

    if (stepVal.tag === "record") {
      const col = parts[2];
      const field = col ? stepVal.fields.get(col) : undefined;
      if (!field) {
        return { found: false, info: { kind: "unknown", nullable: false }, label: pathExpr };
      }
      return { found: true, info: field, label: pathExpr };
    }

    if (stepVal.tag === "parallel") {
      const branchName = parts[2];
      const branch = branchName ? stepVal.branches.get(branchName) : undefined;
      if (!branch) {
        return { found: false, info: { kind: "unknown", nullable: false }, label: pathExpr };
      }
      const member = parts[3];
      if (!member) {
        return { found: true, info: { kind: "json", nullable: false }, label: pathExpr };
      }
      if (member === "used_fallback" || member === "ok") {
        return { found: true, info: { kind: "boolean", nullable: false }, label: pathExpr };
      }
      if (member === "data") {
        if (parts.length === 4) {
          return { found: true, info: branch.data, label: pathExpr };
        }
        const subField = parts[4];
        const resolved = subField ? branch.fields.get(subField) : undefined;
        if (!resolved) {
          return { found: false, info: { kind: "unknown", nullable: false }, label: pathExpr };
        }
        return { found: true, info: resolved, label: pathExpr };
      }
      return { found: false, info: { kind: "unknown", nullable: false }, label: pathExpr };
    }
  }

  return { found: false, info: { kind: "unknown", nullable: false }, label: pathExpr };
}

const REF_ROOTS = new Set(["input", "steps", "auth", "env", "summary", "error"]);

// Members that are methods or properties of the value, not part of a reference path.
const VALUE_MEMBERS = new Set([
  "length",
  "map",
  "filter",
  "reduce",
  "some",
  "every",
  "find",
  "includes",
  "toLowerCase",
  "toUpperCase",
  "trim",
  "startsWith",
  "endsWith",
  "slice",
  "join",
]);

const LIBRARY_RESULTS: ReadonlyMap<string, { info: FieldTypeInfo; decimal: boolean }> = (() => {
  const table = new Map<string, { info: FieldTypeInfo; decimal: boolean }>();
  const add = (
    ns: string,
    names: string[],
    kind: ScalarKind,
    nullable = false,
    decimal = false,
  ) => {
    for (const name of names) {
      table.set(`${ns}.${name}`, { info: { kind, nullable }, decimal });
    }
  };
  add("dec", ["add", "sub", "mul", "div"], "decimal", true, true);
  add("dec", ["gte", "gt", "lte", "lt", "eq"], "boolean", false, true);
  add("bint", ["add", "sub", "mul", "div"], "bigint");
  add("bint", ["gte", "gt", "lte", "lt", "eq"], "boolean");
  add("sec", ["sha256Hex", "sha256Base64Hex", "hmacSha256Hex", "rsaPssSign"], "string");
  add("sec", ["timingSafeEqual", "rsaPssVerify"], "boolean");
  add("ver", ["isValid", "gte", "gt", "lte", "lt", "eq"], "boolean");
  add("ver", ["compare"], "int");
  add(
    "str",
    ["trim", "lower", "upper", "join", "replaceAll", "slice", "padStart", "slugify"],
    "string",
  );
  add("str", ["split"], "array");
  add("str", ["startsWith", "endsWith", "includes"], "boolean");
  add("arr", ["len", "sumInt"], "int");
  add("arr", ["includes"], "boolean");
  add("arr", ["slice", "unique", "sortAsc", "concat", "flatten", "range"], "array");
  add("arr", ["first", "last"], "unknown", true);
  add("json", ["stringify"], "string");
  add("json", ["parse"], "json", true);
  add("json", ["keys", "values"], "array");
  // M13: inspecting JSON before validation.
  add("json", ["kind"], "string");
  add("json", ["has"], "boolean");
  add("json", ["get"], "json", true);
  add("json", ["flatten"], "array");
  add("json", ["tryParse"], "json");
  add("math", ["minInt", "maxInt", "clampInt", "absInt", "roundDivInt"], "int");
  // M15 (G6): POSIX path strings and embedded text assets.
  add("path", ["join", "dirname", "basename", "relative", "normalize"], "string");
  add("asset", ["text"], "string");
  // M14 (G4/G5): strings, regular expressions, dictionaries, sets.
  add("str", ["len", "codeAt", "indexOf", "lastIndexOf", "utf8Len"], "int");
  add("str", ["charAt", "repeat", "quoteJson", "normalizeLf"], "string");
  add("str", ["chars"], "array");
  add("str", ["isDigit", "isAlpha", "isSpace"], "boolean");
  add("arr", ["sortBy", "flatMap", "enumerate", "zip"], "array");
  add("arr", ["indexOf"], "int");
  add("arr", ["any", "all"], "boolean");
  add("arr", ["groupBy"], "json");
  add("re", ["test"], "boolean");
  add("re", ["matchAll"], "array");
  add("map", ["get"], "unknown", true);
  add("map", ["has"], "boolean");
  add("map", ["set", "delete", "fromEntries"], "json");
  add("map", ["keys", "values", "entries"], "array");
  add("set", ["has"], "boolean");
  add("set", ["of", "add", "delete", "union", "intersect", "diff"], "array");
  add("time", ["nowIso"], "timestamp");
  return table;
})();

const COMPARISON_OPERATORS = new Set(["===", "!==", "==", "!=", "<", ">", "<=", ">=", "&&", "||"]);

interface ExprEntry {
  info: FieldTypeInfo;
  decimal: boolean;
  /** Unsettled dotted reference (`steps.a.b`), resolved when something consumes it. */
  path?: string[];
  bound?: boolean;
  /** Raw text between the quotes of a string literal. */
  stringLiteral?: string;
  numberLiteral?: "int" | "float";
  /**
   * A float literal or decimal string literal. It makes the expression "involve decimal" only
   * when it is the whole expression (as before S1.0); inside a larger expression it does not.
   */
  literalDecimal?: boolean;
}

const UNKNOWN: FieldTypeInfo = { kind: "unknown", nullable: false };

/**
 * Type inference over the postfix form of an expression (06 S1.0): a single loop with a value
 * stack, no recursion. References are resolved when consumed, so every `input.*`, `steps.*`,
 * `auth.*`, `env.*`, `summary.*` and `error.*` path is checked, including inside template
 * interpolations.
 */
function inferExprType(
  rawExpr: string,
  inputEnv: InputEnv,
  stepEnv: Map<string, StepValueType>,
): InferResult {
  const { parsed } = parseExpr(rawExpr);
  if (!parsed) {
    return { info: UNKNOWN, hasDecimalOperand: false };
  }
  let missingRef: string | undefined;
  let rawArithmetic = false;
  let floatLiteral = false;

  const settle = (entry: ExprEntry): ExprEntry => {
    const path = entry.path;
    if (!path) {
      return entry;
    }
    const root = path[0] ?? "";
    if (!entry.bound && REF_ROOTS.has(root) && path.length >= 2) {
      const last = path[path.length - 1] ?? "";
      const stripped = path.length > 2 && VALUE_MEMBERS.has(last) ? path.slice(0, -1) : path;
      const resolved = resolvePathInfo(stripped.join("."), inputEnv, stepEnv);
      if (!resolved.found) {
        missingRef ??= stripped.join(".");
        return { info: UNKNOWN, decimal: entry.decimal };
      }
      const decimal = entry.decimal || resolved.info.kind === "decimal";
      if (stripped !== path) {
        return { info: last === "length" ? { kind: "int", nullable: false } : UNKNOWN, decimal };
      }
      return { info: resolved.info, decimal };
    }
    const local = !entry.bound ? inputEnv.localVars?.get(root) : undefined;
    if (local) {
      let current = local;
      for (let i = 1; i < path.length; i += 1) {
        const sub = path[i];
        if (!sub || !current.nested) {
          return { info: { kind: "unknown", nullable: current.nullable }, decimal: entry.decimal };
        }
        current = current.nested.get(sub) ?? { kind: "unknown", nullable: true };
      }
      return { info: current, decimal: entry.decimal };
    }
    if (path.length >= 2 && path[path.length - 1] === "length") {
      return { info: { kind: "int", nullable: false }, decimal: entry.decimal };
    }
    return { info: UNKNOWN, decimal: entry.decimal };
  };

  const evaluate = (rpn: RpnNode[]): ExprEntry => {
    const stack: ExprEntry[] = [];
    const pop = (): ExprEntry => settle(stack.pop() ?? { info: UNKNOWN, decimal: false });
    const popRaw = (): ExprEntry => stack.pop() ?? { info: UNKNOWN, decimal: false };
    for (const node of rpn) {
      switch (node.k) {
        case "num":
          if (node.float) {
            floatLiteral = true;
            stack.push({
              info: { kind: "float_literal", nullable: false },
              decimal: false,
              literalDecimal: true,
              numberLiteral: "float",
            });
          } else {
            stack.push({
              info: { kind: "int", nullable: false },
              decimal: false,
              numberLiteral: "int",
            });
          }
          break;
        case "str": {
          const inner = node.text.slice(1, -1);
          if (/^-?\d+\.\d+$/.test(inner)) {
            stack.push({
              info: { kind: "decimal", nullable: false },
              decimal: false,
              literalDecimal: true,
              stringLiteral: inner,
            });
          } else if (/^-?\d+$/.test(inner)) {
            stack.push({
              info: { kind: "string", nullable: false, isNumericStringLiteral: true },
              decimal: false,
              stringLiteral: inner,
            });
          } else {
            stack.push({
              info: { kind: "string", nullable: false },
              decimal: false,
              stringLiteral: inner,
            });
          }
          break;
        }
        case "template":
          stack.push({ info: { kind: "string", nullable: false }, decimal: false });
          break;
        case "ident":
          if (node.name === "true" || node.name === "false") {
            stack.push({ info: { kind: "boolean", nullable: false }, decimal: false });
          } else if (node.name === "null") {
            stack.push({ info: { kind: "null", nullable: true }, decimal: false });
          } else {
            stack.push({ info: UNKNOWN, decimal: false, path: [node.name], bound: node.bound });
          }
          break;
        case "member": {
          const base = popRaw();
          if (base.path) {
            stack.push({ ...base, path: [...base.path, node.name] });
          } else {
            const settled = settle(base);
            const info: FieldTypeInfo =
              node.name === "length" ? { kind: "int", nullable: false } : UNKNOWN;
            stack.push({ info, decimal: settled.decimal });
          }
          break;
        }
        case "index": {
          const index = pop();
          const base = popRaw();
          if (base.path && index.stringLiteral !== undefined) {
            stack.push({ ...base, path: [...base.path, index.stringLiteral] });
          } else {
            const settled = settle(base);
            stack.push({ info: UNKNOWN, decimal: settled.decimal || index.decimal });
          }
          break;
        }
        case "call": {
          const args: ExprEntry[] = [];
          for (let i = 0; i < node.argc; i += 1) {
            args.unshift(pop());
          }
          const callee = popRaw();
          const argDecimal = args.some((a) => a.decimal);
          const path = callee.path;
          const root = path?.[0] ?? "";
          const library =
            path && path.length === 2 && !callee.bound && !REF_ROOTS.has(root)
              ? LIBRARY_RESULTS.get(path.join("."))
              : undefined;
          if (library) {
            stack.push({ info: library.info, decimal: library.decimal || argDecimal });
          } else {
            const settled = settle(callee);
            stack.push({ info: UNKNOWN, decimal: settled.decimal || argDecimal });
          }
          break;
        }
        case "array": {
          let decimal = false;
          for (let i = 0; i < node.count; i += 1) {
            decimal = pop().decimal || decimal;
          }
          stack.push({ info: { kind: "array", nullable: false }, decimal });
          break;
        }
        case "unary": {
          const operand = pop();
          if (node.op === "!") {
            stack.push({ info: { kind: "boolean", nullable: false }, decimal: operand.decimal });
          } else if (operand.numberLiteral) {
            stack.push(operand);
          } else {
            stack.push({ info: UNKNOWN, decimal: operand.decimal });
          }
          break;
        }
        case "binary": {
          const right = pop();
          const left = pop();
          const decimal = left.decimal || right.decimal;
          if (COMPARISON_OPERATORS.has(node.op)) {
            stack.push({ info: { kind: "boolean", nullable: false }, decimal });
          } else if (node.op === "??") {
            const same = left.info.kind === right.info.kind && left.info.kind !== "unknown";
            stack.push({ info: same ? right.info : UNKNOWN, decimal });
          } else {
            rawArithmetic = true;
            stack.push({ info: UNKNOWN, decimal });
          }
          break;
        }
        case "cond": {
          const otherwise = pop();
          const then = pop();
          const test = pop();
          const same = then.info.kind === otherwise.info.kind && then.info.kind !== "unknown";
          stack.push({
            info: same
              ? { ...then.info, nullable: then.info.nullable || otherwise.info.nullable }
              : { kind: "unknown", nullable: true },
            decimal: test.decimal || then.decimal || otherwise.decimal,
          });
          break;
        }
        case "lambda":
          stack.push({ info: UNKNOWN, decimal: pop().decimal });
          break;
        case "group":
          stack.push(pop());
          break;
      }
    }
    return pop();
  };

  const result = evaluate(parsed.rpn);
  for (const sub of parsed.subExprs) {
    evaluate(sub);
  }
  const inferred: InferResult = {
    info: missingRef === undefined ? result.info : UNKNOWN,
    hasDecimalOperand: result.decimal || Boolean(result.literalDecimal),
    rawArithmetic,
    floatLiteral,
  };
  if (missingRef !== undefined) {
    inferred.missingRef = missingRef;
  }
  return inferred;
}

function isTypeCompatible(expected: TypeRef, actual: FieldTypeInfo): boolean {
  if (actual.kind === "unknown") {
    return true;
  }
  if (actual.kind === "null") {
    return Boolean(expected.nullable);
  }
  if (actual.kind === "float_literal") {
    // float literal is caught specifically by MMX-E011 for decimal; incompatible with int/uuid/etc.
    return false;
  }

  switch (expected.type) {
    case "decimal":
      return actual.kind === "decimal";
    case "int":
      return actual.kind === "int";
    case "bigint":
      return actual.kind === "bigint" || Boolean(actual.isNumericStringLiteral);
    case "boolean":
      return actual.kind === "boolean";
    case "uuid":
      return actual.kind === "uuid" || actual.kind === "string";
    case "string":
      return actual.kind === "string" || actual.kind === "uuid" || actual.kind === "enum";
    case "enum":
      return actual.kind === "enum" || actual.kind === "string";
    case "timestamp":
      return actual.kind === "timestamp" || actual.kind === "string";
    case "json":
    case "ref":
    case "map":
      return actual.kind === "json";
    case "json_any":
      return true;
    case "array":
      return actual.kind === "array";
  }
}

function verifyCustomEscapeHatch(
  textFiles: ReadonlyMap<string, string>,
  fileRelPath: string,
  stepId: string,
  moduleName: string,
  fnName: string,
  diagnostics: MmxDiagnostic[],
): void {
  const source = textFiles.get(`custom/${moduleName}.ts`);
  if (source === undefined) {
    diagnostics.push(
      createDiagnostic({
        code: "MMX-E012",
        severity: "ERROR",
        file: fileRelPath,
        node_id: stepId,
        message: `Escape hatch module 'custom/${moduleName}.ts' does not exist.`,
        expected: `custom/${moduleName}.ts exporting ${fnName}`,
        actual: "missing file",
      }),
    );
    return;
  }
  const fnPattern = new RegExp(
    `export\\s+(?:async\\s+)?function\\s+${fnName}\\b|export\\s+(?:const|let)\\s+${fnName}\\b|export\\s*\\{[^}]*\\b${fnName}\\b[^}]*\\}`,
  );
  if (!fnPattern.test(source)) {
    diagnostics.push(
      createDiagnostic({
        code: "MMX-E012",
        severity: "ERROR",
        file: fileRelPath,
        node_id: stepId,
        message: `Exported function '${fnName}' not found in 'custom/${moduleName}.ts'.`,
        expected: `export function ${fnName}`,
        actual: "missing export",
      }),
    );
  }
}

function checkExprField(
  fileRelPath: string,
  stepId: string,
  expr: string,
  inputEnv: InputEnv,
  stepEnv: Map<string, StepValueType>,
  diagnostics: MmxDiagnostic[],
  targetType?: TypeRef,
): InferResult {
  const guard = validateExpr(expr);
  if (!guard.ok) {
    diagnostics.push(
      createDiagnostic({
        code: "MMX-E007",
        severity: "ERROR",
        file: fileRelPath,
        node_id: stepId,
        message: guard.reason ?? "Forbidden expression syntax",
        actual: expr,
      }),
    );
    return { info: { kind: "unknown", nullable: false }, hasDecimalOperand: false };
  }

  const inferred = inferExprType(expr, inputEnv, stepEnv);
  if (inferred.missingRef) {
    diagnostics.push(
      createDiagnostic({
        code: "MMX-E004",
        severity: "ERROR",
        file: fileRelPath,
        node_id: stepId,
        message: `Unresolved reference '${inferred.missingRef}' in expression '${expr}'.`,
        actual: inferred.missingRef,
      }),
    );
    return inferred;
  }

  const involvesDecimal = inferred.hasDecimalOperand || targetType?.type === "decimal";
  if (
    involvesDecimal &&
    (inferred.rawArithmetic || (targetType?.type === "decimal" && inferred.floatLiteral))
  ) {
    diagnostics.push(
      createDiagnostic({
        code: "MMX-E011",
        severity: "ERROR",
        file: fileRelPath,
        node_id: stepId,
        message: `Floating-point arithmetic or literal is forbidden on decimal fields in '${expr}'. Use dec.add/sub/mul/div/gte/gt helpers.`,
        actual: expr,
      }),
    );
    return inferred;
  }

  if (targetType && !isTypeCompatible(targetType, inferred.info)) {
    diagnostics.push(
      createDiagnostic({
        code: "MMX-E004",
        severity: "ERROR",
        file: fileRelPath,
        node_id: stepId,
        message: `Type mismatch: expected '${targetType.type}', got '${inferred.info.kind}' from '${expr}'.`,
        expected: targetType.type,
        actual: inferred.info.kind,
      }),
    );
  }

  return inferred;
}

function checkModelEnvDeclarations(
  file: LoadedMmxFile,
  model: ModelDocument,
  diagnostics: MmxDiagnostic[],
): void {
  const declaredEnv = new Set((model.env ?? []).map((e) => e.name));

  for (const cap of model.capabilities ?? []) {
    if (!declaredEnv.has(cap.url.$env)) {
      diagnostics.push(
        createDiagnostic({
          code: "MMX-E006",
          severity: "ERROR",
          file: file.relPath,
          node_id: cap.id,
          message: `Undeclared environment variable '${cap.url.$env}' referenced in capability '${cap.id}.url'.`,
          expected: [...declaredEnv],
          actual: cap.url.$env,
        }),
      );
    }
    if (cap.api_key && !declaredEnv.has(cap.api_key.$env)) {
      diagnostics.push(
        createDiagnostic({
          code: "MMX-E006",
          severity: "ERROR",
          file: file.relPath,
          node_id: cap.id,
          message: `Undeclared environment variable '${cap.api_key.$env}' referenced in capability '${cap.id}.api_key'.`,
          expected: [...declaredEnv],
          actual: cap.api_key.$env,
        }),
      );
    }
    if (cap.secret && !declaredEnv.has(cap.secret.$env)) {
      diagnostics.push(
        createDiagnostic({
          code: "MMX-E006",
          severity: "ERROR",
          file: file.relPath,
          node_id: cap.id,
          message: `Undeclared environment variable '${cap.secret.$env}' referenced in capability '${cap.id}.secret'.`,
          expected: [...declaredEnv],
          actual: cap.secret.$env,
        }),
      );
    }
  }
}

/** `map`/`reduce` take their body from exactly one of `expr` and `fn` (M12); `args` only with `fn`. */
function checkIterationBody(
  fileRelPath: string,
  step: {
    id: string;
    op: "map" | "reduce";
    expr?: string | undefined;
    fn?: string | undefined;
    args?: Record<string, string> | undefined;
  },
  diagnostics: MmxDiagnostic[],
): boolean {
  const hasExpr = step.expr !== undefined;
  const hasFn = step.fn !== undefined;
  if (hasExpr === hasFn || (step.args !== undefined && !hasFn)) {
    diagnostics.push(
      createDiagnostic({
        code: "MMX-E001",
        severity: "ERROR",
        file: fileRelPath,
        node_id: step.id,
        message:
          hasExpr === hasFn
            ? `'${step.op}' step '${step.id}' needs exactly one of 'expr' or 'fn'.`
            : `'${step.op}' step '${step.id}' has 'args' but no 'fn'.`,
        expected: "expr | fn (+ args)",
        actual:
          hasExpr && hasFn ? "expr and fn" : hasFn ? "fn" : hasExpr ? "expr + args" : "neither",
      }),
    );
    return false;
  }
  return true;
}

function pushTypeMismatch(
  fileRelPath: string,
  stepId: string,
  expected: TypeRef,
  actual: FieldTypeInfo,
  source: string,
  diagnostics: MmxDiagnostic[],
): void {
  diagnostics.push(
    createDiagnostic({
      code: "MMX-E004",
      severity: "ERROR",
      file: fileRelPath,
      node_id: stepId,
      message: `Type mismatch: expected '${expected.type}', got '${actual.kind}' from ${source}.`,
      expected: expected.type,
      actual: actual.kind,
    }),
  );
}

/**
 * M16 (G10): true when an argument's static type proves what the callee's Zod check would: a
 * plain string / int / boolean (or an array of them) with no min / max / pattern / default, of
 * the same kind, and not null unless the parameter is nullable. Anything else stays validated.
 */
function isStaticallyConfirmed(param: TypeRef, arg: FieldTypeInfo): boolean {
  const plain = (t: TypeRef): boolean =>
    (t.type === "string" || t.type === "int" || t.type === "boolean") &&
    !("min" in t && t.min !== undefined) &&
    !("max" in t && t.max !== undefined) &&
    !("pattern" in t && t.pattern !== undefined) &&
    !("default" in t && t.default !== undefined);
  const nullOk = (t: TypeRef, info: FieldTypeInfo): boolean =>
    !info.nullable || ("nullable" in t && t.nullable === true);
  if (!nullOk(param, arg)) {
    return false;
  }
  if (param.type === "array") {
    const items = param.items;
    const itemInfo = arg.itemInfo;
    return (
      arg.kind === "array" &&
      param.min === undefined &&
      param.max === undefined &&
      itemInfo !== undefined &&
      plain(items) &&
      itemInfo.kind === items.type &&
      nullOk(items, itemInfo)
    );
  }
  return plain(param) && arg.kind === param.type;
}

/** Checks the arguments of a call to `fnId` (a `call` step or an `fn`-bodied `map`/`reduce`). */
function checkFnCallArgs(
  fileRelPath: string,
  stepId: string,
  fnId: string,
  args: Record<string, string>,
  symbols: LinkedSymbols,
  inputEnv: InputEnv,
  stepEnv: Map<string, StepValueType>,
  diagnostics: MmxDiagnostic[],
): FieldTypeInfo | null {
  const targetFn = symbols.fns.get(fnId);
  if (!targetFn) {
    diagnostics.push(
      createDiagnostic({
        code: "MMX-E003",
        severity: "ERROR",
        file: fileRelPath,
        node_id: stepId,
        message: `Function '${fnId}' is not defined in project.`,
        expected: [...symbols.fns.keys()],
        actual: fnId,
      }),
    );
    return null;
  }
  const trusted: string[] = [];
  for (const [paramName, paramType] of Object.entries(targetFn.input)) {
    const argExpr = args[paramName];
    if (argExpr === undefined) {
      if (!paramType.nullable) {
        diagnostics.push(
          createDiagnostic({
            code: "MMX-E004",
            severity: "ERROR",
            file: fileRelPath,
            node_id: stepId,
            message: `Call step '${stepId}' is missing required argument '${paramName}' for fn '${fnId}'.`,
            expected: Object.keys(targetFn.input),
            actual: Object.keys(args),
          }),
        );
      }
    } else {
      const arg = checkExprField(
        fileRelPath,
        stepId,
        argExpr,
        inputEnv,
        stepEnv,
        diagnostics,
        paramType,
      );
      if (isStaticallyConfirmed(paramType, arg.info)) {
        trusted.push(paramName);
      }
    }
  }
  if (symbols.trustedCallArgs && trusted.length > 0) {
    symbols.trustedCallArgs.set(`${fileRelPath}#${stepId}`, trusted.sort(compareCodePoints));
  }
  for (const [argName, argExpr] of Object.entries(args)) {
    if (!(argName in targetFn.input)) {
      diagnostics.push(
        createDiagnostic({
          code: "MMX-E004",
          severity: "ERROR",
          file: fileRelPath,
          node_id: stepId,
          message: `Unknown argument '${argName}' passed to fn '${fnId}' in step '${stepId}'.`,
          expected: Object.keys(targetFn.input),
          actual: argName,
        }),
      );
      checkExprField(fileRelPath, stepId, argExpr, inputEnv, stepEnv, diagnostics);
    }
  }
  return typeRefToFieldInfo(targetFn.output);
}

function verifyLeafStep(
  textFiles: ReadonlyMap<string, string>,
  fileRelPath: string,
  step: LeafStep,
  inTransaction: boolean,
  symbols: LinkedSymbols,
  inputEnv: InputEnv,
  stepEnv: Map<string, StepValueType>,
  endpointOutputs: EndpointDocument["output"] | undefined,
  diagnostics: MmxDiagnostic[],
): StepValueType | null {
  if ("when" in step && step.when !== undefined) {
    checkExprField(fileRelPath, step.id, step.when, inputEnv, stepEnv, diagnostics);
  }
  switch (step.op) {
    case "guard": {
      if (!symbols.errors.has(step.error)) {
        diagnostics.push(
          createDiagnostic({
            code: "MMX-E003",
            severity: "ERROR",
            file: fileRelPath,
            node_id: step.id,
            message: `Error code '${step.error}' is not defined in linked models.`,
            expected: [...symbols.errors.keys()],
            actual: step.error,
          }),
        );
      }
      checkExprField(fileRelPath, step.id, step.condition, inputEnv, stepEnv, diagnostics);
      return { tag: "scalar", info: { kind: "boolean", nullable: false } };
    }

    case "db_get":
    case "db_query":
    case "db_insert":
    case "db_update":
    case "db_delete": {
      const cap = symbols.capabilities.get(step.capability);
      if (!cap) {
        diagnostics.push(
          createDiagnostic({
            code: "MMX-E003",
            severity: "ERROR",
            file: fileRelPath,
            node_id: step.id,
            message: `Capability '${step.capability}' is not defined in linked models.`,
            expected: [...symbols.capabilities.keys()],
            actual: step.capability,
          }),
        );
      }
      const table = symbols.tables.get(step.table);
      if (!table) {
        diagnostics.push(
          createDiagnostic({
            code: "MMX-E003",
            severity: "ERROR",
            file: fileRelPath,
            node_id: step.id,
            message: `Table '${step.table}' is not defined in linked models.`,
            expected: [...symbols.tables.keys()],
            actual: step.table,
          }),
        );
        return null;
      }

      if (step.op === "db_get") {
        if (step.lock === "for_update" && !inTransaction) {
          diagnostics.push(
            createDiagnostic({
              code: "MMX-E010",
              severity: "ERROR",
              file: fileRelPath,
              node_id: step.id,
              message: `Row lock 'for_update' on step '${step.id}' cannot be used outside a transaction block.`,
            }),
          );
        }
        if (step.not_found_error && !symbols.errors.has(step.not_found_error)) {
          diagnostics.push(
            createDiagnostic({
              code: "MMX-E003",
              severity: "ERROR",
              file: fileRelPath,
              node_id: step.id,
              message: `Error code '${step.not_found_error}' is not defined in linked models.`,
              expected: [...symbols.errors.keys()],
              actual: step.not_found_error,
            }),
          );
        }
        for (const [col, expr] of Object.entries(step.where)) {
          const colDef = table.columns[col];
          if (!colDef) {
            diagnostics.push(
              createDiagnostic({
                code: "MMX-E003",
                severity: "ERROR",
                file: fileRelPath,
                node_id: step.id,
                message: `Column '${col}' does not exist on table '${table.id}'.`,
                expected: Object.keys(table.columns),
                actual: col,
              }),
            );
          } else {
            checkExprField(fileRelPath, step.id, expr, inputEnv, stepEnv, diagnostics, colDef);
          }
        }
      } else if (step.op === "db_query") {
        for (const [col, filterVal] of Object.entries(step.where ?? {})) {
          const colDef = table.columns[col];
          if (!colDef) {
            diagnostics.push(
              createDiagnostic({
                code: "MMX-E003",
                severity: "ERROR",
                file: fileRelPath,
                node_id: step.id,
                message: `Column '${col}' does not exist on table '${table.id}'.`,
                expected: Object.keys(table.columns),
                actual: col,
              }),
            );
          } else if (typeof filterVal === "string") {
            checkExprField(fileRelPath, step.id, filterVal, inputEnv, stepEnv, diagnostics, colDef);
          } else {
            for (const expr of [
              filterVal.eq,
              filterVal.neq,
              filterVal.gt,
              filterVal.gte,
              filterVal.lt,
              filterVal.lte,
              filterVal.is_null_unless,
            ]) {
              if (expr !== undefined) {
                checkExprField(fileRelPath, step.id, expr, inputEnv, stepEnv, diagnostics);
              }
            }
          }
        }
        if (step.order_by && !table.columns[step.order_by.column]) {
          diagnostics.push(
            createDiagnostic({
              code: "MMX-E003",
              severity: "ERROR",
              file: fileRelPath,
              node_id: step.id,
              message: `Column '${step.order_by.column}' does not exist on table '${table.id}'.`,
              expected: Object.keys(table.columns),
              actual: step.order_by.column,
            }),
          );
        }
        if (typeof step.limit === "string") {
          checkExprField(fileRelPath, step.id, step.limit, inputEnv, stepEnv, diagnostics);
        }
        if (step.cursor) {
          const colDef = table.columns[step.cursor.column];
          if (!colDef) {
            diagnostics.push(
              createDiagnostic({
                code: "MMX-E003",
                severity: "ERROR",
                file: fileRelPath,
                node_id: step.id,
                message: `Cursor column '${step.cursor.column}' does not exist on table '${table.id}'.`,
                expected: Object.keys(table.columns),
                actual: step.cursor.column,
              }),
            );
          } else {
            checkExprField(
              fileRelPath,
              step.id,
              step.cursor.value,
              inputEnv,
              stepEnv,
              diagnostics,
              colDef,
            );
          }
        }
        return { tag: "scalar", info: { kind: "array", nullable: false } };
      } else if (step.op === "db_insert") {
        for (const [col, expr] of Object.entries(step.values)) {
          const colDef = table.columns[col];
          if (!colDef) {
            diagnostics.push(
              createDiagnostic({
                code: "MMX-E003",
                severity: "ERROR",
                file: fileRelPath,
                node_id: step.id,
                message: `Column '${col}' does not exist on table '${table.id}'.`,
                expected: Object.keys(table.columns),
                actual: col,
              }),
            );
          } else {
            checkExprField(fileRelPath, step.id, expr, inputEnv, stepEnv, diagnostics, colDef);
          }
        }
      } else if (step.op === "db_delete") {
        if (step.not_found_error && !symbols.errors.has(step.not_found_error)) {
          diagnostics.push(
            createDiagnostic({
              code: "MMX-E003",
              severity: "ERROR",
              file: fileRelPath,
              node_id: step.id,
              message: `Error code '${step.not_found_error}' is not defined in linked models.`,
              expected: [...symbols.errors.keys()],
              actual: step.not_found_error,
            }),
          );
        }
        for (const [col, expr] of Object.entries(step.where)) {
          const colDef = table.columns[col];
          if (!colDef) {
            diagnostics.push(
              createDiagnostic({
                code: "MMX-E003",
                severity: "ERROR",
                file: fileRelPath,
                node_id: step.id,
                message: `Column '${col}' does not exist on table '${table.id}'.`,
                expected: Object.keys(table.columns),
                actual: col,
              }),
            );
          } else {
            checkExprField(fileRelPath, step.id, expr, inputEnv, stepEnv, diagnostics, colDef);
          }
        }
        const delFields = new Map<string, FieldTypeInfo>();
        delFields.set("deleted_count", { kind: "int", nullable: false });
        return { tag: "record", fields: delFields };
      } else if (step.op === "db_update") {
        if (step.conflict_error && !symbols.errors.has(step.conflict_error)) {
          diagnostics.push(
            createDiagnostic({
              code: "MMX-E003",
              severity: "ERROR",
              file: fileRelPath,
              node_id: step.id,
              message: `Error code '${step.conflict_error}' is not defined in linked models.`,
              expected: [...symbols.errors.keys()],
              actual: step.conflict_error,
            }),
          );
        }
        for (const [col, expr] of Object.entries(step.where)) {
          const colDef = table.columns[col];
          if (!colDef) {
            diagnostics.push(
              createDiagnostic({
                code: "MMX-E003",
                severity: "ERROR",
                file: fileRelPath,
                node_id: step.id,
                message: `Column '${col}' does not exist on table '${table.id}'.`,
                expected: Object.keys(table.columns),
                actual: col,
              }),
            );
          } else {
            checkExprField(fileRelPath, step.id, expr, inputEnv, stepEnv, diagnostics, colDef);
          }
        }
        for (const [col, expr] of Object.entries(step.set)) {
          const colDef = table.columns[col];
          if (!colDef) {
            diagnostics.push(
              createDiagnostic({
                code: "MMX-E003",
                severity: "ERROR",
                file: fileRelPath,
                node_id: step.id,
                message: `Column '${col}' does not exist on table '${table.id}'.`,
                expected: Object.keys(table.columns),
                actual: col,
              }),
            );
          } else {
            checkExprField(fileRelPath, step.id, expr, inputEnv, stepEnv, diagnostics, colDef);
          }
        }
      }

      const fields = new Map<string, FieldTypeInfo>();
      for (const [colName, colType] of Object.entries(table.columns)) {
        fields.set(colName, typeRefToFieldInfo(colType));
      }
      return { tag: "record", fields };
    }

    case "http_call": {
      if (inTransaction) {
        diagnostics.push(
          createDiagnostic({
            code: "MMX-E009",
            severity: "ERROR",
            file: fileRelPath,
            node_id: step.id,
            message: `External http_call '${step.id}' cannot be placed inside a database transaction block.`,
          }),
        );
      }
      const cap = symbols.capabilities.get(step.capability);
      if (!cap) {
        diagnostics.push(
          createDiagnostic({
            code: "MMX-E003",
            severity: "ERROR",
            file: fileRelPath,
            node_id: step.id,
            message: `Capability '${step.capability}' is not defined in linked models.`,
            expected: [...symbols.capabilities.keys()],
            actual: step.capability,
          }),
        );
      }
      for (const interpExpr of extractTemplateInterpolations(step.path)) {
        checkExprField(fileRelPath, step.id, interpExpr, inputEnv, stepEnv, diagnostics);
      }
      for (const expr of Object.values(step.query ?? {})) {
        checkExprField(fileRelPath, step.id, expr, inputEnv, stepEnv, diagnostics);
      }
      for (const expr of Object.values(step.body ?? {})) {
        checkExprField(fileRelPath, step.id, expr, inputEnv, stepEnv, diagnostics);
      }
      for (const hdr of Object.values(step.headers ?? {})) {
        if (typeof hdr === "object" && "$env" in hdr) {
          if (!symbols.envVars.has(hdr.$env)) {
            diagnostics.push(
              createDiagnostic({
                code: "MMX-E006",
                severity: "ERROR",
                file: fileRelPath,
                node_id: step.id,
                message: `Undeclared environment variable '${hdr.$env}' in http_call '${step.id}'.`,
                expected: [...symbols.envVars.keys()],
                actual: hdr.$env,
              }),
            );
          }
        } else if (typeof hdr === "string") {
          for (const interpExpr of extractTemplateInterpolations(hdr)) {
            checkExprField(fileRelPath, step.id, interpExpr, inputEnv, stepEnv, diagnostics);
          }
        }
      }

      const fields = objectMapToFields(step.response_schema);
      if (step.fallback) {
        for (const [fk, fv] of Object.entries(step.fallback)) {
          const existing = fields.get(fk);
          if (existing && fv === null) {
            fields.set(fk, { ...existing, nullable: true });
          }
        }
      }
      return { tag: "record", fields };
    }

    case "let": {
      const res = checkExprField(
        fileRelPath,
        step.id,
        step.value,
        inputEnv,
        stepEnv,
        diagnostics,
        step.type,
      );
      if (step.type) {
        return { tag: "scalar", info: typeRefToFieldInfo(step.type) };
      }
      return { tag: "scalar", info: res.info };
    }

    case "map": {
      const itemsRes = checkExprField(
        fileRelPath,
        step.id,
        step.items,
        inputEnv,
        stepEnv,
        diagnostics,
      );
      const itemVar = step.item_var ?? "item";
      const localVars = new Map<string, FieldTypeInfo>(inputEnv.localVars);
      localVars.set(itemVar, itemsRes.info.itemInfo ?? { kind: "unknown", nullable: true });
      localVars.set("index", { kind: "int", nullable: false });
      const scopedEnv: InputEnv = { ...inputEnv, localVars };
      if (step.filter !== undefined) {
        checkExprField(fileRelPath, step.id, step.filter, scopedEnv, stepEnv, diagnostics);
      }
      let elemInfo: FieldTypeInfo = { kind: "unknown", nullable: true };
      if (checkIterationBody(fileRelPath, step, diagnostics)) {
        if (step.fn !== undefined) {
          const out = checkFnCallArgs(
            fileRelPath,
            step.id,
            step.fn,
            step.args ?? {},
            symbols,
            scopedEnv,
            stepEnv,
            diagnostics,
          );
          if (out) {
            elemInfo = out;
            if (step.returns && !isTypeCompatible(step.returns, out)) {
              pushTypeMismatch(
                fileRelPath,
                step.id,
                step.returns,
                out,
                `fn '${step.fn}'`,
                diagnostics,
              );
            }
          }
        } else if (step.expr !== undefined) {
          elemInfo = checkExprField(
            fileRelPath,
            step.id,
            step.expr,
            scopedEnv,
            stepEnv,
            diagnostics,
            step.returns,
          ).info;
        }
      }
      return {
        tag: "scalar",
        info: {
          kind: "array",
          nullable: false,
          itemInfo: step.returns ? typeRefToFieldInfo(step.returns) : elemInfo,
        },
      };
    }

    case "reduce": {
      const itemsRes = checkExprField(
        fileRelPath,
        step.id,
        step.items,
        inputEnv,
        stepEnv,
        diagnostics,
      );
      checkExprField(
        fileRelPath,
        step.id,
        step.initial,
        inputEnv,
        stepEnv,
        diagnostics,
        step.returns,
      );
      const accVar = step.acc_var ?? "acc";
      const itemVar = step.item_var ?? "item";
      const accInfo = typeRefToFieldInfo(step.returns);
      const localVars = new Map<string, FieldTypeInfo>(inputEnv.localVars);
      localVars.set(accVar, accInfo);
      localVars.set(itemVar, itemsRes.info.itemInfo ?? { kind: "unknown", nullable: true });
      localVars.set("index", { kind: "int", nullable: false });
      const scopedEnv: InputEnv = { ...inputEnv, localVars };
      if (checkIterationBody(fileRelPath, step, diagnostics)) {
        if (step.fn !== undefined) {
          const out = checkFnCallArgs(
            fileRelPath,
            step.id,
            step.fn,
            step.args ?? {},
            symbols,
            scopedEnv,
            stepEnv,
            diagnostics,
          );
          if (out && !isTypeCompatible(step.returns, out)) {
            pushTypeMismatch(
              fileRelPath,
              step.id,
              step.returns,
              out,
              `fn '${step.fn}'`,
              diagnostics,
            );
          }
        } else if (step.expr !== undefined) {
          checkExprField(
            fileRelPath,
            step.id,
            step.expr,
            scopedEnv,
            stepEnv,
            diagnostics,
            step.returns,
          );
        }
      }
      if (step.stop_when !== undefined) {
        checkExprField(fileRelPath, step.id, step.stop_when, scopedEnv, stepEnv, diagnostics, {
          type: "boolean",
        });
      }
      return { tag: "scalar", info: accInfo };
    }

    case "select": {
      let resultInfo: FieldTypeInfo | undefined;
      let sameKind = true;
      const values = [...step.cases.map((c) => c.value), step.default];
      for (const selectCase of step.cases) {
        checkExprField(fileRelPath, step.id, selectCase.condition, inputEnv, stepEnv, diagnostics);
      }
      for (const valueExpr of values) {
        const info = checkExprField(
          fileRelPath,
          step.id,
          valueExpr,
          inputEnv,
          stepEnv,
          diagnostics,
        ).info;
        if (resultInfo === undefined) {
          resultInfo = info;
        } else if (resultInfo.kind !== info.kind || info.kind === "unknown") {
          sameKind = false;
        }
      }
      return {
        tag: "scalar",
        info: sameKind && resultInfo ? resultInfo : { kind: "unknown", nullable: true },
      };
    }

    case "call": {
      const out = checkFnCallArgs(
        fileRelPath,
        step.id,
        step.fn,
        step.args,
        symbols,
        inputEnv,
        stepEnv,
        diagnostics,
      );
      return out ? { tag: "scalar", info: out } : null;
    }

    case "fs_read":
    case "fs_write":
    case "fs_list":
    case "fs_exists":
    case "fs_delete": {
      const cap = symbols.capabilities.get(step.capability);
      if (!cap) {
        diagnostics.push(
          createDiagnostic({
            code: "MMX-E003",
            severity: "ERROR",
            file: fileRelPath,
            node_id: step.id,
            message: `Capability '${step.capability}' is not defined in linked models.`,
            expected: [...symbols.capabilities.keys()],
            actual: step.capability,
          }),
        );
      } else if (cap.type !== "fs") {
        diagnostics.push(
          createDiagnostic({
            code: "MMX-E003",
            severity: "ERROR",
            file: fileRelPath,
            node_id: step.id,
            message: `Step '${step.id}' (${step.op}) requires capability of type 'fs', got '${cap.type}'.`,
            expected: "fs",
            actual: cap.type,
          }),
        );
      }
      if (step.op === "fs_read") {
        checkExprField(fileRelPath, step.id, step.path, inputEnv, stepEnv, diagnostics);
        if (step.not_found_error && !symbols.errors.has(step.not_found_error)) {
          diagnostics.push(
            createDiagnostic({
              code: "MMX-E003",
              severity: "ERROR",
              file: fileRelPath,
              node_id: step.id,
              message: `Error code '${step.not_found_error}' is not defined in linked models.`,
              expected: [...symbols.errors.keys()],
              actual: step.not_found_error,
            }),
          );
        }
        const fields = new Map<string, FieldTypeInfo>();
        fields.set("path", { kind: "string", nullable: false });
        fields.set("content", { kind: "string", nullable: false });
        fields.set("size_bytes", { kind: "int", nullable: false });
        fields.set("sha256", { kind: "string", nullable: false });
        return { tag: "record", fields };
      }
      if (step.op === "fs_exists") {
        checkExprField(fileRelPath, step.id, step.path, inputEnv, stepEnv, diagnostics);
        return { tag: "scalar", info: { kind: "boolean", nullable: false } };
      }
      if (step.op === "fs_delete") {
        checkExprField(fileRelPath, step.id, step.path, inputEnv, stepEnv, diagnostics);
        if (step.not_found_error && !symbols.errors.has(step.not_found_error)) {
          diagnostics.push(
            createDiagnostic({
              code: "MMX-E003",
              severity: "ERROR",
              file: fileRelPath,
              node_id: step.id,
              message: `Error code '${step.not_found_error}' is not defined in linked models.`,
              expected: [...symbols.errors.keys()],
              actual: step.not_found_error,
            }),
          );
        }
        const fields = new Map<string, FieldTypeInfo>();
        fields.set("path", { kind: "string", nullable: false });
        fields.set("deleted", { kind: "boolean", nullable: false });
        return { tag: "record", fields };
      }
      if (step.op === "fs_write") {
        checkExprField(fileRelPath, step.id, step.path, inputEnv, stepEnv, diagnostics);
        checkExprField(fileRelPath, step.id, step.content, inputEnv, stepEnv, diagnostics);
        const fields = new Map<string, FieldTypeInfo>();
        fields.set("path", { kind: "string", nullable: false });
        fields.set("size_bytes", { kind: "int", nullable: false });
        fields.set("sha256", { kind: "string", nullable: false });
        return { tag: "record", fields };
      }
      if (step.path !== undefined) {
        checkExprField(fileRelPath, step.id, step.path, inputEnv, stepEnv, diagnostics);
      }
      return {
        tag: "scalar",
        info: { kind: "array", nullable: false, itemInfo: { kind: "string", nullable: false } },
      };
    }

    case "custom_call": {
      verifyCustomEscapeHatch(textFiles, fileRelPath, step.id, step.module, step.fn, diagnostics);
      for (const expr of Object.values(step.args)) {
        checkExprField(fileRelPath, step.id, expr, inputEnv, stepEnv, diagnostics);
      }
      if (typeof step.returns === "string") {
        return { tag: "scalar", info: { kind: step.returns, nullable: false } };
      }
      return { tag: "scalar", info: typeRefToFieldInfo(step.returns) };
    }

    case "return": {
      const mode = inputEnv.returnMode ?? "endpoint";
      if (mode === "endpoint" && step.status === undefined) {
        diagnostics.push(
          createDiagnostic({
            code: "MMX-E001",
            severity: "ERROR",
            file: fileRelPath,
            node_id: step.id,
            message: `Return step '${step.id}' in endpoint must specify 'status'.`,
          }),
        );
        return null;
      }
      if (
        step.value === undefined &&
        step.body === undefined &&
        step.raw_body === undefined &&
        step.body_base64 === undefined
      ) {
        diagnostics.push(
          createDiagnostic({
            code: "MMX-E001",
            severity: "ERROR",
            file: fileRelPath,
            node_id: step.id,
            message: `Return step '${step.id}' must specify 'value', 'body', 'raw_body', or 'body_base64'.`,
          }),
        );
        return null;
      }
      if (step.value !== undefined) {
        checkExprField(
          fileRelPath,
          step.id,
          step.value,
          inputEnv,
          stepEnv,
          diagnostics,
          inputEnv.fnOutput,
        );
      }
      if (typeof step.exit_code === "string") {
        checkExprField(fileRelPath, step.id, step.exit_code, inputEnv, stepEnv, diagnostics);
      }
      if (step.body) {
        const expectedOutput =
          step.status !== undefined
            ? endpointOutputs?.[String(step.status)]
            : inputEnv.fnOutput?.type === "json"
              ? inputEnv.fnOutput.schema
              : undefined;
        for (const [fieldName, expr] of Object.entries(step.body)) {
          const expectedType = expectedOutput?.[fieldName];
          checkExprField(fileRelPath, step.id, expr, inputEnv, stepEnv, diagnostics, expectedType);
        }
        if (expectedOutput) {
          for (const expectedKey of Object.keys(expectedOutput)) {
            if (!(expectedKey in step.body)) {
              diagnostics.push(
                createDiagnostic({
                  code: "MMX-E004",
                  severity: "ERROR",
                  file: fileRelPath,
                  node_id: step.id,
                  message: `Return step '${step.id}' is missing declared output field '${expectedKey}'.`,
                  expected: Object.keys(expectedOutput),
                  actual: Object.keys(step.body),
                }),
              );
            }
          }
        }
      }
      if (step.raw_body !== undefined) {
        checkExprField(fileRelPath, step.id, step.raw_body, inputEnv, stepEnv, diagnostics);
      }
      if (step.body_base64 !== undefined) {
        checkExprField(fileRelPath, step.id, step.body_base64, inputEnv, stepEnv, diagnostics);
      }
      for (const expr of Object.values(step.headers ?? {})) {
        checkExprField(fileRelPath, step.id, expr, inputEnv, stepEnv, diagnostics);
      }
      return null;
    }
  }
}

/**
 * S1.R R7: warns when a step reads `steps.<id>` of an earlier step that has a `when` condition
 * (the step may be skipped, so reading its result fails at run time). A reader with the identical
 * `when` text is exempt. Work-list style, no recursion; ids are reported in code point order.
 */
function warnSkippedStepReads(
  fileRelPath: string,
  steps: TopLevelStep[],
  diagnostics: MmxDiagnostic[],
): void {
  const leaves: LeafStep[] = [];
  for (const step of steps) {
    if (step.op === "transaction") {
      leaves.push(...step.steps);
    } else if (step.op === "parallel") {
      leaves.push(...Object.values(step.branches));
    } else {
      leaves.push(step);
    }
  }
  const whenById = new Map<string, string>();
  for (const leaf of leaves) {
    const reads = new Set<string>();
    const work: unknown[] = [];
    for (const [key, value] of Object.entries(leaf)) {
      if (key !== "id" && key !== "op") {
        work.push(value);
      }
    }
    while (work.length > 0) {
      const value = work.pop();
      if (typeof value === "string") {
        const guard = validateExpr(value);
        if (guard.ok) {
          for (const id of guard.referencedSteps) {
            reads.add(id);
          }
        }
      } else if (Array.isArray(value)) {
        work.push(...value);
      } else if (typeof value === "object" && value !== null) {
        work.push(...Object.values(value));
      }
    }
    const ownWhen = "when" in leaf ? leaf.when : undefined;
    const ids = [...reads].sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));
    for (const id of ids) {
      const skippedWhen = whenById.get(id);
      if (skippedWhen === undefined || id === leaf.id || skippedWhen === ownWhen) {
        continue;
      }
      diagnostics.push(
        createDiagnostic({
          code: "MMX-E004",
          severity: "WARN",
          file: fileRelPath,
          node_id: leaf.id,
          message: `Step '${leaf.id}' reads 'steps.${id}', but step '${id}' has a 'when' condition and may be skipped; its result is then missing.`,
        }),
      );
    }
    if (ownWhen !== undefined) {
      whenById.set(leaf.id, ownWhen);
    }
  }
}

function verifyStepList(
  textFiles: ReadonlyMap<string, string>,
  fileRelPath: string,
  steps: TopLevelStep[],
  symbols: LinkedSymbols,
  inputEnv: InputEnv,
  endpointOutputs: EndpointDocument["output"] | undefined,
  diagnostics: MmxDiagnostic[],
): void {
  const stepEnv = new Map<string, StepValueType>();
  warnSkippedStepReads(fileRelPath, steps, diagnostics);

  for (const step of steps) {
    if (step.op === "transaction") {
      const cap = symbols.capabilities.get(step.capability);
      if (!cap) {
        diagnostics.push(
          createDiagnostic({
            code: "MMX-E003",
            severity: "ERROR",
            file: fileRelPath,
            node_id: step.id,
            message: `Transaction capability '${step.capability}' is not defined in linked models.`,
            expected: [...symbols.capabilities.keys()],
            actual: step.capability,
          }),
        );
      }

      const locksByTable = new Map<string, string[]>();
      for (const inner of step.steps) {
        if (inner.op === "db_get" && inner.lock === "for_update") {
          const list = locksByTable.get(inner.table) ?? [];
          list.push(inner.id);
          locksByTable.set(inner.table, list);
        }
        const produced = verifyLeafStep(
          textFiles,
          fileRelPath,
          inner,
          true,
          symbols,
          inputEnv,
          stepEnv,
          endpointOutputs,
          diagnostics,
        );
        if (produced) {
          stepEnv.set(inner.id, produced);
        }
      }

      for (const [tableName, stepIds] of locksByTable.entries()) {
        if (stepIds.length >= 2) {
          diagnostics.push(
            createDiagnostic({
              code: "MMX-E014",
              severity: "WARN",
              file: fileRelPath,
              node_id: step.id,
              message: `Multiple 'for_update' row locks on table '${tableName}' (${stepIds.join(", ")}) inside transaction '${step.id}'. Transpiler will apply canonical PK lock ordering to avoid deadlocks.`,
            }),
          );
        }
      }
      continue;
    }

    if (step.op === "parallel") {
      const branchesMap = new Map<
        string,
        { data: FieldTypeInfo; fields: Map<string, FieldTypeInfo> }
      >();
      for (const [branchKey, branchStep] of Object.entries(step.branches)) {
        const produced = verifyLeafStep(
          textFiles,
          fileRelPath,
          branchStep,
          false,
          symbols,
          inputEnv,
          stepEnv,
          endpointOutputs,
          diagnostics,
        );
        if (produced?.tag === "record") {
          branchesMap.set(branchKey, {
            data: { kind: "json", nullable: false, nested: produced.fields },
            fields: produced.fields,
          });
        } else if (produced?.tag === "scalar") {
          branchesMap.set(branchKey, {
            data: produced.info,
            fields: new Map(),
          });
        } else {
          branchesMap.set(branchKey, {
            data: { kind: "unknown", nullable: true },
            fields: new Map(),
          });
        }
      }
      stepEnv.set(step.id, { tag: "parallel", branches: branchesMap });
      continue;
    }

    const produced = verifyLeafStep(
      textFiles,
      fileRelPath,
      step,
      false,
      symbols,
      inputEnv,
      stepEnv,
      endpointOutputs,
      diagnostics,
    );
    if (produced) {
      stepEnv.set(step.id, produced);
    }
  }
}

function verifyEndpoint(
  textFiles: ReadonlyMap<string, string>,
  file: LoadedMmxFile,
  endpoint: EndpointDocument,
  symbols: LinkedSymbols,
  diagnostics: MmxDiagnostic[],
): void {
  if (endpoint.idempotency) {
    if (!symbols.capabilities.has(endpoint.idempotency.capability)) {
      diagnostics.push(
        createDiagnostic({
          code: "MMX-E003",
          severity: "ERROR",
          file: file.relPath,
          node_id: endpoint.id,
          message: `Idempotency capability '${endpoint.idempotency.capability}' is not defined in linked models.`,
          expected: [...symbols.capabilities.keys()],
          actual: endpoint.idempotency.capability,
        }),
      );
    }
    if (!symbols.tables.has(endpoint.idempotency.table)) {
      diagnostics.push(
        createDiagnostic({
          code: "MMX-E003",
          severity: "ERROR",
          file: file.relPath,
          node_id: endpoint.id,
          message: `Idempotency table '${endpoint.idempotency.table}' is not defined in linked models.`,
          expected: [...symbols.tables.keys()],
          actual: endpoint.idempotency.table,
        }),
      );
    }
  }

  const lastStep = endpoint.steps[endpoint.steps.length - 1];
  if (!lastStep || lastStep.op !== "return") {
    diagnostics.push(
      createDiagnostic({
        code: "MMX-E015",
        severity: "ERROR",
        file: file.relPath,
        node_id: endpoint.id,
        message: `Endpoint '${endpoint.id}' must end with a 'return' step.`,
        expected: "return",
        actual: lastStep?.op ?? "none",
      }),
    );
  }

  const inputEnv: InputEnv = {
    params: objectMapToFields(endpoint.input?.params),
    query: objectMapToFields(endpoint.input?.query),
    headers: objectMapToFields(endpoint.input?.headers),
    body: objectMapToFields(endpoint.input?.body),
    envVars: new Set(symbols.envVars.keys()),
  };

  if (endpoint.on_failure_dlq) {
    const dlqTbl = symbols.tables.get(endpoint.on_failure_dlq.table);
    if (!symbols.capabilities.has(endpoint.on_failure_dlq.capability)) {
      diagnostics.push(
        createDiagnostic({
          code: "MMX-E003",
          severity: "ERROR",
          file: file.relPath,
          node_id: endpoint.id,
          message: `DLQ capability '${endpoint.on_failure_dlq.capability}' is not defined in linked models.`,
          actual: endpoint.on_failure_dlq.capability,
        }),
      );
    }
    if (!dlqTbl) {
      diagnostics.push(
        createDiagnostic({
          code: "MMX-E003",
          severity: "ERROR",
          file: file.relPath,
          node_id: endpoint.id,
          message: `DLQ table '${endpoint.on_failure_dlq.table}' is not defined in linked models.`,
          actual: endpoint.on_failure_dlq.table,
        }),
      );
    } else {
      for (const [col, expr] of Object.entries(endpoint.on_failure_dlq.values)) {
        if (!dlqTbl.columns[col]) {
          diagnostics.push(
            createDiagnostic({
              code: "MMX-E003",
              severity: "ERROR",
              file: file.relPath,
              node_id: endpoint.id,
              message: `DLQ column '${col}' does not exist on table '${dlqTbl.id}'.`,
              actual: col,
            }),
          );
        } else {
          checkExprField(
            file.relPath,
            endpoint.id,
            expr,
            { ...inputEnv, allowErrorRef: true },
            new Map(),
            diagnostics,
          );
        }
      }
    }
  }

  verifyStepList(
    textFiles,
    file.relPath,
    endpoint.steps,
    symbols,
    inputEnv,
    endpoint.output,
    diagnostics,
  );
}

function verifyJob(
  textFiles: ReadonlyMap<string, string>,
  file: LoadedMmxFile,
  job: JobDocument,
  symbols: LinkedSymbols,
  diagnostics: MmxDiagnostic[],
): void {
  if (
    job.source.path &&
    typeof job.source.path === "object" &&
    "$env" in job.source.path &&
    !symbols.envVars.has(job.source.path.$env)
  ) {
    diagnostics.push(
      createDiagnostic({
        code: "MMX-E006",
        severity: "ERROR",
        file: file.relPath,
        node_id: job.id,
        message: `Undeclared environment variable '${job.source.path.$env}' in job '${job.id}'.`,
        expected: [...symbols.envVars.keys()],
        actual: job.source.path.$env,
      }),
    );
  }

  if (job.source.type === "db_cursor") {
    if (!job.source.table) {
      diagnostics.push(
        createDiagnostic({
          code: "MMX-E001",
          severity: "ERROR",
          file: file.relPath,
          node_id: job.id,
          message: `Job '${job.id}' with source.type 'db_cursor' must declare source.table.`,
        }),
      );
    } else if (!symbols.tables.has(job.source.table)) {
      diagnostics.push(
        createDiagnostic({
          code: "MMX-E003",
          severity: "ERROR",
          file: file.relPath,
          node_id: job.id,
          message: `Job source table '${job.source.table}' is not defined in linked models.`,
          expected: [...symbols.tables.keys()],
          actual: job.source.table,
        }),
      );
    }
  }

  if ("table" in job.dlq && !symbols.tables.has(job.dlq.table)) {
    diagnostics.push(
      createDiagnostic({
        code: "MMX-E003",
        severity: "ERROR",
        file: file.relPath,
        node_id: job.id,
        message: `DLQ table '${job.dlq.table}' is not defined in linked models.`,
        expected: [...symbols.tables.keys()],
        actual: job.dlq.table,
      }),
    );
  }

  const inputEnv: InputEnv = {
    params: new Map(),
    query: new Map(),
    headers: new Map(),
    body: new Map(),
    jobRow: objectMapToFields(job.source.schema),
    envVars: new Set(symbols.envVars.keys()),
    allowSummary: true,
  };

  if (job.summary_table) {
    const sumTbl = symbols.tables.get(job.summary_table.table);
    if (!sumTbl) {
      diagnostics.push(
        createDiagnostic({
          code: "MMX-E003",
          severity: "ERROR",
          file: file.relPath,
          node_id: job.id,
          message: `Summary table '${job.summary_table.table}' is not defined in linked models.`,
          actual: job.summary_table.table,
        }),
      );
    } else {
      for (const [col, expr] of Object.entries(job.summary_table.values)) {
        if (!sumTbl.columns[col]) {
          diagnostics.push(
            createDiagnostic({
              code: "MMX-E003",
              severity: "ERROR",
              file: file.relPath,
              node_id: job.id,
              message: `Summary column '${col}' does not exist on table '${sumTbl.id}'.`,
              actual: col,
            }),
          );
        } else {
          checkExprField(file.relPath, job.id, expr, inputEnv, new Map(), diagnostics);
        }
      }
    }
  }

  verifyStepList(textFiles, file.relPath, job.steps, symbols, inputEnv, undefined, diagnostics);
}

function verifyFn(
  textFiles: ReadonlyMap<string, string>,
  file: LoadedMmxFile,
  fnDoc: FnDocument,
  symbols: LinkedSymbols,
  diagnostics: MmxDiagnostic[],
): void {
  const lastStep = fnDoc.steps[fnDoc.steps.length - 1];
  if (!lastStep || lastStep.op !== "return") {
    diagnostics.push(
      createDiagnostic({
        code: "MMX-E015",
        severity: "ERROR",
        file: file.relPath,
        node_id: fnDoc.id,
        message: `Function '${fnDoc.id}' must end with a 'return' step.`,
        expected: "return",
        actual: lastStep?.op ?? "none",
      }),
    );
  }

  const inputEnv: InputEnv = {
    params: new Map(),
    query: new Map(),
    headers: new Map(),
    body: new Map(),
    fnInputs: objectMapToFields(fnDoc.input),
    envVars: new Set(symbols.envVars.keys()),
    returnMode: "fn",
    fnOutput: fnDoc.output,
  };

  verifyStepList(textFiles, file.relPath, fnDoc.steps, symbols, inputEnv, undefined, diagnostics);
}

function verifyCommand(
  textFiles: ReadonlyMap<string, string>,
  file: LoadedMmxFile,
  cmdDoc: CommandDocument,
  symbols: LinkedSymbols,
  diagnostics: MmxDiagnostic[],
): void {
  const lastStep = cmdDoc.steps[cmdDoc.steps.length - 1];
  if (!lastStep || lastStep.op !== "return") {
    diagnostics.push(
      createDiagnostic({
        code: "MMX-E015",
        severity: "ERROR",
        file: file.relPath,
        node_id: cmdDoc.id,
        message: `Command '${cmdDoc.id}' must end with a 'return' step.`,
        expected: "return",
        actual: lastStep?.op ?? "none",
      }),
    );
  }

  const inputEnv: InputEnv = {
    params: new Map(),
    query: new Map(),
    headers: new Map(),
    body: new Map(),
    args: objectMapToFields(cmdDoc.input?.args),
    flags: objectMapToFields(cmdDoc.input?.flags),
    envVars: new Set(symbols.envVars.keys()),
    returnMode: "command",
    ...(cmdDoc.output ? { fnOutput: cmdDoc.output } : {}),
  };

  // M15: a flag that sets the root of an fs capability.
  for (const [capId, flagName] of Object.entries(cmdDoc.fs_roots ?? {}).sort(([a], [b]) =>
    compareCodePoints(a, b),
  )) {
    const cap = symbols.capabilities.get(capId);
    if (cap?.type !== "fs") {
      diagnostics.push(
        createDiagnostic({
          code: "MMX-E003",
          severity: "ERROR",
          file: file.relPath,
          node_id: cmdDoc.id,
          message: `fs_roots: '${capId}' is not an fs capability in linked models.`,
          actual: capId,
        }),
      );
    }
    const flag = cmdDoc.input?.flags?.[flagName];
    if (flag?.type !== "string") {
      diagnostics.push(
        createDiagnostic({
          code: "MMX-E004",
          severity: "ERROR",
          file: file.relPath,
          node_id: cmdDoc.id,
          message: `fs_roots: flag '${flagName}' for '${capId}' must be a declared string flag.`,
          expected: "string",
          actual: flag?.type ?? "undeclared",
        }),
      );
    }
  }

  verifyStepList(textFiles, file.relPath, cmdDoc.steps, symbols, inputEnv, undefined, diagnostics);
}

export function runSemanticRules(
  project: LoadedMmxProject,
  trustedCallArgs?: Map<string, string[]>,
): MmxDiagnostic[] {
  const diagnostics: MmxDiagnostic[] = [];

  for (const relPath of project.orderedPaths) {
    const file = project.files.get(relPath);
    if (!file?.document) {
      continue;
    }

    const symbols: LinkedSymbols = {
      ...collectLinkedSymbols(file, project),
      ...(trustedCallArgs ? { trustedCallArgs } : {}),
    };

    if (file.document.kind === "model") {
      checkModelEnvDeclarations(file, file.document, diagnostics);
    } else if (file.document.kind === "endpoint") {
      verifyEndpoint(project.textFiles, file, file.document, symbols, diagnostics);
    } else if (file.document.kind === "job") {
      verifyJob(project.textFiles, file, file.document, symbols, diagnostics);
    } else if (file.document.kind === "fn") {
      verifyFn(project.textFiles, file, file.document, symbols, diagnostics);
    } else if (file.document.kind === "command") {
      verifyCommand(project.textFiles, file, file.document, symbols, diagnostics);
    }
  }

  return diagnostics;
}
