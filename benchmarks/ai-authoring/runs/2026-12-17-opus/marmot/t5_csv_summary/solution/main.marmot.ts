// marmot: TS syntax, no async/Promise/npm
// Intent: see intent.md. Tests: main.test.marmot.ts.

type CategorySummary = { category: string; count: int; total: string };
type Summary = { rows: int; categories: CategorySummary[] };
type SummaryError = "INVALID_HEADER" | "INVALID_ROW";

function fail(code: int, errCode: string, message: string): Exit {
  return { code: code, stdout: "", stderr: json.toString({ error: { code: errCode, message: message } }) + "\n" };
}

export function isOutside(path: string): boolean {
  return path.startsWith("/") || path.startsWith("\\") || /^[A-Za-z]:/.test(path) || path.includes("..");
}

export function summarize(content: string): Result<Summary, SummaryError> {
  const lines: string[] = [];
  for (const raw of content.split("\n")) {
    const line = raw.endsWith("\r") ? raw.slice(0, raw.length - 1) : raw;
    if (line.trim() !== "") {
      lines.push(line);
    }
  }
  if (lines.length === 0 || lines[0] !== "category,amount") {
    return err("INVALID_HEADER");
  }
  const totals = new Map<string, decimal>();
  const counts = new Map<string, int>();
  let rows: int = 0;
  for (const line of lines.slice(1)) {
    const fields = line.split(",");
    if (fields.length !== 2) {
      return err("INVALID_ROW");
    }
    const category = fields[0].trim();
    const amountText = fields[1].trim();
    if (category === "" || !/^-?\d+(\.\d{1,2})?$/.test(amountText)) {
      return err("INVALID_ROW");
    }
    const amount = dec.parse(amountText);
    if (amount === undefined) {
      return err("INVALID_ROW");
    }
    const prev = totals.get(category) ?? dec.fromInt(0);
    totals.set(category, dec.add(prev, amount));
    counts.set(category, (counts.get(category) ?? 0) + 1);
    rows += 1;
  }
  const names = [...totals.keys()].sort();
  const categories: CategorySummary[] = [];
  for (const name of names) {
    categories.push({
      category: name,
      count: counts.get(name) ?? 0,
      total: dec.toString(totals.get(name) ?? dec.fromInt(0)),
    });
  }
  return ok({ rows: rows, categories: categories });
}

export function main(cli: Cli, fs: Fs): Exit {
  const inputPath = cli.args[0];
  if (inputPath === undefined) {
    return fail(2, "INVALID_ARGUMENTS", "missing argument input_path");
  }
  const out = cli.flags.get("out") ?? cli.flags.get("--out") ?? "summary.json";
  if (isOutside(inputPath)) {
    return fail(1, "PATH_OUTSIDE_WORKSPACE", `input_path is outside the workspace: ${inputPath}`);
  }
  if (isOutside(out)) {
    return fail(1, "PATH_OUTSIDE_WORKSPACE", `out is outside the workspace: ${out}`);
  }
  const content = fs.readToString(inputPath);
  if (content.kind !== "ok") {
    return fail(1, "FILE_NOT_FOUND", `file not found: ${inputPath}`);
  }
  const summary = summarize(content.value);
  if (summary.kind !== "ok") {
    const message = summary.error === "INVALID_HEADER" ? "header must be category,amount" : "malformed data row";
    return fail(1, summary.error, message);
  }
  const written = fs.writeString(out, json.toString(summary.value));
  if (written.kind !== "ok") {
    return fail(1, "WRITE_FAILED", `cannot write ${out}`);
  }
  return { code: 0, stdout: json.toString({ output_path: out, rows: summary.value.rows }) + "\n", stderr: "" };
}
