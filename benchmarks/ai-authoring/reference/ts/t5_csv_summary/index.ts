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
const AMOUNT = /^-?\d+(\.\d{1,2})?$/;

function cliError(exitCode: number, code: string, message: string): CliResult {
  return { exitCode, stdout: "", stderr: `${JSON.stringify({ error: { code, message } })}\n` };
}

function resolveInWorkspace(root: string, relative: string): string {
  const segments = relative.split(/[\\/]/);
  if (isAbsolute(relative) || segments.includes("..")) {
    throw new DomainError("PATH_OUTSIDE_WORKSPACE", `Path escapes the workspace: ${relative}`);
  }
  const full = resolve(root, relative);
  if (full !== root && !full.startsWith(root + sep)) {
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

interface Row {
  category: string;
  amount: string;
}

function parseRow(line: string): Row {
  const parts = line.split(",");
  const category = (parts[0] ?? "").trim();
  const amount = (parts[1] ?? "").trim();
  if (parts.length !== 2 || category === "" || !AMOUNT.test(amount)) {
    throw new DomainError("INVALID_ROW", `Invalid row: ${line}`);
  }
  return { category, amount };
}

export async function csv_summary(input: CommandInput): Promise<CliResult> {
  const args = argsSchema.safeParse(input.args);
  const flags = flagsSchema.safeParse(input.flags);
  if (!args.success || !flags.success) {
    return cliError(2, "INVALID_ARGUMENTS", "Expected input_path and an optional --out flag");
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
    const lines = text
      .split("\n")
      .map((l) => (l.endsWith("\r") ? l.slice(0, -1) : l))
      .filter((l) => l.trim() !== "");
    if (lines[0] !== "category,amount") {
      throw new DomainError("INVALID_HEADER", "The first line must be category,amount");
    }
    const rows = lines.slice(1).map(parseRow);
    const groups = new Map<string, { count: number; total: Decimal }>();
    for (const row of rows) {
      const group = groups.get(row.category) ?? { count: 0, total: new Decimal(0) };
      group.count += 1;
      group.total = group.total.plus(row.amount);
      groups.set(row.category, group);
    }
    const categories = [...groups.keys()].sort(compareCodePoints).map((category) => {
      const group = groups.get(category);
      return {
        category,
        count: group?.count ?? 0,
        total: (group?.total ?? new Decimal(0)).toFixed(2),
      };
    });

    await mkdir(dirname(target), { recursive: true });
    await writeFile(target, JSON.stringify({ rows: rows.length, categories }), "utf8");
    return {
      exitCode: 0,
      stdout: `${JSON.stringify({ output_path: outPath, rows: rows.length })}\n`,
      stderr: "",
    };
  } catch (err) {
    if (err instanceof DomainError) {
      return cliError(1, err.code, err.message);
    }
    throw err;
  }
}
