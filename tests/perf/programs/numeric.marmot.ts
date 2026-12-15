// Numeric loops: sieve of Eratosthenes to 5M and a floating-point accumulation.
export function main(cli: Cli): Exit {
  const n = 5000000;
  const flags: boolean[] = [];
  for (let i = 0; i <= n; i++) flags.push(true);
  let count = 0;
  for (let i = 2; i <= n; i++) {
    if (flags[i]) {
      count++;
      for (let j = i * 2; j <= n; j += i) flags[j] = false;
    }
  }
  let x = 0.0;
  for (let i = 1; i <= 5000000; i++) {
    x += 1 / (i * i);
  }
  const out = `primes ${count}\nbasel ${x.toFixed(9)}\n`;
  return { code: 0, stdout: out, stderr: "" };
}
