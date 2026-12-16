// `s += x` appends in place only when nobody else holds the string
export function main(cli: Cli): Exit {
  let out = "";
  let a = "x";
  const b = a;
  a += "y";
  out += `${a} ${b}\n`;
  let c = "";
  const parts: string[] = [];
  for (let i = 0; i < 6; i++) {
    c += String(i);
    if (i % 2 === 0) parts.push(c);
  }
  out += `${c} ${parts.join("|")}\n`;
  let d = "ab";
  d += d;
  d += d.length;
  const f = () => d + "!";
  d += "z";
  out += `${d} ${f()}\n`;
  let e = "héllo";
  e += "😀";
  e += "w";
  out += `${e} ${e.length} ${e.charAt(1)} ${e.codePointAt(6) ?? -1}\n`;
  let g = "";
  const r = g;
  for (let i = 0; i < 3; i++) g += "é";
  out += `${g} ${g.length} [${r}]\n`;
  return { code: 0, stdout: out, stderr: "" };
}
