type P = { x: int; y: int };
type Box = { p: P; q: P; n: int };

function pick(b: Box, first: boolean): P {
  return first ? b.p : b.q;
}

function find(limit: int): Box {
  let best: Box = { p: { x: 0, y: 0 }, q: { x: 0, y: 0 }, n: 0 };
  for (let i = 0; i < limit; i++) {
    const cand: Box = { p: { x: i, y: -i }, q: best.p, n: i };
    if (i > 7) {
      return cand;
    }
    if (i % 3 === 0) {
      best = cand;
      continue;
    }
    const unused = { x: i, y: i };
    if (i === 5) {
      break;
    }
  }
  return best;
}

function both(a: boolean, b: boolean): boolean {
  return a && !b || (b && a);
}

export function main(): boolean {
  const b = find(20);
  const c = find(6);
  const p = pick(b, true);
  const q = pick(c, false);
  const keep = { ...c, n: 1 };
  return both(p.x === 3 && q.x === 0, keep.n === 1) && intDiv(-7, 2) === -3 && -7 % 2 === -1;
}
