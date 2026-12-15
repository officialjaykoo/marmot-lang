// flat(depth) with a literal depth: the same results as Node
export function main(cli: Cli): Exit {
  const a: number[][] = [[1, 2], [], [3]];
  const b: number[][][] = [[[1], [2, 3]], [[4]], []];
  const c: number[][][][] = [[[[1, 2]], [[3]]], [[[4]]]];
  let out = `${a.flat(0).length} ${a.flat(1).join(",")} ${a.flat().join(",")}\n`;
  out += `${b.flat(0).length} ${b.flat(1).length} ${b.flat(2).join(",")} ${b.flat(1).flat().join("/")}\n`;
  out += `${c.flat(3).join(",")} ${c.flat(2).length} ${c.flat(2).flat().join(";")}\n`;
  return { code: 0, stdout: out, stderr: "" };
}
