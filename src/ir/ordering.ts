/**
 * The one string order used everywhere the compiler sorts (docs/spec/06-self-hosting.md S0.2):
 * Unicode code point order, which equals UTF-8 byte order. It never depends on the locale, so every
 * compiler stage (and a self-hosted compiler) produces the same output bytes.
 */
export function compareCodePoints(a: string, b: string): number {
  let i = 0;
  let j = 0;
  while (i < a.length && j < b.length) {
    const ca = a.codePointAt(i) ?? 0;
    const cb = b.codePointAt(j) ?? 0;
    if (ca !== cb) {
      return ca < cb ? -1 : 1;
    }
    i += ca > 0xffff ? 2 : 1;
    j += cb > 0xffff ? 2 : 1;
  }
  if (i < a.length) {
    return 1;
  }
  return j < b.length ? -1 : 0;
}
