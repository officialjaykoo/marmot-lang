export function main(cli: Cli): Exit {
  const n = 7;
  const x = 2.75;
  let flags = 0;
  flags |= 4;
  flags |= 1;
  flags ^= 5;
  let p = 2;
  p **= 10;
  let s: string | undefined = undefined;
  s ??= "set";
  const words = ["pear", "apple", "fig"];
  let first = words[0] ?? "";
  for (const w of words) {
    if (w < first) {
      first = w;
    }
  }
  const lines = [
    `${n & 3} ${n | 8} ${n ^ 1} ${n << 2} ${-n >> 1} ${-n >>> 28} ${~n} ${x | 0} ${2 ** 0.5}`,
    `${4294967296 | 0} ${2147483648 | 0} ${1.5e10 & 255} ${flags} ${p} ${s}`,
    "n = " + n + ", x = " + x + ", ok " + (n > 3),
    `${first} ${"b" > "a"} ${"B" < "a"}`,
  ];
  return { code: 0, stdout: lines.join("\n") + "\n", stderr: "" };
}
