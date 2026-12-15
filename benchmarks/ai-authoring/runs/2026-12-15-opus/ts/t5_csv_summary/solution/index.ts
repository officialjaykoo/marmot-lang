import { existsSync, mkdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { dirname, isAbsolute, join } from "node:path";
import Decimal from "decimal.js";

type CliResult = { exitCode: number; stdout: string; stderr: string };

class CliError extends Error {
  readonly code: string;
  readonly exitCode: number;
  constructor(code: string, message: string, exitCode = 1) {
    super(message);
    this.code = code;
    this.exitCode = exitCode;
  }
}

const AMOUNT_RE = /^-?\d+(\.\d{1,2})?$/;

function checkPath(p: string): void {
  if (isAbsolute(p) || p.startsWith("/") || p.startsWith("\\") || p.includes("..")) {
    throw new CliError("PATH_OUTSIDE_WORKSPACE", `Path is outside the workspace: ${p}`);
  }
}

function fail(err: CliError): CliResult {
  return {
    exitCode: err.exitCode,
    stdout: "",
    stderr: JSON.stringify({ error: { code: err.code, message: err.message } }) + "\n",
  };
}

export function csv_summary(input: {
  args: Record<string, unknown>;
  flags: Record<string, unknown>;
  workspaceDir: string;
}): CliResult {
  try {
    const inputPath = input.args["input_path"];
    if (typeof inputPath !== "string" || inputPath === "") {
      throw new CliError("INVALID_ARGUMENTS", "input_path is required and must be a string", 2);
    }
    const outFlag = input.flags["out"];
    if (outFlag !== undefined && outFlag !== null && typeof outFlag !== "string") {
      throw new CliError("INVALID_ARGUMENTS", "out must be a string", 2);
    }
    const out = typeof outFlag === "string" ? outFlag : "summary.json";
    if (out === "") {
      throw new CliError("INVALID_ARGUMENTS", "out must not be empty", 2);
    }

    checkPath(inputPath);
    checkPath(out);

    const fullIn = join(input.workspaceDir, inputPath);
    if (!existsSync(fullIn) || !statSync(fullIn).isFile()) {
      throw new CliError("FILE_NOT_FOUND", `File not found: ${inputPath}`);
    }
    const content = readFileSync(fullIn, "utf8");
    const lines = content
      .split("\n")
      .map((l) => (l.endsWith("\r") ? l.slice(0, -1) : l))
      .filter((l) => l.trim() !== "");

    const header = lines[0];
    if (header !== "category,amount") {
      throw new CliError("INVALID_HEADER", "Header must be exactly 'category,amount'");
    }

    const totals = new Map<string, { count: number; total: Decimal }>();
    const dataLines = lines.slice(1);
    dataLines.forEach((line, i) => {
      const fields = line.split(",");
      const rowNo = i + 1;
      if (fields.length !== 2) {
        throw new CliError("INVALID_ROW", `Row ${rowNo} must have exactly 2 fields`);
      }
      const category = (fields[0] ?? "").trim();
      const amount = (fields[1] ?? "").trim();
      if (category === "") {
        throw new CliError("INVALID_ROW", `Row ${rowNo} has an empty category`);
      }
      if (!AMOUNT_RE.test(amount)) {
        throw new CliError("INVALID_ROW", `Row ${rowNo} has an invalid amount`);
      }
      const entry = totals.get(category);
      if (entry) {
        entry.count += 1;
        entry.total = entry.total.plus(new Decimal(amount));
      } else {
        totals.set(category, { count: 1, total: new Decimal(amount) });
      }
    });

    const categories = [...totals.entries()]
      .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
      .map(([category, { count, total }]) => ({
        category,
        count,
        total: total.isZero() ? "0" : total.toFixed(),
      }));

    const result = { rows: dataLines.length, categories };
    const fullOut = join(input.workspaceDir, out);
    mkdirSync(dirname(fullOut), { recursive: true });
    writeFileSync(fullOut, JSON.stringify(result, null, 2) + "\n");

    return {
      exitCode: 0,
      stdout: JSON.stringify({ output_path: out, rows: dataLines.length }) + "\n",
      stderr: "",
    };
  } catch (e) {
    if (e instanceof CliError) return fail(e);
    const msg = e instanceof Error ? e.message : String(e);
    return fail(new CliError("INTERNAL_ERROR", msg));
  }
}
