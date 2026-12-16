// A queue of 3,000,000 steps: take the front, push a new element at the back (VecDeque).
export function main(cli: Cli): Exit {
  let q = new VecDeque<int>();
  for (let i = 0; i < 1000; i++) {
    q.pushBack(i);
  }
  let sum = 0;
  for (let i = 0; i < 3000000; i++) {
    const x = q.front() ?? 0;
    q.popFront();
    sum += x % 1000;
    q.pushBack((x * 31 + 7) % 1000003);
    if (i % 4 === 0) {
      q.pushBack(x % 977);
    }
  }
  return { code: 0, stdout: `${sum} ${q.length}\n`, stderr: "" };
}
