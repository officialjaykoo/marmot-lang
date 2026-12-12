import { mkdir, readFile, writeFile } from "node:fs/promises";
import { dirname, isAbsolute, resolve, sep } from "node:path";
import Decimal from "decimal.js";
import { z } from "zod";

class DomainError extends Error {
  readonly code: string;

  constructor(code: string, message: string) {
    super(message);
    this.name = "DomainError";
    this.code = code;
  }
}

interface CliResult {
  exitCode: number;
  stdout: string;
  stderr: string;
}

interface CommandInput {
  args: Record<string, unknown>;
  flags: Record<string, unknown>;
  workspaceDir: string;
}

const argsSchema = z.object({ input_path: z.string().min(1) });
const flagsSchema = z.object({ out: z.string().min(1).optional() });

function cliError(exitCode: number, code: string, message: string): CliResult {
  return { exitCode, stdout: "", stderr: `${JSON.stringify({ error: { code, message } })}\n` };
}

function resolveInWorkspace(root: string, relative: string): string {
  const segments = relative.split(/[\\/]/);
  if (isAbsolute(relative) || segments.includes("..")) {
    throw new DomainError("PATH_OUTSIDE_WORKSPACE", `Path escapes the workspace: ${relative}`);
  }
  const full = resolve(root, relative);
  const base = resolve(root);
  if (full !== base && !full.startsWith(base + sep)) {
    throw new DomainError("PATH_OUTSIDE_WORKSPACE", `Path escapes the workspace: ${relative}`);
  }
  return full;
}

function compareCodePoints(a: string, b: string): number {
  const left = Array.from(a, (ch) => ch.codePointAt(0) ?? 0);
  const right = Array.from(b, (ch) => ch.codePointAt(0) ?? 0);
  for (let i = 0; i < Math.min(left.length, right.length); i += 1) {
    const diff = (left[i] ?? 0) - (right[i] ?? 0);
    if (diff !== 0) {
      return diff;
    }
  }
  return left.length - right.length;
}

const AMOUNT = /^-?\d+(\.\d{1,2})?$/;

interface Summary {
  rows: number;
  categories: { category: string; count: number; total: string }[];
}

function summarize(text: string): Summary {
  const lines = text
    .split("\n")
    .map((line) => (line.endsWith("\r") ? line.slice(0, -1) : line))
    .filter((line) => line.trim() !== "");
  const header = lines[0];
  if (header !== "category,amount") {
    throw new DomainError("INVALID_HEADER", "Header must be exactly category,amount");
  }
  const groups = new Map<string, { count: number; total: Decimal }>();
  let rows = 0;
  for (const line of lines.slice(1)) {
    const fields = line.split(",");
    const rawCategory = fields[0];
    const rawAmount = fields[1];
    if (fields.length !== 2 || rawCategory === undefined || rawAmount === undefined) {
      throw new DomainError("INVALID_ROW", `Malformed row: ${line}`);
    }
    const category = rawCategory.trim();
    const amount = rawAmount.trim();
    if (category === "" || !AMOUNT.test(amount)) {
      throw new DomainError("INVALID_ROW", `Malformed row: ${line}`);
    }
    const entry = groups.get(category) ?? { count: 0, total: new Decimal(0) };
    entry.count += 1;
    entry.total = entry.total.plus(new Decimal(amount));
    groups.set(category, entry);
    rows += 1;
  }
  const categories = [...groups.keys()].sort(compareCodePoints).map((category) => {
    const entry = groups.get(category);
    return {
      category,
      count: entry?.count ?? 0,
      total: (entry?.total ?? new Decimal(0)).toFixed(),
    };
  });
  return { rows, categories };
}

export async function csv_summary(input: CommandInput): Promise<CliResult> {
  const args = argsSchema.safeParse(input.args);
  const flags = flagsSchema.safeParse(input.flags);
  if (!args.success || !flags.success) {
    return cliError(2, "INVALID_ARGUMENTS", "Expected an input_path argument and an optional --out flag");
  }
  try {
    const source = resolveInWorkspace(input.workspaceDir, args.data.input_path);
    const outPath = flags.data.out ?? "summary.json";
    const target = resolveInWorkspace(input.workspaceDir, outPath);

    let text: string;
    try {
      text = await readFile(source, "utf8");
    } catch {
      throw new DomainError("FILE_NOT_FOUND", `File not found: ${args.data.input_path}`);
    }
    const summary = summarize(text);

    await mkdir(dirname(target), { recursive: true });
    await writeFile(target, JSON.stringify(summary), "utf8");
    const stdout = `${JSON.stringify({ output_path: outPath, rows: summary.rows })}\n`;
    return { exitCode: 0, stdout, stderr: "" };
  } catch (err) {
    if (err instanceof DomainError) {
      return cliError(1, err.code, err.message);
    }
    throw err;
  }
}
