// UTF-16 units as in TS: split(""), replaceAll("", …) and regexes (no flags, so JS matches
// UTF-16 units) agree with TS; where TS would cut a character past U+FFFF into two lone
// surrogates (a marmot string cannot hold one), the program stops instead of differing.

function show(xs: string[]): string {
  return `${xs.length}:${xs.join("|")}`;
}

export function main(cli: Cli): Exit {
  const lines = [
    show("abc".split("")),
    show("héllo wörld".split("")),
    show("".split("")),
    "ab".replaceAll("", "-"),
    "ab".replaceAll("", "[$`|$'|$&|$$]"),
    show("a1b22c".split(/\d+/)),
    show("a,b;c".split(/([,;])/)),
    show("abc".split(/(?:)/)),
    show("ab😀c".split(/c/)),
    show("😀x😀".split(/x/)),
    `${/^.$/.test("😀")} ${/^..$/.test("😀")} ${/😀/.test("a😀b")} ${/^[^a]+$/.test("😀")}`,
    `${/^\S$/.test("é")} ${/^.$/.test("é")} ${/b/.test("😀b")}`,
    // (`\😀`: identity escape of the first half; spec and V8 say true, JavaScriptCore says false)
    `${/^😀+$/.test("😀😀")} ${/^[😀]{2}$/.test("😀")} ${/^[😀]$/.test("😀")} ${/^\😀$/.test("😀")}`,
    // str.compare is TS's `<` order (UTF-16 units): "😀" (D83D …) sorts before "！" (FF01)
    `${str.compare("😀", "！")} ${str.compare("！", "😀")} ${str.compare("a", "a")} ${["！", "😀", "a"].toSorted().join("")}`,
  ];
  let out = `${lines.join("\n")}\n`;
  if (cli.args.join("") === "split") {
    out = `${out}${show("a😀".split(""))}\n`;
  }
  if (cli.args.join("") === "regex") {
    out = `${out}${show("a😀".split(/(?:)/))}\n`;
  }
  return { code: 0, stdout: out, stderr: "" };
}
