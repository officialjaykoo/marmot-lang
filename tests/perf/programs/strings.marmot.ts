// String building and scanning: build a 400k-character string, then scan it by position.
export function main(cli: Cli): Exit {
  const words = ["alpha", "beta", "gamma", "delta", "epsilon", "zeta", "eta", "theta"];
  const parts: string[] = [];
  let seed = 7;
  for (let i = 0; i < 70000; i++) {
    seed = (seed * 48271) % 2147483647;
    parts.push(words[seed % 8] ?? "x");
  }
  const text = parts.join(" ");
  let vowels = 0;
  let spaces = 0;
  let sum = 0;
  for (let i = 0; i < text.length; i++) {
    const c = text.charAt(i);
    if (c === "a" || c === "e" || c === "i" || c === "o" || c === "u") vowels++;
    if (c === " ") spaces++;
    sum = (sum + (text.codePointAt(i) ?? 0) * (i % 7)) % 1000000007;
  }
  let acc = "";
  for (let i = 0; i < 20000; i++) {
    acc += (i % 10).toString();
  }
  const out = `length ${text.length}\nvowels ${vowels}\nspaces ${spaces}\nchecksum ${sum}\nacc ${acc.length} ${acc.slice(0, 12)}\n`;
  return { code: 0, stdout: out, stderr: "" };
}
