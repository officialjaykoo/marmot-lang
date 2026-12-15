// Numeric loops: sieve of Eratosthenes to 5M and a floating-point accumulation.
export function main(cli: Cli): Exit {
  const n = 5000000;
  const flags: boolean[] = [];
  for (let i = 0; i < n + 1; i++) flags.push(true);
  let count = 0;
  for (let i = 2; i < n + 1; i++) {
    if (flags[i] ?? false) {
      count++;
      let j = i * 2;
      while (j <= n) {
        flags[j] = false;
        j += i;
      }
    }
  }
  let x = 0.0;
  for (let i = 1; i < 5000001; i++) {
    x += 1 / (i * i);
  }
  const out = `primes ${count}\nbasel ${x.toFixed(9)}\n`;
  return { code: 0, stdout: out, stderr: "" };
}
