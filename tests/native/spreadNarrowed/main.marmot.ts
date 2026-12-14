type Shape = { kind: "dot"; n: int } | { kind: "pair"; a: string; b: int[] };

// Spreading a union value narrowed to one variant (by `switch` or `if`): the spread reads the
// fields of that variant. When the value has one holder it is updated in place.
function grow(s: Shape, k: int): Shape {
  switch (s.kind) {
    case "dot":
      return { ...s, n: s.n + k };
    case "pair":
      return { ...s, b: [...s.b, k] };
  }
}

function show(s: Shape): string {
  switch (s.kind) {
    case "dot":
      return `dot ${s.n}`;
    case "pair":
      return `pair ${s.a} ${s.b.map((x) => `${x}`).join(",")}`;
  }
}

export function main(cli: Cli): Exit {
  const d: Shape = { kind: "dot", n: 1 };
  const p: Shape = { kind: "pair", a: "é", b: [1] };
  const kept = p;
  const g = grow(grow(p, 2), 3);
  const out = [show(grow(d, 5)), show(d), show(g), show(kept), show(grow(kept, 4))];
  return { code: 0, stdout: `${out.join("\n")}\n`, stderr: "" };
}
