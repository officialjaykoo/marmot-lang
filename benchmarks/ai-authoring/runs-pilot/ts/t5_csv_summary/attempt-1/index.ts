import { existsSync, mkdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import Decimal from "decimal.js";

type Result = { exitCode: number; stdout: string; stderr: string };

class CliError extends Error {
  constructor(
    readonly code: string,
    message: string,
    readonly exitCode: number,
  ) {
    super(message);
  }
}

function fail(exitCode: number, code: string, message: string): Result {
  return { exitCode, stdout: "", stderr: `${JSON.stringify({ error: { code, message } })}\n` };
}

function checkPath(p: string): void {
  const isAbsolute = p.startsWith("/") || p.startsWith("\\") || /^[A-Za-z]:/.test(p);
  const hasDotDot = p.split(/[\\/]/).some((seg) => seg === "..");
  if (p === "" || isAbsolute || hasDotDot) {
    throw new CliError("PATH_OUTSIDE_WORKSPACE", `path is outside the workspace: ${p}`, 1);
  }
}

function compareCodePoints(a: string, b: string): number {
  const ca = Array.from(a);
  const cb = Array.from(b);
  const n = Math.min(ca.length, cb.length);
  for (let i = 0; i < n; i++) {
    const x = ca[i]?.codePointAt(0) ?? 0;
    const y = cb[i]?.codePointAt(0) ?? 0;
    if (x !== y) return x < y ? -1 : 1;
  }
  return ca.length - cb.length;
}

export async function csv_summary(input: {
  args: Record<string, unknown>;
  flags: Record<string, unknown>;
  workspaceDir: string;
}): Promise<Result> {
  try {
    const inputPath = input.args["input_path"];
    if (typeof inputPath !== "string") {
      return fail(2, "INVALID_ARGUMENTS", "input_path is required and must be a string");
    }
    const outFlag = input.flags["out"];
    if (outFlag !== undefined && typeof outFlag !== "string") {
      return fail(2, "INVALID_ARGUMENTS", "out must be a string");
    }
    const out = outFlag === undefined ? "summary.json" : outFlag;

    checkPath(inputPath);
    checkPath(out);

    const inFile = resolve(input.workspaceDir, inputPath);
    if (!existsSync(inFile) || !statSync(inFile).isFile()) {
      throw new CliError("FILE_NOT_FOUND", `file not found: ${inputPath}`, 1);
    }
    const content = readFileSync(inFile, "utf8");

    const lines = content
      .split("\n")
      .map((l) => (l.endsWith("\r") ? l.slice(0, -1) : l))
      .filter((l) => l.trim() !== "");

    const header = lines[0];
    if (header !== "category,amount") {
      throw new CliError("INVALID_HEADER", "header must be exactly category,amount", 1);
    }

    const totals = new Map<string, { count: number; total: Decimal }>();
    const dataLines = lines.slice(1);
    for (const line of dataLines) {
      const fields = line.split(",");
      if (fields.length !== 2) {
        throw new CliError("INVALID_ROW", `malformed row: ${line}`, 1);
      }
      const category = (fields[0] ?? "").trim();
      const amount = (fields[1] ?? "").trim();
      if (category === "" || !/^-?\d+(\.\d{1,2})?$/.test(amount)) {
        throw new CliError("INVALID_ROW", `malformed row: ${line}`, 1);
      }
      const entry = totals.get(category);
      if (entry) {
        entry.count += 1;
        entry.total = entry.total.plus(new Decimal(amount));
      } else {
        totals.set(category, { count: 1, total: new Decimal(amount) });
      }
    }

    const categories = [...totals.keys()]
      .sort(compareCodePoints)
      .map((category) => {
        const e = totals.get(category);
        return {
          category,
          count: e ? e.count : 0,
          total: e ? e.total.toFixed() : "0",
        };
      });

    const outFile = resolve(input.workspaceDir, out);
    mkdirSync(dirname(outFile), { recursive: true });
    writeFileSync(outFile, JSON.stringify({ rows: dataLines.length, categories }));

    return {
      exitCode: 0,
      stdout: `${JSON.stringify({ output_path: out, rows: dataLines.length })}\n`,
      stderr: "",
    };
  } catch (e) {
    if (e instanceof CliError) return fail(e.exitCode, e.code, e.message);
    return fail(1, "INTERNAL_ERROR", e instanceof Error ? e.message : "unknown error");
  }
}
