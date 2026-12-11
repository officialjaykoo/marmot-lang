// Driver side of `mmx build` (docs/spec/06-self-hosting.md S0.1): reads the project, calls the
// pure core compileProject, writes generated/ and mmx.lock.json, then runs tsc + Biome.
import { existsSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { compileProject } from "../core/compile.ts";
import { readProjectSource } from "../ir/loader.ts";
import { type TypecheckResult, runTypecheckAndLint } from "../runner/typecheck.ts";
import { formatVerifyReport } from "../verifier/diagnostics.ts";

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
  const result = compileProject(readProjectSource(rootDir), {
    ...(options.scope ? { scope: options.scope } : {}),
    ...(options.frozenLockfile ? { frozenLockfile: true } : {}),
  });

  if (result.exitCode === 2) {
    console.error(formatVerifyReport(result.report, "text"));
    return { exitCode: 2, emittedFiles: [], errorMessage: "Verification failed" };
  }
  if (result.exitCode === 5) {
    const reason = result.errorMessage ?? "Lockfile mismatch";
    console.error(`[mmx build] Lockfile drift: ${reason}`);
    return { exitCode: 5, emittedFiles: [], errorMessage: reason };
  }

  const generatedDir = resolve(rootDir, "generated");
  if (!options.scope || options.scope.length === 0) {
    if (existsSync(generatedDir)) {
      rmSync(generatedDir, { recursive: true, force: true });
    }
  }

  const writtenPaths: string[] = [];
  for (const file of result.outputs) {
    const absOut = resolve(rootDir, file.relPath);
    mkdirSync(dirname(absOut), { recursive: true });
    writeFileSync(absOut, file.content, "utf8");
    writtenPaths.push(file.relPath);
  }
  writeFileSync(resolve(rootDir, "mmx.lock.json"), result.lockfileText ?? "", "utf8");

  // Run tsc --noEmit + Biome check + custom/ guardrails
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
    return { exitCode: 0, emittedFiles: writtenPaths, typecheck: tcResult };
  }

  return { exitCode: 0, emittedFiles: writtenPaths };
}
