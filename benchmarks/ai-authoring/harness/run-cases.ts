import type { TestCase } from "./types.ts";
// Runs a task's judging cases against a prepared submission; every case gets a fresh instance.
import type { Prepared } from "./util.ts";

export interface CaseFailure {
  readonly name: string;
  readonly message: string;
}

export interface CaseSummary {
  readonly total: number;
  readonly failed: number;
  readonly failures: CaseFailure[];
}

const CASE_TIMEOUT_MS = 15_000;

function withTimeout<T>(work: Promise<T>, ms: number): Promise<T> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const timeout = new Promise<never>((_, reject) => {
    timer = setTimeout(() => reject(new Error(`timed out after ${ms / 1000}s`)), ms);
  });
  return Promise.race([work, timeout]).finally(() => clearTimeout(timer));
}

export async function runCases(
  prepared: Prepared,
  cases: readonly TestCase[],
): Promise<CaseSummary> {
  const failures: CaseFailure[] = [];
  for (const c of cases) {
    try {
      if (prepared.createInstance === undefined) {
        throw new Error("submission did not pass the static check");
      }
      const instance = await prepared.createInstance();
      try {
        await withTimeout(c.run(instance), CASE_TIMEOUT_MS);
      } finally {
        instance.close();
      }
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      failures.push({ name: c.name, message: message.slice(0, 400) });
    }
  }
  return { total: cases.length, failed: failures.length, failures };
}
