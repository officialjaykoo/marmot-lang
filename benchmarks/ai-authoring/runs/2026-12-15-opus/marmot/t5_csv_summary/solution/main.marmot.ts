// marmot: TS syntax, no async/Promise/npm
// Intent: see intent.md. Tests: main.test.marmot.ts. Receipt of the last verified build: VERIFIED.md.

export type ErrCode = "INVALID_HEADER" | "INVALID_ROW";

export type CategorySum = { category: string; count: int; total: decimal };

export type Summary = { rows: int; categories: CategorySum[] };

export function isOutside(path: string): boolean {
  if (path.startsWith("/") || path.startsWith("\\")) {
    return true;
  }
  if (/^[A-Za-z]:/.test(path)) {
    return true;
  }
  return path.includes("..");
}

export function compareCodePoints(a: string, b: string): int {
  const ca = str.chars(a);
  const cb = str.chars(b);
  const n = Math.min(ca.length, cb.length);
  for (let i = 0; i < n; i++) {
    const x = ca[i]?.codePointAt(0) ?? 0;
    const y = cb[i]?.codePointAt(0) ?? 0;
    if (x < y) {
      return -1;
    }
    if (x > y) {
      return 1;
    }
  }
  if (ca.length < cb.length) {
    return -1;
  }
  if (ca.length > cb.length) {
    return 1;
  }
  return 0;
}

export function summarize(content: string): Result<Summary, ErrCode> {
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
  for (let i = 1; i < lines.length; i++) {
    const fields = lines[i].split(",");
    if (fields.length !== 2) {
      return err("INVALID_ROW");
    }
    const category = (fields[0] ?? "").trim();
    const amountText = (fields[1] ?? "").trim();
    if (category === "") {
      return err("INVALID_ROW");
    }
    if (!/^-?\d+(\.\d{1,2})?$/.test(amountText)) {
      return err("INVALID_ROW");
    }
    const amount = dec.parse(amountText);
    if (amount === undefined) {
      return err("INVALID_ROW");
    }
    const prev = totals.get(category);
    totals.set(category, prev === undefined ? amount : dec.add(prev, amount));
    counts.set(category, (counts.get(category) ?? 0) + 1);
    rows++;
  }
  const names = map.keys(totals).toSorted((a: string, b: string): number => compareCodePoints(a, b));
  const categories: CategorySum[] = [];
  for (const name of names) {
    categories.push({
      category: name,
      count: counts.get(name) ?? 0,
      total: totals.get(name) ?? dec.fromInt(0),
    });
  }
  return ok({ rows: rows, categories: categories });
}

export function renderSummary(s: Summary): string {
  const parts = s.categories.map(
    (c: CategorySum): string =>
      `{"category":${JSON.stringify(c.category)},"count":${c.count},"total":${JSON.stringify(dec.toString(c.total))}}`,
  );
  return `{"rows":${s.rows},"categories":[${parts.join(",")}]}`;
}

function fail(code: int, errCode: string, message: string): Exit {
  return {
    code: code,
    stdout: "",
    stderr: `{"error":{"code":${JSON.stringify(errCode)},"message":${JSON.stringify(message)}}}\n`,
  };
}

export function main(cli: Cli, fs: Fs): Exit {
  const inputPath = cli.args[0];
  if (inputPath === undefined) {
    return fail(2, "INVALID_ARGUMENTS", "missing argument input_path");
  }
  const out = cli.flags.get("out") ?? "summary.json";
  if (isOutside(inputPath)) {
    return fail(1, "PATH_OUTSIDE_WORKSPACE", `path is outside the workspace: ${inputPath}`);
  }
  if (isOutside(out)) {
    return fail(1, "PATH_OUTSIDE_WORKSPACE", `path is outside the workspace: ${out}`);
  }
  const read = fs.readText(inputPath);
  if (read.kind === "err") {
    if (read.error === "OUTSIDE_ROOT") {
      return fail(1, "PATH_OUTSIDE_WORKSPACE", `path is outside the workspace: ${inputPath}`);
    }
    return fail(1, "FILE_NOT_FOUND", `file not found: ${inputPath}`);
  }
  const summary = summarize(read.value);
  if (summary.kind === "err") {
    const msg = summary.error === "INVALID_HEADER" ? "header must be category,amount" : "malformed data row";
    return fail(1, summary.error, msg);
  }
  const written = fs.writeText(out, renderSummary(summary.value) + "\n");
  if (written.kind === "err") {
    if (written.error === "OUTSIDE_ROOT") {
      return fail(1, "PATH_OUTSIDE_WORKSPACE", `path is outside the workspace: ${out}`);
    }
    return fail(1, "IO_ERROR", `cannot write ${out}`);
  }
  return {
    code: 0,
    stdout: `{"output_path":${JSON.stringify(out)},"rows":${summary.value.rows}}\n`,
    stderr: "",
  };
}
