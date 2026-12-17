// A marmot string is UTF-8: it holds whole characters only. Where TS would make a string with a
// lone UTF-16 surrogate (half of a character past U+FFFF) the program stops with the operation
// and the position, never a silent U+FFFD. Cuts on character boundaries, code points and
// numbers (codePointAt) are fine.

function describe(r: Result<Json, string>): string {
  if (r.kind === "err") return `err ${r.error}`;
  return `ok ${json.toString(r.value)}`;
}

export function main(cli: Cli): Exit {
  const s = "a😀b";
  const op = cli.args.join("");
  let out = "";
  if (op === "") {
    out = [
      s.charAt(0), s.charAt(3), s.at(-1) ?? "?", s.slice(0, 1), s.slice(1, 3), s.slice(3), s.substring(3, 1),
      s.padStart(6, "ab"), s.padEnd(5, "-"), `${s.codePointAt(1) ?? -1}`, `${s.length}`,
      describe(json.fromStr("\"\\ud83d\\ude00\"")), str.chars(s).join("|"),
    ].join(" ");
  }
  if (op === "charAt") out = s.charAt(1);
  if (op === "charAt2") out = s.charAt(2);
  if (op === "at") out = s.at(2) ?? "";
  if (op === "slice") out = s.slice(0, 2);
  if (op === "slice2") out = s.slice(2);
  if (op === "substring") out = s.substring(2, 4);
  if (op === "padStart") out = "x".padStart(2, "😀");
  if (op === "padEnd") out = "ab".padEnd(5, "😀");
  if (op === "jsonLone") out = describe(json.fromStr("[\"x\\ud800y\"]"));
  if (op === "jsonLow") out = describe(json.fromStr("\"\\uDC00\""));
  if (op === "jsonHighThenOther") out = describe(json.fromStr("\"\\ud83d\\u0041\""));
  if (op === "jsonKey") out = describe(json.fromStr("{\"\\ud800\":1}"));
  if (op === "decode") {
    const r = json.decode<string[]>("[\"\\ud83d\"]");
    out = r.kind === "err" ? `err ${r.error}` : "ok";
  }
  return { code: 0, stdout: `${out}\n`, stderr: "" };
}
