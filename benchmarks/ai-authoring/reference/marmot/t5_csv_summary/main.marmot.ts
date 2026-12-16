// marmot: TS syntax, no async/Promise/npm
type Category = { category: string; count: int; total: decimal };

function fail(code: int, error: string, message: string): Exit {
  return { code, stdout: "", stderr: `${JSON.stringify({ error: { code: error, message } })}\n` };
}

export function main(cli: Cli, fs: Fs): Exit {
  const input = cli.args[0];
  if (input === undefined) return fail(2, "INVALID_ARGUMENTS", "input_path is required");
  const out = cli.flags.get("out") ?? "summary.json";
  const read = fs.readToString(input);
  if (read.kind === "err") {
    if (read.error === "OUTSIDE_ROOT") return fail(1, "PATH_OUTSIDE_WORKSPACE", input);
    return fail(1, "FILE_NOT_FOUND", input);
  }
  const lines = read.value
    .split("\n")
    .map((l) => (l.endsWith("\r") ? l.slice(0, -1) : l))
    .filter((l) => l.trim() !== "");
  if (lines.length === 0 || lines[0] !== "category,amount") {
    return fail(1, "INVALID_HEADER", "the header must be category,amount");
  }
  const totals = new Map<string, Category>();
  for (const line of lines.slice(1)) {
    const parts = line.split(",");
    const category = (parts[0] ?? "").trim();
    const amountText = (parts[1] ?? "").trim();
    if (parts.length !== 2 || category === "" || !/^-?\d+(\.\d{1,2})?$/.test(amountText)) {
      return fail(1, "INVALID_ROW", line);
    }
    const amount = dec.parse(amountText);
    if (amount === undefined) return fail(1, "INVALID_ROW", line);
    const prev = totals.get(category);
    totals.set(
      category,
      prev === undefined
        ? { category, count: 1, total: amount }
        : { category, count: prev.count + 1, total: dec.add(prev.total, amount) },
    );
  }
  const rows = lines.length - 1;
  const categories = map.values(totals).toSorted((a, b) => str.cmp(a.category, b.category));
  const written = fs.writeString(out, json.toString(json.encode({ rows, categories })));
  if (written.kind === "err") return fail(1, "PATH_OUTSIDE_WORKSPACE", out);
  return { code: 0, stdout: `${JSON.stringify({ output_path: out, rows })}\n`, stderr: "" };
}
