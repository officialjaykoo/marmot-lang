// Numbers that must agree with TS exactly (found by review): intDiv is TS's Math.trunc(a / b)
// in doubles, floats print the even digit on a tie, json.decode refuses an int TS would round,
// and a loop counter or range past 2^53 stops (TS's `i++` would stay put forever).

function show(r: Result<int, string>): string {
  return r.kind === "ok" ? `ok ${r.value}` : `err ${r.error}`;
}

export function main(cli: Cli): Exit {
  const lines = [
    `${intDiv(18014398509481988, 3)} ${intDiv(-18014398509481988, 3)} ${intDiv(7, 2)} ${intDiv(-7, 2)} ${intDiv(9007199254740991, 2)}`,
    `${1000000000000000.25} ${1000000000000000.75} ${999999999999999.875} ${4503599627370496.5} ${0.1 + 0.2}`,
    json.stringify(json.encode([1000000000000000.25, 2.5e-7, 1e21])),
    show(json.decode<int>("9007199254740993")),
    show(json.decode<int>("9007199254740992")),
    show(json.decode<int>("42.0")),
    show(json.decode<int>("1.5")),
    `${range(9007199254740990, 9007199254740992).length}`,
  ];
  let out = `${lines.join("\n")}\n`;
  if (cli.args.join("") === "for") {
    let t = 0;
    for (let i = 9007199254740990; i < 9007199254740994; i++) {
      t += 1;
    }
    out = `${out}${t}\n`;
  }
  if (cli.args.join("") === "range") {
    out = `${out}${range(9007199254740990, 9007199254740994).length}\n`;
  }
  return { code: 0, stdout: out, stderr: "" };
}
