function pick(op: string, a: int, b: int): int {
  if (op === "add") {
    return a + b;
  }
  if (op === "sub") {
    return -a - b - b;
  }
  if (op === "mul") {
    return a * b;
  }
  if (op === "neg") {
    return -(-a - b);
  }
  if (op === "div") {
    return intDiv(-a - b, -1);
  }
  return a % -1 + b;
}

export function main(cli: Cli): Exit {
  // 2^62: a double, so TS holds it exactly; the results leave the 64-bit range
  const r = pick(unwrapOr(cli.args[0], ""), 4611686018427387904, 4611686018427387904);
  return { code: 0, stdout: `${r}\n`, stderr: "" };
}
