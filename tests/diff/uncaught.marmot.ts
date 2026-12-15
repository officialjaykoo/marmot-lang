// An exception nothing catches: no output from main, exit code 1 (as Node).

class Invalid extends Error {}

function parse(s: string): number {
  if (s === "") {
    throw new Invalid("empty input");
  }
  return s.length;
}

export function main(cli: Cli): Exit {
  const n = parse("abc") + parse("");
  return { code: 0, stdout: `${n}\n`, stderr: "" };
}
