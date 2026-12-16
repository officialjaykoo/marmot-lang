// Sieve of Eratosthenes to 200M on a BitSet (1 bit per number).
export function main(cli: Cli): Exit {
  const n = 200000000;
  let flags = new BitSet(n + 1, true);
  let count = 0;
  for (let i = 2; i <= n; i++) {
    if (flags.get(i)) {
      count++;
      for (let j = i * 2; j <= n; j += i) flags.set(j, false);
    }
  }
  return { code: 0, stdout: `primes ${count}\n`, stderr: "" };
}
