import { buildProject } from "../../transpiler/index.ts";

export interface BuildCommandOptions {
  scope?: string;
  frozenLockfile?: boolean;
}

export async function runBuildCommand(
  targetDir: string,
  options: BuildCommandOptions,
): Promise<number> {
  const buildOpts: { scope?: string[]; frozenLockfile?: boolean } = {
    frozenLockfile: Boolean(options.frozenLockfile),
  };
  if (options.scope !== undefined && options.scope.length > 0) {
    buildOpts.scope = [options.scope];
  }
  const result = await buildProject(targetDir, buildOpts);
  if (result.exitCode === 0) {
    console.log(`mmx build: OK (${result.emittedFiles.length} files generated)`);
    return 0;
  }
  if (result.typecheck && result.typecheck.mappedErrors.length > 0) {
    console.error(JSON.stringify({ ok: false, errors: result.typecheck.mappedErrors }, null, 2));
  } else if (result.typecheck?.rawOutput) {
    console.error(result.typecheck.rawOutput);
  } else if (result.errorMessage) {
    console.error(`mmx build failed: ${result.errorMessage}`);
  }
  return result.exitCode;
}
