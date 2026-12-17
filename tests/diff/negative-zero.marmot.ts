// `-0` literals and constant expressions that are -0 in TS keep their sign (an `int` has no
// -0, so such a value is a `number`): arrays that mix them with integers, `let`, unary minus
// on a 0 literal, `0 * -1`, `-4 % 2`, and what shows the sign: 1 / x, JSON.stringify, String.
function show(x: number): string {
  return x === 0 && 1 / x < 0 ? "-0" : `${x}`;
}

function inverse(x: number): string {
  return `${1 / x}`;
}

export function main(cli: Cli): Exit {
  const a = [-0, 1, 2];
  const b = [0, -0];
  const c = [1, -0, 2.5];
  const x = -0;
  let y = -0;
  const z = -(0);
  const m = 0 * -1;
  const r = -4 % 2;
  const sum = -0 + 0;
  const prod = -0 * 5;
  const lines = [
    a.map((v) => show(v)).join(","),
    b.map((v) => show(v)).join(","),
    c.map((v) => show(v)).join(","),
    show(x),
    show(y),
    show(z),
    show(m),
    show(r),
    show(sum),
    show(prod),
    show(a[0] ?? 9),
    show(b[1] ?? 9),
    inverse(a[0] ?? 9),
    inverse(x),
    inverse(m),
    inverse(r),
    JSON.stringify(a),
    JSON.stringify(x),
    JSON.stringify(m),
    `${x} ${y} ${a[0] ?? 9} ${-0}`,
    String(-0),
    String(x),
  ];
  y = y + 0;
  lines.push(show(y));
  const nested = [[-0, 1], [2, -0]];
  lines.push(nested.map((row) => row.map((v) => show(v)).join(",")).join(";"));
  return { code: 0, stdout: `${lines.join("\n")}\n`, stderr: "" };
}
