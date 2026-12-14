const square = (x: number): number => x * x;

const label = (n: number): string => {
  if (n > 10) {
    return "big";
  }
  return "small";
};

function total(xs: number[]): number {
  function add(a: number, b: number): number {
    return a + b;
  }
  const twice = (v: number): number => add(v, v);
  let t = 0;
  for (const x of xs) {
    t = add(t, twice(x));
  }
  return t;
}

export function main(cli: Cli): Exit {
  const lines = [`${square(3)} ${label(square(4))} ${label(2)} ${total([1, 2, 3])}`];
  return { code: 0, stdout: lines.join("\n") + "\n", stderr: "" };
}
