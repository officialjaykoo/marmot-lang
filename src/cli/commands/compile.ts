import { existsSync, mkdirSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { buildProject } from "../../transpiler/index.ts";

export interface CompileCommandOptions {
  target?: "cli" | "server";
  outfile?: string;
  build?: boolean;
}

export async function runCompileCommand(
  targetDirInput = ".",
  options: CompileCommandOptions = {},
): Promise<number> {
  const rootDir = resolve(process.cwd(), targetDirInput);
  if (options.build !== false) {
    const buildRes = await buildProject(rootDir);
    if (buildRes.exitCode !== 0) {
      console.error(`mmx compile build failed: ${buildRes.errorMessage ?? buildRes.exitCode}`);
      return buildRes.exitCode;
    }
  }

  const target = options.target ?? "server";
  const entryRel = target === "cli" ? "generated/cli.ts" : "generated/server.ts";
  const entryAbs = resolve(rootDir, entryRel);
  if (!existsSync(entryAbs)) {
    console.error(`Target entrypoint '${entryRel}' does not exist in ${rootDir}.`);
    return 1;
  }

  const defaultOutName = target === "cli" ? "dist/app-cli" : "dist/app-server";
  const outfileAbs = resolve(rootDir, options.outfile ?? defaultOutName);
  mkdirSync(dirname(outfileAbs), { recursive: true });

  const proc = Bun.spawnSync(["bun", "build", "--compile", entryAbs, "--outfile", outfileAbs], {
    cwd: rootDir,
    stdout: "pipe",
    stderr: "pipe",
  });
  if (proc.exitCode !== 0) {
    console.error(proc.stderr.toString() || proc.stdout.toString());
    return 1;
  }

  const outText = proc.stdout.toString().trim();
  if (outText) {
    console.log(outText);
  }
  return 0;
}
