// t5 csv_summary (CLI): sum amounts per category of a CSV file in the workspace.
type Category = { category: string; count: int; total: decimal };
type Summary = { rows: int; categories: Category[] };
type CsvError = "INVALID_HEADER" | "INVALID_ROW";

function fail(exitCode: int, code: string, message: string): Exit {
  return {
    code: exitCode,
    stdout: "",
    stderr: `${json.stringify(json.encode({ error: { code, message } }))}\n`,
  };
}

function fsFail(e: FsError): Exit {
  switch (e) {
    case "OUTSIDE_ROOT":
      return fail(1, "PATH_OUTSIDE_WORKSPACE", "path is outside the workspace");
    case "NOT_FOUND":
    case "NOT_A_DIR":
      return fail(1, "FILE_NOT_FOUND", "file not found");
    case "IO_ERROR":
      return fail(1, "IO_ERROR", "file could not be read or written");
  }
}

function summarize(content: string): Result<Summary, CsvError> {
  const lines = content
    .split("\n")
    .map((l) => unwrapOr(str.stripSuffix(l, "\r"), l))
    .filter((l) => l.trim() !== "");
  const header = lines[0];
  if (header.kind === "none" || header.value !== "category,amount") {
    return err("INVALID_HEADER");
  }
  let totals: Map<string, decimal> = map.empty();
  let counts: Map<string, int> = map.empty();
  let rows = 0;
  for (const line of lines.slice(1)) {
    const fields = line.split(",");
    if (fields.length !== 2) {
      return err("INVALID_ROW");
    }
    const category = unwrapOr(fields[0], "").trim();
    const amountText = unwrapOr(fields[1], "").trim();
    if (category === "" || !/^-?\d+(\.\d{1,2})?$/.test(amountText)) {
      return err("INVALID_ROW");
    }
    const amount = dec.parse(amountText);
    if (amount.kind === "none") {
      return err("INVALID_ROW");
    }
    totals = map.set(
      totals,
      category,
      dec.add(unwrapOr(totals.get(category), dec.fromInt(0)), amount.value),
    );
    counts = map.set(counts, category, unwrapOr(counts.get(category), 0) + 1);
    rows = rows + 1;
  }
  const categories = map
    .keys(totals)
    .toSorted((a, b) => str.compare(a, b))
    .map((c) => ({
      category: c,
      count: unwrapOr(counts.get(c), 0),
      total: unwrapOr(totals.get(c), dec.fromInt(0)),
    }));
  return ok({ rows, categories });
}

export function main(cli: Cli, fs: Fs): Exit {
  const input = cli.args[0];
  if (input.kind === "none") {
    return fail(2, "INVALID_ARGUMENTS", "missing argument input_path");
  }
  const out = unwrapOr(cli.flags.get("out"), "summary.json");
  const read = fs.readText(input.value);
  if (read.kind === "err") {
    return fsFail(read.error);
  }
  const summary = summarize(read.value);
  if (summary.kind === "err") {
    return fail(1, summary.error, "the CSV file is malformed");
  }
  const written = fs.writeText(out, `${json.stringify(json.encode(summary.value))}\n`);
  if (written.kind === "err") {
    return fsFail(written.error);
  }
  const result = { output_path: out, rows: summary.value.rows };
  return { code: 0, stdout: `${json.stringify(json.encode(result))}\n`, stderr: "" };
}
