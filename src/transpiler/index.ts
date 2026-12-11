import { existsSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { loadMmxProject } from "../ir/loader.ts";
import { compareCodePoints } from "../ir/ordering.ts";
import type {
  CommandDocument,
  EndpointDocument,
  FnDocument,
  JobDocument,
  ModelDocument,
} from "../ir/schema.ts";
import { type TypecheckResult, runTypecheckAndLint } from "../runner/typecheck.ts";
import { formatVerifyReport } from "../verifier/diagnostics.ts";
import { verifyProject } from "../verifier/index.ts";
import { emitDrizzleFiles } from "./emit-drizzle.ts";
import {
  emitAppFile,
  emitAuthMiddlewareFile,
  emitEndpointFile,
  emitIdempotencyMiddlewareFile,
  emitRuntimeFile,
  emitServerFile,
} from "./emit-hono.ts";
import { emitJobFile } from "./emit-jobs.ts";
import { emitOpenApiFiles } from "./emit-openapi.ts";
import { emitCliFile, emitCommandFile, emitFnFile, emitIndexFile } from "./emit-programs.ts";
import { emitTestFiles } from "./emit-tests.ts";
import {
  type EmittedFile,
  emitEndpointValidatorFile,
  emitEnvFile,
  emitErrorsFile,
} from "./emit-zod.ts";
import { computeLockfileData, verifyLockfileMatches, writeLockfile } from "./lockfile.ts";

export interface BuildOptions {
  scope?: string[];
  frozenLockfile?: boolean;
  skipTypecheck?: boolean;
}

export interface BuildResult {
  exitCode: 0 | 1 | 2 | 3 | 5;
  emittedFiles: string[];
  typecheck?: TypecheckResult;
  errorMessage?: string;
}

export async function buildProject(
  rootDirInput = ".",
  options: BuildOptions = {},
): Promise<BuildResult> {
  const rootDir = resolve(process.cwd(), rootDirInput);

  // 1. L3 Static Semantic Verification
  const verifyReport = await verifyProject(rootDir);
  if (!verifyReport.ok) {
    console.error(formatVerifyReport(verifyReport, "text"));
    return {
      exitCode: 2,
      emittedFiles: [],
      errorMessage: "Verification failed",
    };
  }

  // 2. Load parsed IR documents
  const project = await loadMmxProject(rootDir);
  const models: { relPath: string; doc: ModelDocument }[] = [];
  const endpoints: { relPath: string; doc: EndpointDocument }[] = [];
  const jobs: { relPath: string; doc: JobDocument }[] = [];
  const fns: { relPath: string; doc: FnDocument }[] = [];
  const commands: { relPath: string; doc: CommandDocument }[] = [];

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
    }
  }

  // 3. Lockfile verification (exit 5 on drift under --frozen-lockfile or version/template drift)
  const expectedLock = computeLockfileData(rootDir, project.orderedPaths);
  const lockCheck = verifyLockfileMatches(rootDir, expectedLock, Boolean(options.frozenLockfile));
  if (!lockCheck.ok) {
    console.error(`[mmx build] Lockfile drift: ${lockCheck.reason}`);
    return {
      exitCode: 5,
      emittedFiles: [],
      errorMessage: lockCheck.reason ?? "Lockfile mismatch",
    };
  }

  // 4. Deterministically generate files into generated/
  const emitted: EmittedFile[] = [];
  emitted.push(emitEnvFile(models));
  emitted.push(emitErrorsFile(models));
  emitted.push(...emitDrizzleFiles(models));
  emitted.push(emitRuntimeFile());
  emitted.push(emitAuthMiddlewareFile());

  const hasIdempotencyTable = models.some((m) =>
    (m.doc.tables ?? []).some((t) => t.id === "idempotency_keys"),
  );
  emitted.push(emitIdempotencyMiddlewareFile(hasIdempotencyTable));

  const targetEndpoints =
    options.scope && options.scope.length > 0
      ? endpoints.filter(
          (e) => options.scope?.includes(e.doc.id) || options.scope?.includes(e.relPath),
        )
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

  const generatedDir = resolve(rootDir, "generated");
  if (!options.scope || options.scope.length === 0) {
    if (existsSync(generatedDir)) {
      rmSync(generatedDir, { recursive: true, force: true });
    }
  }

  emitted.sort((a, b) => compareCodePoints(a.relPath, b.relPath));
  const writtenPaths: string[] = [];

  for (const file of emitted) {
    const absOut = resolve(rootDir, file.relPath);
    mkdirSync(dirname(absOut), { recursive: true });
    const normalizedContent = file.content.replace(/\r\n/g, "\n");
    writeFileSync(absOut, normalizedContent, "utf8");
    writtenPaths.push(file.relPath);
  }

  // Write mmx.lock.json deterministically
  writeLockfile(rootDir, expectedLock);

  // 5. Run tsc --noEmit + Biome check + custom/ guardrails
  if (!options.skipTypecheck) {
    const tcResult = await runTypecheckAndLint(rootDir);
    if (!tcResult.ok) {
      return {
        exitCode: 3,
        emittedFiles: writtenPaths,
        typecheck: tcResult,
        errorMessage: "TypeScript or Biome verification failed",
      };
    }
    return {
      exitCode: 0,
      emittedFiles: writtenPaths,
      typecheck: tcResult,
    };
  }

  return {
    exitCode: 0,
    emittedFiles: writtenPaths,
  };
}
