// BitSet: new, get, set (a statement on a local), countOnes, length, clone, value semantics.
function countPrimes(n: int): int {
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

function lit(a: BitSet): string {
  let s = "";
  for (let i = 0; i < a.length; i++) s += a.get(i) ? "1" : "0";
  return s;
}

function flip(a: BitSet, i: int): BitSet {
  let b = a.clone();
  b.set(i, !b.get(i));
  return b;
}

export function main(cli: Cli): Exit {
  let a = new BitSet(130, false);
  a.set(0, true);
  a.set(64, true);
  a.set(129, true);
  const b = a.clone();
  a.set(5, true);
  let c = new BitSet(70, true);
  c.set(69, false);
  const d = flip(b, 1);
  const out = [
    `${a.length} ${a.get(5)} ${b.get(5)} ${a.countOnes()} ${b.countOnes()}`,
    `${c.countOnes()} ${c.get(69)} ${c.get(68)} ${new BitSet(3).countOnes()} ${new BitSet(0).countOnes()}`,
    `${lit(d).slice(0, 8)} ${d.countOnes()} ${b.countOnes()}`,
    `primes ${countPrimes(1000)} ${countPrimes(100000)}`,
  ];
  if (cli.args[0] === "outside") {
    a.set(130, true);
  }
  return { code: 0, stdout: out.join("\n") + "\n", stderr: "" };
}
