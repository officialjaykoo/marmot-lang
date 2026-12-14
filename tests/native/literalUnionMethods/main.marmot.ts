// A union of string literals is a string: it has the string methods and `.length` (as in TS).
type Mode = "on" | "off";

function pick(b: boolean): Mode {
  return b ? "on" : "off";
}

export function main(cli: Cli): Exit {
  const m = pick(cli.args.length > 0);
  const parts = (cli.args.length > 0 ? "ß,x" : "한글,y").split(",");
  const out = [
    `${m.length} ${m.toUpperCase()} ${m.at(0).kind} ${m.padStart(4, "*")} ${m.startsWith("o")}`,
    `${parts.length} ${parts.join("|")} ${(cli.args.length > 0 ? "ab" : "cde").length}`,
  ];
  return { code: 0, stdout: `${out.join("\n")}\n`, stderr: "" };
}
