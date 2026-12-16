// BitSet (marmot extra; Node runs it through the shim in driver.mjs): same results in both.
function sieve(n: int): int {
  let flags = new BitSet(n + 1, true);
  let count = 0;
  for (let i = 2; i <= n; i++) {
    if (flags.get(i)) {
      count++;
      for (let j = i * 2; j <= n; j += i) flags.set(j, false);
    }
  }
  return count;
}

export function main(cli: Cli): Exit {
  let a = new BitSet(200, false);
  for (let i = 0; i < 200; i += 3) a.set(i, true);
  const b = a.clone();
  a.set(1, true);
  a.set(0, false);
  let c = new BitSet(65, true);
  c.set(64, false);
  const lines = [
    `${a.length} ${a.countOnes()} ${b.countOnes()} ${a.get(0)} ${b.get(0)} ${a.get(1)} ${b.get(1)}`,
    `${c.countOnes()} ${c.get(63)} ${c.get(64)} ${new BitSet(31, true).countOnes()} ${new BitSet(32, true).countOnes()} ${new BitSet(33, true).countOnes()}`,
    `${sieve(10)} ${sieve(1000)} ${sieve(20000)}`,
  ];
  return { code: 0, stdout: lines.join("\n") + "\n", stderr: "" };
}
