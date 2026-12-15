// Function values that capture capabilities: effects flow through closures and
// higher-order calls (the effect checker follows them; see docs/rules/05-capabilities.md).

function each(xs: string[], f: (x: string) => void): void {
  for (const x of xs) {
    f(x);
  }
}

function twice(f: () => int): int {
  return f() + f();
}

function logger(log: Log, prefix: string): (msg: string) => void {
  return (msg: string): void => {
    log.info(`${prefix}${msg}`);
  };
}

type Step = { name: string; run: () => int };

export function main(cli: Cli, log: Log, clock: Clock): Exit {
  each(["a", "b"], (x: string): void => {
    log.info(`item ${x}`);
  });
  const warn = (m: string): void => {
    log.warn(m);
  };
  each(["c"], warn);
  const say = logger(log, "> ");
  say("hello");
  const steps: Step[] = [
    { name: "one", run: (): int => 1 },
    {
      name: "two",
      run: (): int => {
        log.info("step two");
        return 2;
      },
    },
  ];
  let total = 0;
  for (const s of steps) {
    total += s.run();
  }
  const t = twice((): int => (clock.nowMs() > 0 ? 1 : 0));
  return { code: 0, stdout: `${total} ${t}\n`, stderr: "" };
}
