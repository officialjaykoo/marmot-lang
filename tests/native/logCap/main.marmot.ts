function total(xs: int[], log: Log): int {
  const sum = xs.reduce((acc, x) => acc + x, 0);
  if (sum > 10) {
    log.warn(`large total ${sum}`);
  }
  return sum;
}

export function main(cli: Cli, log: Log): Exit {
  log.info("start");
  const a = total([1, 2], log);
  const b = total([5, 6, 7], log);
  log.error("done with errors: 0");
  return { code: 0, stdout: `${a} ${b}\n`, stderr: "" };
}
