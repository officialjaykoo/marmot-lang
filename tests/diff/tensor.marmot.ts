// tensor.* (docs/builtins/tensor.md): matrices with sizes in the type. The driver defines the
// same functions for Node; the output is Node's.
function layer<N extends number>(x: Tensor<[N, 4]>, w: Tensor<[4, 3]>, b: Tensor<[1, 3]>): Tensor<[N, 3]> {
  return tensor.relu(tensor.addRow(tensor.matmul(x, w), b));
}

function firstRow(x: Tensor<[1, 4]>): number {
  return tensor.get(x, 0, 0);
}

function mean<S>(t: Tensor<S>): number {
  return tensor.sum(t) / t.data.length;
}

export function main(cli: Cli): Exit {
  const w = tensor.from([1, -1, 0.5, 0, 2, -2, 1, 1, 1, 0.25, 0.5, 3], 4, 3);
  const b = tensor.from([0.5, 0, -1], 1, 3);
  const x = tensor.from([1, 2, 3, 4, -1, 0, 1, 2], 2, 4);
  const y = layer(x, w, b);
  const n = cli.args.length + 1; // a size the checker cannot see
  const row = tensor.from([9, 8, 7, 6], n, 4);
  const out = layer(row, w, b);
  const t = tensor.transpose(y);
  const both: Tensor<[3, 2]> = tensor.add(t, tensor.scale(t, 0.5));
  const diff = tensor.sub(both, t);
  const prod = tensor.mul(diff, t);
  const lines = [
    `y ${y.data.join()} shape ${y.shape.join()}`,
    `argmax ${tensor.argmax(y).join()} sum ${tensor.sum(y)}`,
    `first ${firstRow(row)} out ${out.data.join()}`,
    `t ${t.data.join()} shape ${t.shape.join()}`,
    `both ${both.data.join()} prod ${prod.data.join()}`,
    `mean ${mean(both)} get ${tensor.get(both, 2, 1)}`,
  ];
  return { code: 0, stdout: `${lines.join("\n")}\n`, stderr: "" };
}
