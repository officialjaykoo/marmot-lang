function pick(op: string, a: int, b: int): int {
  if (op === "add") {
    return a + b;
  }
  if (op === "sub") {
    return -a - b;
  }
  if (op === "mul") {
    return a * b;
  }
  if (op === "neg") {
    return -(-a - 1);
  }
  if (op === "div") {
    return intDiv(-a - 1, -1);
  }
  return a % -1 + b;
}

export function main(cli: Cli): Exit {
  const r = pick(unwrapOr(cli.args[0], ""), 9223372036854775807, 2);
  return { code: 0, stdout: `${r}\n`, stderr: "" };
}
