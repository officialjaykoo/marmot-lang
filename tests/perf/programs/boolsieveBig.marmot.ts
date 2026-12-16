// Sieve of Eratosthenes to 200M on a boolean[] (1 byte per number), the BitSet comparison.
export function main(cli: Cli): Exit {
  const n = 200000000;
  const flags: boolean[] = [];
  for (let i = 0; i <= n; i++) flags.push(true);
  let count = 0;
  for (let i = 2; i <= n; i++) {
    if (flags[i]) {
      count++;
      for (let j = i * 2; j <= n; j += i) flags[j] = false;
    }
  }
  return { code: 0, stdout: `primes ${count}\n`, stderr: "" };
}
