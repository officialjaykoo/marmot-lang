// split / indexOf / includes / lastIndexOf with multi-byte text, and number-to-string extremes
export function main(cli: Cli): Exit {
  const t = "héllo wörld, 😀 héllo, héllo";
  let out = "";
  for (const p of ["héllo", "ö", "😀", "z", ", ", "lo"]) {
    out += `${p}: ${t.indexOf(p)} ${t.indexOf(p, 5)} ${t.lastIndexOf(p)} ${t.lastIndexOf(p, 10)} ${t.includes(p)} ${t.includes(p, 20)}\n`;
    out += JSON.stringify(t.split(p)) + "\n";
  }
  out += JSON.stringify("aaaa".split("aa")) + JSON.stringify("".split("a")) + JSON.stringify("a,b,,c,".split(",")) + "\n";
  const xs = [9007199254740992, 5e-324, 1.7976931348623157e308, 2 ** 70, 1e21, 1.5e300, 4.35, 0.000001, 1e-7,
    0.1 + 0.2, 100, 1.2345e-5, 2 ** -20, 8.41e21, 5e-7, 9.5367431640625e-7, 1.0000000000000002, 4.9406564584124654e-324];
  for (const x of xs) out += `${x} ${-x} ${String(x)} ${JSON.stringify(x)}\n`;
  return { code: 0, stdout: out, stderr: "" };
}
