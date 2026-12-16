// A sorted map: 500,000 sets with pseudo-random int keys, 500,000 gets, then the entries in key order (BTreeMap).
export function main(cli: Cli): Exit {
  let m = new BTreeMap<int, int>();
  let seed = 7;
  for (let i = 0; i < 500000; i++) {
    seed = (seed * 48271) % 2147483647;
    m.set(seed % 1000000, i);
  }
  let hits = 0;
  for (let i = 0; i < 500000; i++) {
    seed = (seed * 48271) % 2147483647;
    if (m.has(seed % 1000000)) {
      hits += 1;
    }
  }
  let sum = 0;
  let n = 0;
  for (const e of m.entries()) {
    sum += (e[0] % 1000) * (e[1] % 1000) + n;
    n += 1;
  }
  return { code: 0, stdout: `${m.length} ${hits} ${sum}\n`, stderr: "" };
}
