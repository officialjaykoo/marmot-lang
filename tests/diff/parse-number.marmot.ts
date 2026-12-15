// Number(s), parseInt(s, radix?), parseFloat(s): the same results as Node, including NaN, -0 and rounding
function show(x: number): string {
  return x === 0 && 1 / x < 0 ? "-0" : `${x}`;
}
export function main(cli: Cli): Exit {
  const texts = [
    "", " ", "  42  ", "\t\n7\r", "-5", "+5", "1.5", ".5", "5.", ".", "-.5e1", "1e3", "1E-3", "1e", "1e+",
    "0x1F", "0X1f", "0b101", "0o17", "0x", "-0x10", "0b2", "12abc", "abc", "Infinity", "-Infinity", "+Infinity",
    "infinity", "Infinityx", "NaN", "-0", "0.0", "1_000", "1,5", "9007199254740993", "123456789012345678901234567890",
    "1e400", "-1e400", "1e-400", "0.1", "0.30000000000000004", "1.7976931348623157e308", "5e-324", " 7 ", "﻿8",
    "08", "0 1", "٣",
  ];
  let out = "";
  for (const t of texts) {
    out += `[${t}]: ${show(Number(t))} ${show(parseFloat(t))} ${show(parseInt(t))} ${show(Number.parseFloat(t))}\n`;
  }
  const radixes = [0, 2, 8, 10, 16, 32, 36, 37, 1, -1, 3.9, 16.5, 4294967298, NaN];
  const ints = ["ff", "0xff", "-0xff", "z", "Zz", "101", "12", "9", "0x", "1e3", "  -17", "777777777777777777777", "fffffffffffffffff", "1".repeat(60)];
  for (const t of ints) {
    for (const r of radixes) out += `${show(parseInt(t, r))} `;
    out += `<- [${t}]\n`;
  }
  out += `${show(parseInt("-0"))} ${show(parseInt("-0.5"))} ${show(Number("-0"))} ${show(Number.parseInt("12", 10))}\n`;
  return { code: 0, stdout: out, stderr: "" };
}
