type Line = { price: decimal; qty: int };

function lineTotal(l: Line): decimal {
  return dec.mul(l.price, dec.fromInt(l.qty));
}

export function main(): int {
  const a = 0.1 + 0.2;
  const b = toFloat(7) / 2.0;
  const c = -1.5e-7 * 3.0;
  const big = 1e21 * 10.0;
  const r = 7.5 % 2.0;
  const parsed = unwrapOr(str.toFloat("2.5e3"), 0.0);
  const bad = str.toFloat("12abc");
  const lines: Line[] = [{ price: dec.lit("19.99"), qty: 3 }, { price: dec.lit("0.015"), qty: 200 }];
  let sum = dec.fromInt(0);
  for (const l of lines) {
    sum = dec.add(sum, lineTotal(l));
  }
  const neg = dec.sub(dec.lit("1.00"), dec.lit("2.5"));
  const p = dec.parse("-0.50");
  let ps = "none";
  if (p.kind === "some") {
    ps = dec.toString(p.value);
  }
  const text = `${a} ${b} ${c} ${big} ${r} ${parsed} ${bad.kind} ${dec.toString(sum)} ${dec.toString(neg)} ${ps} ${dec.cmp(sum, neg)} ${a > 0.3} ${a === 0.30000000000000004} ${str.fromFloat(1.0 / 3.0)} ${-0.0} ${unwrapOr(floatToInt(3.0), -1)} ${unwrapOr(floatToInt(3.5), -1)}`;
  const parts = text.split(" ");
  let out = 0;
  for (const s of parts) {
    out = out * 31 + str.charCount(s);
    out = out % 1000000007;
  }
  return out;
}
