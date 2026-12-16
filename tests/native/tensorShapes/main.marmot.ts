// Tensor shapes: static sizes, a symbolic size (N), and a size only known when the program
// runs, which is checked where the type fixes it. With an argument the last check fails.
function layer<N extends number>(x: Tensor<[N, 4]>, w: Tensor<[4, 3]>): Tensor<[N, 3]> {
  return tensor.relu(tensor.matmul(x, w));
}

function firstRow(x: Tensor<[1, 4]>): number {
  return tensor.get(x, 0, 3);
}

export function main(cli: Cli): Exit {
  const w = tensor.from([1, -1, 0.5, 0, 2, -2, 1, 1, 1, 0.25, 0.5, 3], 4, 3);
  const rows = 1 + cli.args.length;
  const x = tensor.from([1, 2, 3, 4, 5, 6, 7, 8], 2, 4);
  const lines = [`layer ${layer(x, w).data.join()}`];
  lines.push(`row ${firstRow(tensor.zeros(rows, 4))}`);
  return { code: 0, stdout: `${lines.join("\n")}\n`, stderr: "" };
}
