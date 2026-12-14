// dec.mul adds the factors' decimal places, so repeated multiplication grows the scale until it
// passes 38 digits and stops; dec.round(d, places) keeps it fixed (a half goes away from zero).

function r(text: string, places: int): string {
  const d = dec.parse(text);
  return d.kind === "some" ? dec.toString(dec.round(d.value, places)) : "bad";
}

export function main(cli: Cli): Exit {
  const cases = [
    r("2.345", 2), r("-2.345", 2), r("2.344", 2), r("-2.344", 2), r("1.5", 0), r("-0.5", 0),
    r("0.4", 0), r("2.5", 0), r("1.5", 3), r("-7", 2), r("0.005", 2), r("99.995", 2),
  ];
  // 40 years at 5%, rounded to cents each year
  let balance = dec.lit("100.00");
  for (let year = 0; year < 40; year++) {
    balance = dec.round(dec.mul(balance, dec.lit("1.05")), 2);
  }
  let out = `${cases.join(" ")}\n${dec.toString(balance)}\n`;
  if (cli.args.join("") === "grow") {
    let x = dec.lit("100.00");
    for (let year = 0; year < 40; year++) {
      x = dec.mul(x, dec.lit("1.05"));
    }
    out = `${out}${dec.toString(x)}\n`;
  }
  if (cli.args.join("") === "places") {
    out = `${out}${r("1", 39)}\n`;
  }
  return { code: 0, stdout: out, stderr: "" };
}
