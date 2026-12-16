// A priority queue: 1,000,000 pushes with pseudo-random keys, then 1,000,000 pops (largest key first).
export function main(cli: Cli): Exit {
  let h = new BinaryHeap<int>();
  let seed = 7;
  for (let i = 0; i < 1000000; i++) {
    seed = (seed * 48271) % 2147483647;
    h.push(seed % 100000, i);
  }
  let sum = 0;
  for (let i = 0; i < 1000000; i++) {
    const t = h.peek();
    h.pop();
    if (t !== undefined) {
      sum += t[0] * ((i % 7) + 1);
    }
  }
  return { code: 0, stdout: `${sum} ${h.length}\n`, stderr: "" };
}
