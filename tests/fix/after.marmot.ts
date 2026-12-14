// `marmot fix` input: TS habits the checker refuses, each with an exact edit (expected result:
// after.marmot.ts, which passes the check). Test: crates/marmot-cli/tests/fix_command.rs.
const LIMIT = 3;
type P = { x: int };
type Q = { p: P; n: int };
type R = { q: Q };

function avg(total: int, count: int): float {
  return toFloat(total) / toFloat(count);
}

function deep(r: R): R {
  const s = { ...r };
  s.q = { ...s.q, p: { ...s.q.p, x: LIMIT } };
  return s;
}

export function report(a: int, x: float, name: Option<string>, q: Q, ys: int[], m: Map<string, int>): string {
  let b = a;
  let t = 0;
  for (const y of ys) {
    if (y > 0) {
      t += y;
    }
  }
  for (const [k, v] of m) { t += v; }
  const c = { ...q };
  c.p = { ...c.p, x: 5 };
  const zs = [...ys];
  zs.push(b);
  if (b === 2 || a !== 9007199254740992) {
    return `${(toFloat(a + 1)) * x}`;
  }
  return `${avg(t, c.p.x)} ${zs.length} ${unwrapOr(name, "-")} ${deep({ q }).q.p.x}`;
}
