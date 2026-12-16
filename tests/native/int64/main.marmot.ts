// int is stored in 64 bits, but holds only numbers TS (a double) holds exactly: every integer
// up to 2^53, and beyond it the doubles (2^60, -2^63 …). A result TS would round stops the
// program; beyond 2^53 an int prints as TS prints the number.
export function main(cli: Cli): Exit {
  const safe = 9007199254740991;
  const two53 = 9007199254740992;
  const p60 = 1152921504606846976;
  const min = -9223372036854775808;
  if (cli.args.length > 0) {
    // TS: 9007199254740992 (rounded)
    return { code: 0, stdout: `${two53 + 1}\n`, stderr: "" };
  }
  const s = "a한😀";
  const out = [
    `${safe + 1} ${two53 + 2} ${p60} ${min} ${p60 * 4} ${-p60}`,
    `${intDiv(p60, 2)} ${intDiv(min, 2)} ${min % -1} ${safe % 10} ${-safe}`,
    `${str.fromInt(p60 * 2)} ${0x1000000000000000 === p60} ${p60.toString()}`,
    `${unwrapOr(toInt("9007199254740992"), 0)} ${toInt("9007199254740993").kind} ${unwrapOr(toInt("-9223372036854775808"), 0)} ${toInt("9223372036854775808").kind}`,
    `${unwrapOr(floatToInt(9007199254740992.0), 0)} ${unwrapOr(floatToInt(-9223372036854775808.0), 0)} ${floatToInt(9223372036854775808.0).kind}`,
    `${toFloat(safe)} ${toFloat(p60)}`,
    `${s.length} ${str.charCount(s)} ${"".length} ${"abc".length}`,
    json.toString(json.encode({ big: p60, small: 42 })),
  ];
  return { code: 0, stdout: `${out.join("\n")}\n`, stderr: "" };
}
