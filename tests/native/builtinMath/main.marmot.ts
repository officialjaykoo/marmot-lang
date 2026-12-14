// Cases follow test262 built-ins/Math/* and built-ins/Number/* (float results print as in JS).
// sin, exp, asinh, … are "implementation-approximated" in ECMAScript: the last digit may differ from JS engines.
export function main(cli: Cli): Exit {
  const nan = Number.NaN;
  const inf = Number.POSITIVE_INFINITY;
  const lines: string[] = [
    `consts ${Math.PI} ${Math.E} ${Math.LN2} ${Math.LN10} ${Math.LOG2E} ${Math.LOG10E} ${Math.SQRT2} ${Math.SQRT1_2}`,
    `number ${Number.MAX_SAFE_INTEGER} ${Number.MIN_SAFE_INTEGER} ${Number.EPSILON} ${Number.MAX_VALUE} ${Number.MIN_VALUE} ${inf} ${Number.NEGATIVE_INFINITY} ${nan}`,
    `abs ${Math.abs(-4)} ${Math.abs(4)} ${Math.abs(-2.5)} ${Math.abs(-0.0)} ${Math.abs(Number.NEGATIVE_INFINITY)}`,
    `sign ${Math.sign(-7)} ${Math.sign(0)} ${Math.sign(9)} ${Math.sign(-0.5)} ${Math.sign(nan)} ${Math.sign(-0.0)}`,
    `minmax ${Math.min(3, 1, 2)} ${Math.max(3, 1, 2)} ${Math.min(1.5, -0.0, 0.0)} ${Math.max(-0.0, 0.0)} ${Math.max(1.0, nan)} ${Math.min(nan, 1.0)} ${Math.max(7)}`,
    `round ${Math.round(2.5)} ${Math.round(-2.5)} ${Math.round(-2.6)} ${Math.round(0.49999999999999994)} ${Math.round(-0.4)} ${Math.round(4503599627370495.5)} ${Math.round(nan)}`,
    `floorceil ${Math.floor(-1.5)} ${Math.ceil(-1.5)} ${Math.ceil(-0.5)} ${Math.trunc(-1.7)} ${Math.trunc(1.7)} ${Math.floor(inf)}`,
    `sqrt ${Math.sqrt(2).toFixed(12)} ${Math.sqrt(-1)} ${Math.cbrt(-27).toFixed(12)} ${Math.hypot(3, 4)} ${Math.hypot()} ${Math.hypot(nan, inf)} ${Math.hypot(-0.0)}`,
    `pow ${Math.pow(2, 10)} ${Math.pow(2, -1)} ${Math.pow(1, inf)} ${Math.pow(nan, 0)} ${Math.pow(-8, 1.0 / 3.0)} ${Math.pow(-0.0, -1)} ${Math.pow(-0.0, -2)} ${Math.pow(0.5, -inf)}`,
    `exp ${Math.exp(1).toFixed(12)} ${Math.expm1(-0.0)} ${Math.log(Math.E).toFixed(12)} ${Math.log(0)} ${Math.log(-1)} ${Math.log10(1000).toFixed(12)} ${Math.log2(8).toFixed(12)} ${Math.log1p(-1)}`,
    `trig ${Math.sin(0)} ${Math.cos(Math.PI).toFixed(12)} ${Math.tan(0.5).toFixed(12)} ${Math.asin(2)} ${Math.acos(1)} ${Math.atan(1).toFixed(12)} ${Math.atan2(1, 1).toFixed(12)} ${Math.atan2(-0.0, -1).toFixed(12)}`,
    `hyp ${Math.sinh(1).toFixed(12)} ${Math.cosh(1).toFixed(12)} ${Math.tanh(1).toFixed(12)} ${Math.asinh(0)} ${Math.acosh(1)} ${Math.atanh(0.5).toFixed(12)} ${Math.fround(5.5)} ${Math.fround(5.05)}`,
    `is ${Number.isInteger(5.0)} ${Number.isInteger(5.5)} ${Number.isInteger(inf)} ${Number.isSafeInteger(9007199254740991)} ${Number.isSafeInteger(9007199254740992)} ${Number.isFinite(inf)} ${Number.isFinite(1)} ${Number.isNaN(nan)} ${Number.isNaN(1)}`,
    `toFixed ${(2.5).toFixed(0)} ${(1.005).toFixed(2)} ${(1.45).toFixed(1)} ${(-1.5).toFixed(0)} ${(0.000001).toFixed(7)} ${(123.456).toFixed(10)} ${(1e21).toFixed(2)} ${(-0.0).toFixed(2)} ${nan.toFixed(2)} ${(0.5).toFixed(0)} ${(-0.5).toFixed(0)}`,
    `toString ${(1.0).toString()} ${(0.1 + 0.2).toString()} ${(42).toString()} ${(-7).toString()} ${(1e21).toString()} ${(1e-7).toString()} ${(123e-20).toString()}`,
  ];
  return { code: 0, stdout: `${lines.join("\n")}\n`, stderr: "" };
}
