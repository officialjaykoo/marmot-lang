// Tiny assertion helpers for tasks/*/cases.ts. Messages are shown to the authoring AI as feedback,
// so they stay short and name only what differs.
import Decimal from "decimal.js";
import type { CliResult, FnOutcome } from "./types.ts";

function stable(value: unknown): unknown {
  if (Array.isArray(value)) {
    return value.map(stable);
  }
  if (typeof value === "object" && value !== null) {
    const out: Record<string, unknown> = {};
    for (const key of Object.keys(value).sort()) {
      out[key] = stable((value as Record<string, unknown>)[key]);
    }
    return out;
  }
  return value;
}

export function show(value: unknown): string {
  const text = JSON.stringify(stable(value));
  return text === undefined ? String(value) : text.length > 300 ? `${text.slice(0, 300)}...` : text;
}

export function assertEqual(actual: unknown, expected: unknown, label: string): void {
  if (JSON.stringify(stable(actual)) !== JSON.stringify(stable(expected))) {
    throw new Error(`${label}: expected ${show(expected)}, got ${show(actual)}`);
  }
}

function toDecimal(value: unknown): Decimal | undefined {
  if (typeof value !== "string" && typeof value !== "number") {
    return undefined;
  }
  try {
    return new Decimal(value);
  } catch {
    return undefined;
  }
}

export function assertDecimalEqual(
  actual: unknown,
  expected: string | number,
  label: string,
): void {
  const got = toDecimal(actual);
  if (got === undefined) {
    throw new Error(`${label}: expected decimal ${expected}, got non-decimal ${show(actual)}`);
  }
  if (!got.equals(new Decimal(expected))) {
    throw new Error(`${label}: expected decimal ${expected}, got ${show(actual)}`);
  }
}

export function assertTrue(cond: boolean, label: string): void {
  if (!cond) {
    throw new Error(`${label}: expected true`);
  }
}

export function expectOk(outcome: FnOutcome): unknown {
  if (!outcome.ok) {
    throw new Error(`expected success, got error ${outcome.code}`);
  }
  return outcome.value;
}

export function expectErr(outcome: FnOutcome, code: string): void {
  if (outcome.ok) {
    throw new Error(`expected error ${code}, got success ${show(outcome.value)}`);
  }
  if (outcome.code !== code) {
    throw new Error(`expected error ${code}, got error ${outcome.code}`);
  }
}

export function parseJsonLine(text: string): unknown {
  const trimmed = text.trim();
  try {
    return JSON.parse(trimmed);
  } catch {
    throw new Error(`expected JSON output, got ${show(trimmed)}`);
  }
}

export function expectCliError(result: CliResult, exitCode: number, code: string): void {
  if (result.exitCode !== exitCode) {
    throw new Error(`expected exit code ${exitCode}, got ${result.exitCode}`);
  }
  if (result.stdout.trim() !== "") {
    throw new Error(`expected empty stdout on error, got ${show(result.stdout.trim())}`);
  }
  const line = result.stderr.split("\n").find((l) => l.trim() !== "") ?? "";
  let parsed: unknown;
  try {
    parsed = JSON.parse(line);
  } catch {
    throw new Error(`expected stderr JSON error line, got ${show(line)}`);
  }
  const got = (parsed as { error?: { code?: unknown } } | null)?.error?.code;
  if (got !== code) {
    throw new Error(`expected error code ${code}, got ${show(got)}`);
  }
}
