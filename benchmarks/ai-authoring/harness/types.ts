// Language-neutral contract between the judging tests (tasks/*/cases.ts) and a submission.
// Each language adapter (adapter-marmot.ts, adapter-ts.ts) turns a submission into a TaskInstance.

export type FnOutcome =
  | { readonly ok: true; readonly value: unknown }
  | { readonly ok: false; readonly code: string };

export interface CliResult {
  readonly exitCode: number;
  readonly stdout: string;
  readonly stderr: string;
}

export interface TaskInstance {
  /** Fresh, empty temporary folder; CLI file paths are relative to it. */
  readonly workspaceDir: string;
  /** Calls a library function. A thrown error with a string `code` becomes `{ ok: false, code }`. */
  callFn(name: string, args: Record<string, unknown>): Promise<FnOutcome>;
  /** Runs a CLI command by its id against `workspaceDir`. */
  runCommand(
    id: string,
    args: Record<string, unknown>,
    flags: Record<string, unknown>,
  ): Promise<CliResult>;
  /** Sends an HTTP request to the app (path like `/v1/notes`), backed by a fresh in-memory SQLite DB. */
  request(path: string, init?: RequestInit): Promise<Response>;
  close(): void;
}

export interface TestCase {
  readonly name: string;
  /** Throws (e.g. via `expect` from harness/assert.ts) when the submission misbehaves. */
  run(t: TaskInstance): Promise<void>;
}

export interface TaskCases {
  readonly taskId: string;
  readonly cases: readonly TestCase[];
}
