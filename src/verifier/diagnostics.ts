export type MmxErrorCode =
  | "MMX-E001"
  | "MMX-E002"
  | "MMX-E003"
  | "MMX-E004"
  | "MMX-E005"
  | "MMX-E006"
  | "MMX-E007"
  | "MMX-E008"
  | "MMX-E009"
  | "MMX-E010"
  | "MMX-E011"
  | "MMX-E012"
  | "MMX-E013"
  | "MMX-E014"
  | "MMX-E015";

export type DiagnosticSeverity = "ERROR" | "WARN";

export interface MmxDiagnostic {
  code: MmxErrorCode;
  severity: DiagnosticSeverity;
  file: string;
  node_id: string;
  message: string;
  expected?: unknown;
  actual?: unknown;
  fix_scope: string;
}

export interface VerifyReport {
  ok: boolean;
  diagnostics: MmxDiagnostic[];
  impacted_endpoints: string[];
}

export function createDiagnostic(input: {
  code: MmxErrorCode;
  severity: DiagnosticSeverity;
  file: string;
  node_id: string;
  message: string;
  expected?: unknown;
  actual?: unknown;
  fix_scope?: string;
}): MmxDiagnostic {
  const diag: MmxDiagnostic = {
    code: input.code,
    severity: input.severity,
    file: input.file,
    node_id: input.node_id,
    message: input.message,
    fix_scope: input.fix_scope ?? `${input.file}#${input.node_id}`,
  };
  if (input.expected !== undefined) {
    diag.expected = input.expected;
  }
  if (input.actual !== undefined) {
    diag.actual = input.actual;
  }
  return diag;
}

export function formatVerifyReport(report: VerifyReport, format: "json" | "text"): string {
  if (format === "json") {
    return JSON.stringify(report, null, 2);
  }
  const lines: string[] = [];
  if (report.diagnostics.length === 0) {
    lines.push("mmx verify: OK (0 errors, 0 warnings)");
  } else {
    for (const d of report.diagnostics) {
      lines.push(`[${d.severity}] ${d.code} ${d.fix_scope}: ${d.message}`);
    }
    const errCount = report.diagnostics.filter((d) => d.severity === "ERROR").length;
    const warnCount = report.diagnostics.filter((d) => d.severity === "WARN").length;
    lines.push(
      `mmx verify: ${report.ok ? "OK" : "FAILED"} (${errCount} errors, ${warnCount} warnings)`,
    );
  }
  if (report.impacted_endpoints.length > 0) {
    lines.push(`Impacted endpoints: ${report.impacted_endpoints.join(", ")}`);
  }
  return lines.join("\n");
}
