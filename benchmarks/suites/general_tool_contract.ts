// Scenario 6 (general-purpose tool) black-box contract shared by groups A1, A2, B, and C.
// Every group exposes the same two entry points — a reusable library function and a CLI command —
// and the suite checks only observable behavior: return values, exit codes, stdout/stderr, files, DB rows.

export interface SpecSummary {
  readonly slug: string;
  readonly version: string;
  readonly tag_count: number;
  readonly digest: string;
}

export type HashOutcome =
  | { readonly ok: true; readonly value: SpecSummary }
  | { readonly ok: false; readonly code: string };

export interface ToolRunResult {
  readonly exitCode: number;
  readonly stdout: string;
  readonly stderr: string;
}

export interface ArtifactRow {
  readonly slug: string;
  readonly name: string;
  readonly version: string;
  readonly tag_count: number;
  readonly digest: string;
}

export interface GeneralToolInstance {
  /** Library function: validate a spec and compute its normalized summary. */
  hashSpec(input: { name: string; version: string; tags: string[] }): Promise<HashOutcome>;
  /** CLI command `gen-artifact <spec_path> [--out-dir <dir>]`, run against the instance's workspace. */
  genArtifact(
    args: Record<string, unknown>,
    flags: Record<string, unknown>,
  ): Promise<ToolRunResult>;
  artifactRows(): Promise<ArtifactRow[]>;
  close(): void;
}

export type GeneralToolFactory = (workspaceDir: string) => Promise<GeneralToolInstance>;

export interface GeneralToolGroup {
  readonly id: "A1" | "A2" | "B" | "C";
  readonly label: string;
  readonly create: GeneralToolFactory;
  /** Source files that count toward this group's authored-code footprint (repo-relative). */
  readonly sourceFiles: readonly string[];
}

/** Writes the standard error line every group must use: `{"error":{"code","message"}}`. */
export function errorLine(code: string, message: string): string {
  return JSON.stringify({ error: { code, message } });
}

export const SCENARIO6_ERRORS = {
  INVALID_VERSION: "Version must be semantic (x.y.z)",
  SPEC_NOT_FOUND: "Spec file not found in workspace",
} as const;
