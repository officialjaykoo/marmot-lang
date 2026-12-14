// `marmot fix` input: TS habits the checker refuses, each with an exact edit (expected result:
// after.marmot.ts, which passes the check). Test: crates/marmot-cli/tests/fix_command.rs.
var LIMIT = 3;
type P = { x: int };
type Q = { p: P; n: int };
type R = { q: Q };

function avg(total: int, count: int): float {
  return total / count;
}

function deep(r: R): R {
  const s = { ...r };
  s.q.p.x = LIMIT;
  return s;
}

export function report(a: int, x: float, name: string | null, q: Q, ys: int[], m: Map<string, int>): string {
  var b = a;
  let t = 0;
  ys.forEach((y) => {
    if (y > 0) {
      t += y;
    }
  });
  m.forEach((v, k) => t += v);
  const c = { ...q };
  c.p.x = 5;
  const zs = ys;
  zs.push(b);
  if (b == 2 || a != 9007199254740993) {
    return String((a + 1) * x);
  }
  return `${avg(t, c.p.x)} ${zs.length} ${unwrapOr(name, "-")} ${deep({ q }).q.p.x}`;
}
