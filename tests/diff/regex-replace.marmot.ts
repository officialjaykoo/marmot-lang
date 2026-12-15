export function main(cli: Cli): Exit {
  const t = (s: string): string => s.replace(/\/+$/, "") + "|" + s.replace(/a/g, "<$&>") + "|" + s.replace(/(b)(c)?/, "$2$1$$") + "|" + s.replaceAll(/\s+/g, " ") + "|" + s.replace(/x*/g, "-") + "|" + s.replace(/(a)/g, "$1$1[$`]");
  let out = "";
  for (const s of ["a/b///", "banana bc  x", "", "abc"]) { out += t(s) + "\n"; }
  return { code: 0, stdout: out, stderr: "" };
}
