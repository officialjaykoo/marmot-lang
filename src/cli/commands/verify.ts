import { formatVerifyReport } from "../../verifier/diagnostics.ts";
import { verifyProject } from "../../verifier/index.ts";

export interface VerifyCommandOptions {
  changed?: boolean;
  format?: string;
}

export async function runVerifyCommand(
  targetDir: string,
  options: VerifyCommandOptions,
): Promise<number> {
  const format = options.format === "json" ? "json" : "text";
  const report = await verifyProject(targetDir, {
    changed: Boolean(options.changed),
  });
  console.log(formatVerifyReport(report, format));
  return report.ok ? 0 : 2;
}
