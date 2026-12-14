type Point = { x: int; y: int };
type Seg = { a: Point; b: Point; tag: int };

const BASE = 10;

function add(p: Point, q: Point): Point {
  return { x: p.x + q.x, y: p.y + q.y };
}

function len2(s: Seg): int {
  const dx = s.b.x - s.a.x;
  const dy = s.b.y - s.a.y;
  return dx * dx + dy * dy;
}

function collatz(n: int): int {
  let steps = 0;
  let x = n;
  for (let i = 0; i < 1000; i++) {
    if (x === 1) {
      break;
    }
    if (x % 2 === 0) {
      x = intDiv(x, 2);
    } else {
      x = 3 * x + 1;
    }
    steps += 1;
  }
  return steps;
}

export function main(): int {
  let p: Point = { x: 1, y: 2 };
  let total = 0;
  for (let i = 0; i < 100; i++) {
    p = add(p, { x: i, y: BASE });
    const s: Seg = { a: p, b: add(p, { x: 3, y: 4 }), tag: i };
    const t = { ...s, tag: s.tag + 1 };
    total += len2(t) + (t.tag > 50 ? 1 : 0);
    if (i === 70 && total < 0) {
      continue;
    }
  }
  return total + collatz(27) + p.x + p.y;
}
