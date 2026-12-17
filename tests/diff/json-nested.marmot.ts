// a Json value inside a record or an array is written as the JSON it holds
type Row = { id: string; payload: Json };

export function main(cli: Cli): Exit {
  const out: Json[] = [];
  out.push(json.encode({ a: 1 }));
  out.push(json.encode("s"));
  out.push(json.encode([1, 2.5, 3]));
  out.push(json.encode({ id: "b", n: 2.5, nested: json.encode({ z: [true] }) }));
  const rows: Row[] = [{ id: "r", payload: json.encode({ n: 2.5, ok: true }) }];
  const lines: string[] = [
    json.toString(json.encode({ items: out })),
    json.toString(out),
    json.toString({ items: out }),
    json.toString(rows),
    json.toString({ one: json.encode({ a: 1 }) }),
    json.toString(json.encode(rows)),
  ];
  return { code: 0, stdout: lines.join("\n") + "\n", stderr: "" };
}
