export function main(cli: Cli): Exit {
  const big = 9007199254740993;
  const max = 9223372036854775807;
  const min = -9223372036854775808;
  const s = "a한😀";
  const out = [
    `${big + 1} ${max} ${min} ${max - 1 + 1} ${min + 1 - 1}`,
    `${intDiv(max, 2)} ${intDiv(min, 2)} ${min % -1} ${max % 10} ${-max}`,
    `${str.fromInt(big * 2)} ${0x7fffffffffffffff === max}`,
    `${unwrapOr(toInt("9223372036854775807"), 0)} ${unwrapOr(toInt("-9223372036854775808"), 0)} ${toInt("9223372036854775808").kind}`,
    `${unwrapOr(floatToInt(9007199254740992.0), 0)} ${unwrapOr(floatToInt(-9223372036854775808.0), 0)} ${floatToInt(9223372036854775808.0).kind}`,
    `${toFloat(big)} ${toFloat(max)}`,
    `${s.length} ${str.len(s)} ${"".length} ${"abc".length}`,
    json.stringify(json.encode({ big, small: 42 })),
  ];
  return { code: 0, stdout: `${out.join("\n")}\n`, stderr: "" };
}
