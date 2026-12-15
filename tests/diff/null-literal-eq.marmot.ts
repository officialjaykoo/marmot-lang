function f1(c: string | null): string { return c === "A" ? "yes" : c !== "B" ? "no" : "b"; }
function f2(c: number | null, d: number | null): string { return c === 3 ? "three" : c === d ? "same" : "diff"; }
export function main(cli: Cli): Exit {
  let out = "";
  for (const ch of "a😀é") { out += "[" + ch + "]"; }
  out += f1("A") + f1(null) + f1("B") + f1("C");
  out += f2(3, null) + f2(null, null) + f2(null, 3) + f2(4, 4) + f2(4, 5);
  return { code: 0, stdout: out + "\n", stderr: "" };
}
