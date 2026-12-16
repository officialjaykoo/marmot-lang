// `fs.jsonLines<T>(path)`: one line decoded as T at a time.

type Row = { id: int; tags: string[]; note?: string };

function show(r: Result<Row, string>): string {
  return r.kind === "ok" ? `ok ${r.value.id} ${r.value.tags.join("+")} ${r.value.note ?? "-"}` : `err ${r.error}`;
}

export function main(cli: Cli, fs: Fs): Exit {
  const out: string[] = [];
  const text = [
    `{"id":1,"tags":["a","b"]}`,
    ``,
    `{"id":2,"tags":[],"note":"hi"}`,
    `not json`,
    `{"id":"x","tags":[]}`,
    `   `,
    `{"id":3,"tags":["z"]}\r`,
    ``,
  ].join("\n");
  const w = fs.writeString("rows.jsonl", text);
  const r = fs.jsonLines<Row>("rows.jsonl");
  if (r.kind === "err") {
    return { code: 1, stdout: "", stderr: r.error };
  }
  const lines = r.value;
  for (let i = 0; i < 10; i++) {
    const x = lines.next();
    if (x === undefined) {
      out.push("end");
      break;
    }
    out.push(show(x));
  }
  const after = lines.next();
  out.push(`${after === undefined}`);
  const missing = fs.jsonLines<Row>("nope.jsonl");
  out.push(missing.kind === "err" ? missing.error : "opened");
  const empty = fs.writeString("empty.jsonl", "");
  const e = fs.jsonLines<int>("empty.jsonl");
  if (e.kind === "ok") {
    out.push(`${e.value.next() === undefined}`);
  }
  return { code: 0, stdout: out.join("\n") + "\n", stderr: "" };
}
