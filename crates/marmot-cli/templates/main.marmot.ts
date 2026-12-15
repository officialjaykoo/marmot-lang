// marmot: TS syntax, no async/Promise/npm
// Intent: see intent.md. Tests: main.test.marmot.ts.

export function greet(name: string): string {
  return `Hello, ${name}!`;
}

export function main(cli: Cli): Exit {
  const name = cli.args[0] ?? "world";
  return { code: 0, stdout: `${greet(name)}\n`, stderr: "" };
}
