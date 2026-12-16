type Row = { id: number; label: string };

function show(r: Result<string[], FsError>): string {
  switch (r.kind) {
    case "ok":
      return `[${r.value.map((l) => `<${l}>`).join("")}]`;
    case "err":
      return `!${r.error}`;
  }
}

export function main(cli: Cli, fs: Fs): Exit {
  const out: string[] = [];
  const made = fs.createWriteStream("out/rows.jsonl");
  if (made.kind === "err") {
    return { code: 1, stdout: "", stderr: made.error };
  }
  const w = made.value;
  let bytes = 0;
  for (let i = 0; i < 3; i++) {
    bytes += w.writeLine(json.stringify(json.encode({ id: i, label: i === 1 ? "é\"\n" : `n${i}` })));
  }
  bytes += w.write("tail");
  out.push(`bytes ${bytes}`);
  // data not yet ended is flushed before any other fs call
  const early = fs.readText("out/rows.jsonl");
  out.push(early.kind === "ok" ? `early ${early.value.length}` : "early !");
  const done = w.end();
  out.push(done.kind === "ok" ? `end ${done.value}` : `end !${done.error}`);
  out.push(show(fs.readLines("out/rows.jsonl")));
  // the lines decode as rows
  const lines = fs.readLines("out/rows.jsonl");
  if (lines.kind === "ok") {
    for (const line of lines.value) {
      const row = json.decode<Row>(line);
      out.push(row.kind === "ok" ? `row ${row.value.id} ${row.value.label.length}` : `bad ${row.error}`);
    }
  }
  // append, CRLF, no ending newline, an empty file, missing and outside
  const more = fs.createAppendStream("out/rows.jsonl");
  if (more.kind === "ok") {
    more.value.writeLine("");
    more.value.writeLine("last");
    const closed = more.value.end();
    out.push(closed.kind === "ok" ? `append ${closed.value}` : "append !");
  }
  out.push(show(fs.readLines("out/rows.jsonl")));
  const w_crlf = fs.writeText("out/crlf.txt", "a\r\nb\n\nc");
  out.push(w_crlf.kind);
  out.push(show(fs.readLines("out/crlf.txt")));
  const w_empty = fs.writeText("out/empty.txt", "");
  out.push(w_empty.kind);
  out.push(show(fs.readLines("out/empty.txt")));
  const w_nl = fs.writeText("out/nl.txt", "\n");
  out.push(w_nl.kind);
  out.push(show(fs.readLines("out/nl.txt")));
  out.push(show(fs.readLines("out/missing.txt")));
  out.push(show(fs.readLines("../x")));
  const bad = fs.createWriteStream("../x");
  out.push(bad.kind === "err" ? `create !${bad.error}` : "create ok");
  // a stream that is never ended is flushed when the program ends
  const lost = fs.createWriteStream("out/unended.txt");
  if (lost.kind === "ok") {
    lost.value.writeLine("flushed at exit");
  }
  return { code: 0, stdout: out.join("\n") + "\n", stderr: "" };
}
