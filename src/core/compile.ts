import { ASSET_CALL } from "../ir/assets.ts";
import { compareCodePoints } from "../ir/ordering.ts";
import type {
  CommandDocument,
  EndpointDocument,
  FnDocument,
  JobDocument,
  ModelDocument,
  TypeDocument,
} from "../ir/schema.ts";
import { emitDrizzleFiles } from "../transpiler/emit-drizzle.ts";
import {
  emitAppFile,
  emitAuthMiddlewareFile,
  emitEndpointFile,
  emitIdempotencyMiddlewareFile,
  emitRuntimeFile,
  emitServerFile,
  resolveFnImports,
  setCallTrust,
} from "../transpiler/emit-hono.ts";
import { emitJobFile } from "../transpiler/emit-jobs.ts";
import { emitOpenApiFiles } from "../transpiler/emit-openapi.ts";
import {
  emitCliFile,
  emitCommandFile,
  emitFnFile,
  emitIndexFile,
} from "../transpiler/emit-programs.ts";
import { emitTestFiles } from "../transpiler/emit-tests.ts";
import {
  type EmittedFile,
  NAMED_TYPE_PREFIX,
  emitAssetsFile,
  emitEndpointValidatorFile,
  emitEnvFile,
  emitErrorsFile,
  emitTypesFile,
} from "../transpiler/emit-zod.ts";
import {
  EXTRA_NAMESPACES,
  calledExtraNamespaces,
  usedRuntimeExtras,
} from "../transpiler/runtime-extras.ts";
import type { VerifyReport } from "../verifier/diagnostics.ts";
import { referencedAssetNames } from "../verifier/rules/asset-rules.ts";
import {
  type MmxLockfile,
  checkLockfile,
  computeLockfileFromTexts,
  parseLockfileText,
  serializeLockfile,
} from "./lockfile.ts";
import { loadProjectFromSource } from "./project.ts";
import type { ProjectSource } from "./source.ts";
import { verifyLoadedProject } from "./verify.ts";

export interface CompileOptions {
  scope?: string[];
  frozenLockfile?: boolean;
}

export interface CompileResult {
  /** 0 = files produced, 2 = verification failed, 5 = lockfile drift. */
  exitCode: 0 | 2 | 5;
  report: VerifyReport;
  /** Generated files, sorted by path, with LF line endings. Empty unless exitCode is 0. */
  outputs: EmittedFile[];
  lockfile?: MmxLockfile;
  /** Exact text of mmx.lock.json to write when exitCode is 0. */
  lockfileText?: string;
  errorMessage?: string;
}

/** A call to one of the M13 json helpers, which runtime.ts carries only when a project uses them. */
const JSON_INSPECTION_CALL = /\bjson\.(kind|get|has|flatten|tryParse)\s*\(/;

const TYPES_FILE = "generated/types.ts";

const ASSETS_FILE = "generated/assets.ts";

/** The import specifier of generated/<name> from the generated file at relPath. */
function generatedSpecifier(relPath: string, name: string): string {
  const depth = relPath.split("/").length - 2;
  return depth === 0 ? `./${name}` : `${"../".repeat(depth)}${name}`;
}

/** Adds `import * as mmxTypes` after the last import of a generated file that uses a named type. */
function importNamedTypes(relPath: string, content: string): string {
  if (relPath === TYPES_FILE || !relPath.endsWith(".ts") || !content.includes(NAMED_TYPE_PREFIX)) {
    return content;
  }
  return addImportLine(
    content,
    `import * as mmxTypes from ${JSON.stringify(generatedSpecifier(relPath, "types.ts"))};`,
  );
}

/** Adds `import { asset }` to a generated file that reads an embedded asset (M15). */
function importAssets(relPath: string, content: string): string {
  ASSET_CALL.lastIndex = 0;
  if (relPath === ASSETS_FILE || !relPath.endsWith(".ts") || !ASSET_CALL.test(content)) {
    return content;
  }
  return addImportLine(
    content,
    `import { asset } from ${JSON.stringify(generatedSpecifier(relPath, "assets.ts"))};`,
  );
}

/** Inserts an import line after the last `import ` line. */
function addImportLine(content: string, importLine: string): string {
  const lines = content.split("\n");
  let lastImport = -1;
  for (let i = 0; i < lines.length; i += 1) {
    if ((lines[i] ?? "").startsWith("import ")) {
      lastImport = i;
    }
  }
  lines.splice(lastImport + 1, 0, importLine);
  return lines.join("\n");
}

/**
 * Adds the M14 namespaces (`map`, `re`, `set`) to a generated file's runtime import, when the file
 * calls them, and to the library barrel's runtime re-export when runtime.ts defines them.
 */
function importRuntimeNamespaces(
  relPath: string,
  content: string,
  runtimeNamespaces: readonly string[],
): string {
  const defined = EXTRA_NAMESPACES.filter((ns) => runtimeNamespaces.includes(ns));
  if (defined.length === 0 || !relPath.endsWith(".ts")) {
    return content;
  }
  const names = relPath === "generated/index.ts" ? defined : calledExtraNamespaces(content);
  if (names.length === 0) {
    return content;
  }
  return content.replace(
    /^(import|export) \{ (arr, [^}]*) \} from "((?:\.\.?\/)+)runtime\.ts";$/m,
    (_line, keyword: string, list: string, prefix: string) => {
      const key = (name: string) => name.replace(/^type /, "").toLowerCase();
      const specifiers = list.split(", ");
      for (const name of names) {
        const at = specifiers.findIndex((existing) => compareCodePoints(key(existing), name) > 0);
        specifiers.splice(at < 0 ? specifiers.length : at, 0, name);
      }
      return `${keyword} { ${specifiers.join(", ")} } from "${prefix}runtime.ts";`;
    },
  );
}

