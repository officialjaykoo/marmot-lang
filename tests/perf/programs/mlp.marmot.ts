// A small MLP forward pass on a batch: 256 x 784 -> 512 (relu) -> 10, in tensor.* with the
// sizes in the types (a shape mismatch would not compile). Node runs the same functions as
// plain loops (tests/diff/driver.mjs), Go the same arithmetic by hand.
function fill(n: number, seed: number): number[] {
  const t: number[] = [];
  let x = seed;
  for (let i = 0; i < n; i++) {
    x = (x * 16807) % 2147483647;
    t.push(((x % 2001) / 1000 - 1) * 0.05);
  }
  return t;
}

function forward<N extends number>(
  x: Tensor<[N, 784]>,
  w1: Tensor<[784, 512]>,
  b1: Tensor<[1, 512]>,
  w2: Tensor<[512, 10]>,
  b2: Tensor<[1, 10]>,
): Tensor<[N, 10]> {
  const hidden = tensor.relu(tensor.addRow(tensor.matmul(x, w1), b1));
  return tensor.addRow(tensor.matmul(hidden, w2), b2);
}

export function main(cli: Cli): Exit {
  const batch = 256;
  const x = tensor.from(fill(batch * 784, 1), 256, 784);
  const w1 = tensor.from(fill(784 * 512, 2), 784, 512);
  const b1 = tensor.from(fill(512, 3), 1, 512);
  const w2 = tensor.from(fill(512 * 10, 4), 512, 10);
  const b2 = tensor.from(fill(10, 5), 1, 10);
  let logits = forward(x, w1, b1, w2, b2);
  for (let round = 1; round < 4; round++) {
    logits = forward(x, w1, b1, w2, b2);
  }
  const classes = tensor.argmax(logits);
  const counts: number[] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
  for (let i = 0; i < classes.length; i++) {
    const c = classes[i] ?? 0;
    counts[c] = (counts[c] ?? 0) + 1;
  }
  let sum = 0;
  for (let i = 0; i < logits.data.length; i++) sum += logits.data[i] ?? 0;
  const out = `classes ${counts.join(",")}\nsum ${sum.toFixed(9)}\nfirst ${(logits.data[0] ?? 0).toFixed(12)}\n`;
  return { code: 0, stdout: out, stderr: "" };
}
