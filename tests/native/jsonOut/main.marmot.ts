// `json.toStringPretty`, `json.toWriter` (the same text as `json.toString(json.encode(v))`),
// and the typed accessors `json.asStr` … `json.isNull`.

type Shape = { kind: "dot" } | { kind: "line"; len: number } | { kind: "box"; w: int; h: int };
type Row = {
  id: string;
  n: int;
  x: number;
  ok: boolean;
  tags: string[];
  note: string | undefined;
  price: decimal;
  shape: Shape;
  pair: [int, string];
  counts: Map<string, int>;
  byNum: Map<int, string>;
  nested: Row[];
};

function counts(): Map<string, int> {
  const m = new Map<string, int>();
  m.set("z", 1);
  m.set("10", 2);
  m.set("2", 3);
  m.set("b", 4);
  return m;
}

function byNum(): Map<int, string> {
  const m = new Map<int, string>();
  m.set(3, "c");
  m.set(1, "a");
  return m;
}

function field(j: Json, k: string): Json {
  return json.get(j, k) ?? { kind: "null" };
}

function row(i: int, depth: int): Row {
  return {
    id: `r${i} "q" \n é 😀 \u0001`,
    n: i * 1000003,
    x: i / 4,
    ok: i % 2 === 0,
    tags: i % 3 === 0 ? [] : ["a", "b"],
    note: i % 2 === 0 ? undefined : `note ${i}`,
    price: dec.lit("1.50"),
    shape: i % 3 === 0 ? { kind: "dot" } : i % 3 === 1 ? { kind: "line", len: 2.5 } : { kind: "box", w: i, h: 2 },
    pair: [i, "p"],
    counts: i % 2 === 0 ? new Map<string, int>() : counts(),
    byNum: byNum(),
    nested: depth > 0 ? [row(i + 1, depth - 1)] : [],
  };
}

export function main(cli: Cli, fs: Fs): Exit {
  const out: string[] = [];
  const w = fs.createWriter("out.jsonl");
  if (w.kind === "err") {
    return { code: 1, stdout: w.error, stderr: "" };
  }
  let same = 0;
  let bytes = 0;
  let expected = "";
  for (let i = 0; i < 6; i++) {
    const r = row(i, 2);
    const direct = json.toString(json.encode(r));
    expected += direct + "\n";
    bytes += json.toWriter(w.value, r);
    w.value.writeStr("\n");
    same += 1;
  }
  bytes += json.toWriter(w.value, [1, 2, 3]);
  bytes += json.toWriter(w.value, "plain");
  bytes += json.toWriter(w.value, 1.5);
  w.value.writeLine("");
  expected += `[1,2,3]"plain"1.5\n`;
  const fin = w.value.finish();
  const text = fs.readToString("out.jsonl");
  out.push(`finish ${fin.kind === "ok" ? fin.value : -1} bytes ${bytes} rows ${same}`);
  out.push(`identical ${text.kind === "ok" && text.value === expected}`);
  if (text.kind === "ok") {
    out.push(text.value.split("\n")[0] ?? "");
  }

  const pretty = json.fromStr(`{"a":1,"b":[1,{"c":null},[]],"d":{},"e":"x\\ty","10":true,"2":false}`);
  if (pretty.kind === "ok") {
    out.push(json.toStringPretty(pretty.value));
    out.push(json.toStringPretty(json.encode([1, 2])));
    out.push(json.toStringPretty(json.encode("s")));
    out.push(json.toStringPretty(json.encode(row(1, 0))));
  }

  // any data value straight to text (the compiler encodes it first)
  const r2 = row(2, 1);
  out.push(`direct ${json.toString(r2) === json.toString(json.encode(r2))} ${json.toStringPretty(r2) === json.toStringPretty(json.encode(r2))}`);
  out.push(json.toString([1.5, 2]));
  out.push(json.toString({ b: 1, a: "x" }));

  const j = json.fromStr(`{"name":"marmot","n":3.5,"ok":true,"xs":[1,2],"o":{"k":"v"},"z":null}`);
  if (j.kind === "ok") {
    const name = field(j.value, "name");
    const n = field(j.value, "n");
    const ok = field(j.value, "ok");
    const xs = field(j.value, "xs");
    const o = field(j.value, "o");
    const z = field(j.value, "z");
    out.push(`str ${json.asStr(name) ?? "-"} ${json.asStr(n) ?? "-"}`);
    out.push(`f64 ${json.asF64(n) ?? -1} ${json.asF64(name) ?? -1}`);
    out.push(`bool ${json.asBool(ok) ?? false} ${json.asBool(n) ?? false}`);
    out.push(`array ${json.asArray(xs)?.length ?? -1} ${json.asArray(name)?.length ?? -1}`);
    out.push(`object ${json.asObject(o)?.size ?? -1} ${json.asObject(xs)?.size ?? -1}`);
    out.push(`null ${json.isNull(z)} ${json.isNull(n)}`);
  }
  return { code: 0, stdout: `${out.join("\n")}\n`, stderr: "" };
}
