// charAt / codePointAt on ASCII and wide text, out of range, and results that are changed afterwards
export function main(cli: Cli): Exit {
  let out = "";
  for (const t of ["abc", "héllo", "a€b", ""]) {
    for (const i of [-1, 0, 1, 2, 3, 5]) {
      out += `${JSON.stringify(t.charAt(i))} ${t.codePointAt(i) ?? -1} ${t.codePointAt(i) ?? 0} `;
    }
    out += "\n";
  }
  let c = "abc".charAt(1);
  c += "x";
  c += c;
  const d = "abc".charAt(1);
  let acc = "";
  for (let i = 0; i < 5; i++) {
    let e = "xyz".charAt(i % 3);
    e += String(i);
    acc += e + d;
  }
  out += `${c} ${d} ${acc} ${"abc".charAt(1) === "b"} ${"abc".charAt(1) === d}\n`;
  return { code: 0, stdout: out, stderr: "" };
}
