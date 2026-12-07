import { runProjectTests } from "../../runner/test-runner.ts";

export interface TestCommandOptions {
  pg?: boolean;
}

export async function runTestCommand(
  targetDir: string,
  options: TestCommandOptions,
): Promise<number> {
  const res = await runProjectTests(targetDir, { pg: Boolean(options.pg) });
  if (res.rawOutput.length > 0) {
    console.log(res.rawOutput);
  }
  if (!res.ok && res.mappedErrors.length > 0) {
    console.error(JSON.stringify({ ok: false, mappedErrors: res.mappedErrors }, null, 2));
  }
  return res.exitCode;
}
