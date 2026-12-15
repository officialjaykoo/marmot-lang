// Position-based string access on ASCII and non-ASCII text, including strings that grow
// between reads (the UTF-16 index cache must follow the text).
function probe(s: string): string {
  const parts: string[] = [`len ${s.length}`];
  for (let i = -2; i < s.length + 2; i++) {
    parts.push(`${i}:${s.charAt(i)}|${s.at(i) ?? "-"}|${s.codePointAt(i) ?? -1}`);
  }
  parts.push(`${s.slice(1, 4)}|${s.slice(-3)}|${s.substring(5, 2)}|${s.substring(-1, 3)}`);
  return parts.join(" ");
}

export function main(cli: Cli): Exit {
  const lines: string[] = [probe("hello"), probe("héllo 日本!"), probe("")];
  let grow = "ab";
  for (let i = 0; i < 4; i++) {
    lines.push(`${grow.length} ${grow.charAt(grow.length - 1)}`);
    grow += i % 2 === 0 ? "é" : "日";
  }
  lines.push(`${grow.length} ${grow.charAt(grow.length - 1)}`);
  const e = "a😀b";
  lines.push(`${e.length} ${e.slice(1, 3)} ${e.charAt(3)} ${e.codePointAt(1) ?? -1}`);
  return { code: 0, stdout: `${lines.join("\n")}\n`, stderr: "" };
}