/**
 * The compiler core (docs/spec/06-self-hosting.md S0.1): project text in, verify report and
 * generated file texts out. It reads no files, runs no processes, and never looks at the clock.
 */
export function compileProject(source: ProjectSource, options: CompileOptions = {}): CompileResult {
  const project = loadProjectFromSource(source);

  // 1. L3 static semantic verification
  const trustedCallArgs = new Map<string, string[]>();
  const report = verifyLoadedProject(project, [], trustedCallArgs);
  if (!report.ok) {
    return { exitCode: 2, report, outputs: [], errorMessage: "Verification failed" };
  }

  // 2. Classify the parsed IR documents
  const models: { relPath: string; doc: ModelDocument }[] = [];
  const endpoints: { relPath: string; doc: EndpointDocument }[] = [];
  const jobs: { relPath: string; doc: JobDocument }[] = [];
  const fns: { relPath: string; doc: FnDocument }[] = [];
  const commands: { relPath: string; doc: CommandDocument }[] = [];
  const types: { relPath: string; doc: TypeDocument }[] = [];

  for (const relPath of project.orderedPaths) {
    const file = project.files.get(relPath);
    if (!file?.document) {
      continue;
    }
    if (file.document.kind === "model") {
      models.push({ relPath, doc: file.document });
    } else if (file.document.kind === "endpoint") {
      endpoints.push({ relPath, doc: file.document });
    } else if (file.document.kind === "job") {
      jobs.push({ relPath, doc: file.document });
    } else if (file.document.kind === "fn") {
      fns.push({ relPath, doc: file.document });
    } else if (file.document.kind === "command") {
      commands.push({ relPath, doc: file.document });
    } else if (file.document.kind === "type") {
      types.push({ relPath, doc: file.document });
    }
  }

  // 3. Lockfile check (exit 5 on drift under --frozen-lockfile or version/template drift)
  const lockfile = computeLockfileFromTexts(project.orderedPaths, source.files);
  const lockCheck = checkLockfile(
    parseLockfileText(source.files.get("mmx.lock.json")),
    lockfile,
    Boolean(options.frozenLockfile),
  );
  if (!lockCheck.ok) {
    return {
      exitCode: 5,
      report,
      outputs: [],
      errorMessage: lockCheck.reason ?? "Lockfile mismatch",
    };
  }

  // 4. Deterministic generation
  setCallTrust(trustedCallArgs, fns);
  const emitted: EmittedFile[] = [];
  emitted.push(emitEnvFile(models));
  emitted.push(emitErrorsFile(models));
  emitted.push(...emitDrizzleFiles(models));
  const usesJsonInspection = project.orderedPaths.some((relPath) =>
    JSON_INSPECTION_CALL.test(project.files.get(relPath)?.rawText ?? ""),
  );
  const extras = usedRuntimeExtras(
    project.orderedPaths.map((relPath) => project.files.get(relPath)?.rawText ?? ""),
  );
  const runtimeNamespaces = [...new Set(extras.map((extra) => extra.ns))];
  emitted.push(emitRuntimeFile({ jsonInspection: usesJsonInspection, extras }));
  if (types.length > 0) {
    emitted.push(emitTypesFile(types));
  }
  const assetNames = referencedAssetNames(project);
  if (assetNames.length > 0) {
    emitted.push(
      emitAssetsFile(
        assetNames.map((name) => ({ name, text: source.files.get(`assets/${name}`) ?? "" })),
      ),
    );
  }
  emitted.push(emitAuthMiddlewareFile());

  const hasIdempotencyTable = models.some((m) =>
    (m.doc.tables ?? []).some((t) => t.id === "idempotency_keys"),
  );
  emitted.push(emitIdempotencyMiddlewareFile(hasIdempotencyTable));

  const scope = options.scope ?? [];
  const targetEndpoints =
    scope.length > 0
      ? endpoints.filter((e) => scope.includes(e.doc.id) || scope.includes(e.relPath))
      : endpoints;

  for (const ep of endpoints) {
    emitted.push(emitEndpointValidatorFile(ep.relPath, ep.doc));
  }
  for (const ep of targetEndpoints) {
    emitted.push(emitEndpointFile(ep.relPath, ep.doc, models));
  }
  for (const fnItem of fns) {
    emitted.push(emitFnFile(fnItem.relPath, fnItem.doc, models));
  }
  for (const cmdItem of commands) {
    emitted.push(emitCommandFile(cmdItem.relPath, cmdItem.doc, models));
  }
  if (commands.length > 0) {
    emitted.push(emitCliFile(commands));
  }
  for (const job of jobs) {
    emitted.push(emitJobFile(job.relPath, job.doc, models));
  }
  emitted.push(emitAppFile(endpoints));
  emitted.push(emitServerFile());
  emitted.push(emitIndexFile(fns, commands, jobs));
  emitted.push(...emitOpenApiFiles(endpoints, models));
  emitted.push(...emitTestFiles(endpoints, models, fns, commands));

  setCallTrust(undefined);

  const outputs = emitted
    .map((file) => ({
      relPath: file.relPath,
      content: importAssets(
        file.relPath,
        importRuntimeNamespaces(
          file.relPath,
          importNamedTypes(file.relPath, resolveFnImports(file.content.replace(/\r\n/g, "\n"))),
          runtimeNamespaces,
        ),
      ),
    }))
    .sort((a, b) => compareCodePoints(a.relPath, b.relPath));

  return {
    exitCode: 0,
    report,
    outputs,
    lockfile,
    lockfileText: serializeLockfile(lockfile),
  };
}
