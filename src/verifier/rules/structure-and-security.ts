import type { LoadedMmxFile, LoadedMmxProject } from "../../core/project.ts";
import { qualifiedName } from "../../ir/namespaces.ts";
import { compareCodePoints } from "../../ir/ordering.ts";
import { NODE_ID_REGEX, SCHEMA_VERSION } from "../../ir/schema.ts";
import { type MmxDiagnostic, createDiagnostic } from "../diagnostics.ts";

const SECRET_FIELD_NAMES = new Set([
  "url",
  "api_key",
  "secret",
  "webhook_secret",
  "signing_secret",
  "token",
  "password",
  "connection_string",
]);

const SECRET_HEADER_NAMES = new Set(["authorization", "x-api-key", "x-webhook-secret"]);

const SECRET_VALUE_REGEX =
  /^(postgres(ql)?|mysql|mongodb(\+srv)?|redis):\/\/.+|^sk[-_][A-Za-z0-9]{6,}|^ghp_[A-Za-z0-9]{6,}|^Bearer\s+\S+/i;

const BEARER_ENV_TEMPLATE_REGEX = /^['"`]?Bearer\s+\$\{env\.[A-Z][A-Z0-9_]{0,63}\}['"`]?$/i;

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function getFileNodeId(raw: unknown): string {
  if (!isRecord(raw)) {
    return "root";
  }
  if (typeof raw.id === "string" && raw.id.length > 0) {
    return raw.id;
  }
  if (typeof raw.domain === "string" && raw.domain.length > 0) {
    return raw.domain;
  }
  return "root";
}

function scanPlaintextSecrets(
  file: LoadedMmxFile,
  node: unknown,
  pathParts: string[],
  currentNodeId: string,
  diagnostics: MmxDiagnostic[],
  coveredPaths: Set<string>,
): void {
  if (Array.isArray(node)) {
    for (let i = 0; i < node.length; i += 1) {
      const item = node[i];
      const itemId = isRecord(item) && typeof item.id === "string" ? item.id : currentNodeId;
      scanPlaintextSecrets(
        file,
        item,
        [...pathParts, String(i)],
        itemId,
        diagnostics,
        coveredPaths,
      );
    }
    return;
  }

  if (!isRecord(node)) {
    return;
  }

  const nextNodeId = typeof node.id === "string" ? node.id : currentNodeId;
  const inHeaders = pathParts[pathParts.length - 1] === "headers";

  for (const [key, val] of Object.entries(node)) {
    const nextPath = [...pathParts, key];
    const dotPath = nextPath.join(".");
    const lowerKey = key.toLowerCase();

    if (typeof val === "string") {
      const isSecretField =
        SECRET_FIELD_NAMES.has(lowerKey) || (inHeaders && SECRET_HEADER_NAMES.has(lowerKey));
      const looksLikeSecretValue = SECRET_VALUE_REGEX.test(val);
      // Do not flag endpoint.route.path, http_call.path, model.errors.message, test fixtures, or symbolic exprs
      const isExcludedContext =
        dotPath.endsWith(".route.path") ||
        dotPath.endsWith(".message") ||
        dotPath.startsWith("tests.") ||
        dotPath.includes(".seed.") ||
        dotPath.includes(".tests.") ||
        /^(input|steps|auth|env|summary|error)\.[A-Za-z0-9_.()[\]'"?]+$/.test(val.trim()) ||
        BEARER_ENV_TEMPLATE_REGEX.test(val.trim());

      if (!isExcludedContext && (isSecretField || looksLikeSecretValue)) {
        coveredPaths.add(dotPath);
        diagnostics.push(
          createDiagnostic({
            code: "MMX-E005",
            severity: "ERROR",
            file: file.relPath,
            node_id: nextNodeId,
            message: `Plaintext secret literal detected in '${dotPath}'. Use { "$env": "ENV_VAR_NAME" } instead.`,
            expected: { $env: "ENV_VAR_NAME" },
            actual: val,
          }),
        );
      }
    } else {
      scanPlaintextSecrets(file, val, nextPath, nextNodeId, diagnostics, coveredPaths);
    }
  }
}

function scanNestedContainers(
  file: LoadedMmxFile,
  raw: unknown,
  diagnostics: MmxDiagnostic[],
  coveredPaths: Set<string>,
): void {
  if (!isRecord(raw) || !Array.isArray(raw.steps)) {
    return;
  }

  for (let i = 0; i < raw.steps.length; i += 1) {
    const step = raw.steps[i];
    if (!isRecord(step)) {
      continue;
    }
    const stepId = typeof step.id === "string" ? step.id : `steps[${i}]`;

    if (step.op === "transaction" && Array.isArray(step.steps)) {
      for (let j = 0; j < step.steps.length; j += 1) {
        const inner = step.steps[j];
        if (isRecord(inner) && (inner.op === "transaction" || inner.op === "parallel")) {
          const innerId = typeof inner.id === "string" ? inner.id : stepId;
          coveredPaths.add(`steps.${i}.steps.${j}`);
          coveredPaths.add(`steps.${i}.steps.${j}.op`);
          diagnostics.push(
            createDiagnostic({
              code: "MMX-E008",
              severity: "ERROR",
              file: file.relPath,
              node_id: innerId,
              message: `Nested '${String(inner.op)}' container inside transaction '${stepId}' is forbidden.`,
              expected: "leaf step op",
              actual: inner.op,
            }),
          );
        }
      }
    }

    if (step.op === "parallel" && isRecord(step.branches)) {
      for (const [branchKey, branchVal] of Object.entries(step.branches)) {
        if (
          isRecord(branchVal) &&
          (branchVal.op === "parallel" || branchVal.op === "transaction")
        ) {
          const branchId = typeof branchVal.id === "string" ? branchVal.id : stepId;
          coveredPaths.add(`steps.${i}.branches.${branchKey}`);
          coveredPaths.add(`steps.${i}.branches.${branchKey}.op`);
          diagnostics.push(
            createDiagnostic({
              code: "MMX-E008",
              severity: "ERROR",
              file: file.relPath,
              node_id: branchId,
              message: `Nested '${String(branchVal.op)}' container inside parallel '${stepId}.${branchKey}' is forbidden.`,
              expected: "leaf step op",
              actual: branchVal.op,
            }),
          );
        }
      }
    }
  }
}

function scanNodeIdsAndDuplicates(
  file: LoadedMmxFile,
  raw: unknown,
  diagnostics: MmxDiagnostic[],
  coveredPaths: Set<string>,
): void {
  if (!isRecord(raw)) {
    return;
  }

  const seenIds = new Set<string>();
  const checkId = (idVal: unknown, pathKey: string, label: string): void => {
    if (typeof idVal !== "string") {
      return;
    }
    if (!NODE_ID_REGEX.test(idVal)) {
      coveredPaths.add(pathKey);
      diagnostics.push(
        createDiagnostic({
          code: "MMX-E002",
          severity: "ERROR",
          file: file.relPath,
          node_id: idVal,
          message: `Invalid ${label} ID '${idVal}'. Must match ${NODE_ID_REGEX.source}.`,
          expected: NODE_ID_REGEX.source,
          actual: idVal,
        }),
      );
    }
    if (seenIds.has(idVal)) {
      diagnostics.push(
        createDiagnostic({
          code: "MMX-E002",
          severity: "ERROR",
          file: file.relPath,
          node_id: idVal,
          message: `Duplicate node ID '${idVal}' within file '${file.relPath}'.`,
          actual: idVal,
        }),
      );
    } else {
      seenIds.add(idVal);
    }
  };

  if (typeof raw.domain === "string" && !NODE_ID_REGEX.test(raw.domain)) {
    coveredPaths.add("domain");
    diagnostics.push(
      createDiagnostic({
        code: "MMX-E002",
        severity: "ERROR",
        file: file.relPath,
        node_id: raw.domain,
        message: `Invalid domain ID '${raw.domain}'. Must match ${NODE_ID_REGEX.source}.`,
        expected: NODE_ID_REGEX.source,
        actual: raw.domain,
      }),
    );
  }
  if (typeof raw.id === "string") {
    checkId(raw.id, "id", "document");
  }

  if (Array.isArray(raw.capabilities)) {
    for (let i = 0; i < raw.capabilities.length; i += 1) {
      const cap = raw.capabilities[i];
      if (isRecord(cap)) {
        checkId(cap.id, `capabilities.${i}.id`, "capability");
      }
    }
  }

  if (Array.isArray(raw.tables)) {
    for (let i = 0; i < raw.tables.length; i += 1) {
      const tbl = raw.tables[i];
      if (isRecord(tbl)) {
        checkId(tbl.id, `tables.${i}.id`, "table");
      }
    }
  }

  const collectStepIds = (steps: unknown, prefix: string): void => {
    if (!Array.isArray(steps)) {
      return;
    }
    for (let i = 0; i < steps.length; i += 1) {
      const step = steps[i];
      if (!isRecord(step)) {
        continue;
      }
      checkId(step.id, `${prefix}.${i}.id`, "step");
      if (Array.isArray(step.steps)) {
        collectStepIds(step.steps, `${prefix}.${i}.steps`);
      }
      if (isRecord(step.branches)) {
        for (const [bKey, bVal] of Object.entries(step.branches)) {
          if (isRecord(bVal)) {
            checkId(bVal.id, `${prefix}.${i}.branches.${bKey}.id`, "branch step");
          }
        }
      }
    }
  };

  collectStepIds(raw.steps, "steps");
}

function isFnReferenceOp(op: unknown): boolean {
  return op === "call" || op === "map" || op === "reduce";
}

function collectFnCallTargets(steps: unknown, out: Set<string>): void {
  if (!Array.isArray(steps)) {
    return;
  }
  for (const step of steps) {
    if (!isRecord(step)) {
      continue;
    }
    // `call`, and (M12) `map`/`reduce` whose body is a referenced fn.
    if (isFnReferenceOp(step.op) && typeof step.fn === "string") {
      out.add(step.fn);
    }
    if (Array.isArray(step.steps)) {
      collectFnCallTargets(step.steps, out);
    }
    if (isRecord(step.branches)) {
      for (const bVal of Object.values(step.branches)) {
        if (isRecord(bVal) && isFnReferenceOp(bVal.op) && typeof bVal.fn === "string") {
          out.add(bVal.fn);
        }
      }
    }
  }
}

function scanFnCallCycles(project: LoadedMmxProject, diagnostics: MmxDiagnostic[]): void {
  const fnFiles = new Map<string, { relPath: string; calls: string[] }>();
  for (const relPath of project.orderedPaths) {
    const doc = project.files.get(relPath)?.document;
    if (doc?.kind === "fn") {
      const targets = new Set<string>();
      collectFnCallTargets(doc.steps, targets);
      fnFiles.set(qualifiedName(relPath, doc.id), {
        relPath,
        calls: [...targets].sort(compareCodePoints),
      });
    }
  }

  const state = new Map<string, "visiting" | "visited">();
  const stack: string[] = [];

  function dfs(fnId: string): void {
    state.set(fnId, "visiting");
    stack.push(fnId);
    const info = fnFiles.get(fnId);
    if (info) {
      for (const targetId of info.calls) {
        const targetState = state.get(targetId);
        if (targetState === "visiting") {
          const idx = stack.indexOf(targetId);
          const cycle = idx >= 0 ? [...stack.slice(idx), targetId] : [fnId, targetId];
          diagnostics.push(
            createDiagnostic({
              code: "MMX-E013",
              severity: "ERROR",
              file: info.relPath,
              node_id: fnId,
              message: `Circular 'call' dependency detected between functions: ${cycle.join(" -> ")}`,
              actual: cycle,
            }),
          );
        } else if (targetState === undefined && fnFiles.has(targetId)) {
          dfs(targetId);
        }
      }
    }
    stack.pop();
    state.set(fnId, "visited");
  }

  for (const fnId of [...fnFiles.keys()].sort(compareCodePoints)) {
    if (!state.has(fnId)) {
      dfs(fnId);
    }
  }
}

export function runStructureAndSecurityRules(project: LoadedMmxProject): MmxDiagnostic[] {
  const diagnostics: MmxDiagnostic[] = [];

  for (const err of project.errors) {
    diagnostics.push(
      createDiagnostic({
        code: "MMX-E001",
        severity: "ERROR",
        file: err.file,
        node_id: "root",
        message: err.message,
      }),
    );
  }

  for (const missing of project.missingUses) {
    diagnostics.push(
      createDiagnostic({
        code: "MMX-E003",
        severity: "ERROR",
        file: missing.file,
        node_id: "uses",
        message: `Referenced module '${missing.target}' does not exist.`,
        actual: missing.target,
      }),
    );
  }

  for (const cycle of project.cycles) {
    const startFile = cycle[0] ?? "unknown";
    diagnostics.push(
      createDiagnostic({
        code: "MMX-E013",
        severity: "ERROR",
        file: startFile,
        node_id: "uses",
        message: `Circular 'uses' dependency detected: ${cycle.join(" -> ")}`,
        actual: cycle,
      }),
    );
  }

  scanFnCallCycles(project, diagnostics);

  for (const relPath of project.orderedPaths) {
    const file = project.files.get(relPath);
    if (!file || file.parseError !== undefined) {
      continue;
    }

    const coveredPaths = new Set<string>();
    const rootNodeId = getFileNodeId(file.rawJson);

    scanPlaintextSecrets(file, file.rawJson, [], rootNodeId, diagnostics, coveredPaths);
    scanNestedContainers(file, file.rawJson, diagnostics, coveredPaths);
    scanNodeIdsAndDuplicates(file, file.rawJson, diagnostics, coveredPaths);

    if (file.schemaIssues && file.schemaIssues.length > 0) {
      for (const issue of file.schemaIssues) {
        const alreadyCovered = [...coveredPaths].some(
          (p) => issue.path === p || issue.path.startsWith(`${p}.`),
        );
        if (alreadyCovered) {
          continue;
        }
        const versionHint =
          issue.path === "schema_version"
            ? `Expected schema_version "${SCHEMA_VERSION}".`
            : issue.message;
        diagnostics.push(
          createDiagnostic({
            code: "MMX-E001",
            severity: "ERROR",
            file: file.relPath,
            node_id: rootNodeId,
            message: `Schema error at '${issue.path}': ${versionHint}`,
          }),
        );
      }
    }
  }

  return diagnostics;
}
