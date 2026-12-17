type Row = { id: string; payload: Json };

export function main(cli: Cli, fs: Fs): Exit {
  const out: Json[] = [];
  out.push(json.encode({ a: 1 }));
  out.push(json.encode("s"));
  out.push(json.encode([1, 2]));
  const j = json.encode({ items: out });
  const rows: Row[] = [{ id: "r", payload: json.encode({ n: 2.5, ok: true }) }];
  const m: Map<string, Json> = map.empty();
  m.set("k", json.encode({ z: [1] }));
  const maybe: Json | null = json.encode({ q: 1 });
  const lines: string[] = [
    json.toString(j),
    json.toString(out),
    json.toString({ items: out }),
    json.toString(rows),
    json.toString(m),
    json.toString({ one: json.encode({ a: 1 }) }),
    json.toString(maybe),
    json.toStringPretty(json.encode({ items: out })),
  ];
  const w = fs.createWriter("out.jsonl");
  if (w.kind === "ok") {
    json.toWriter(w.value, { items: out, rows });
    const fin = w.value.finish();
    lines.push(fin.kind === "ok" ? "finished" : "finish failed");
    const back2 = fs.readToString("out.jsonl");
    lines.push(back2.kind === "ok" ? back2.value : "read failed");
  }
  const back = json.decode<Row[]>(json.toString(rows));
  lines.push(back.kind === "ok" ? json.toString(back.value) : "decode failed");
  return { code: 0, stdout: lines.join("\n") + "\n", stderr: "" };
}
