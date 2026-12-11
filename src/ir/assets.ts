// M15 (docs/spec/06-self-hosting.md G6): embedded text assets. A file `assets/<name>` is read in
// expressions as `asset.text('<name>')`; the name must be a string literal so the set of embedded
// assets is known when the project is compiled.

/** `asset.text(` as a library call. */
export const ASSET_CALL = /(?<![\w.$])asset\.text\s*\(/g;

/** A literal argument right after `asset.text(`: one quoted name without escapes, then `)`. */
const LITERAL_ARG = /^\s*(['"])([^'"\\]*)\1\s*\)/;

export interface AssetCall {
  /** The literal name, or null when the argument is not one string literal. */
  name: string | null;
}

/** Every `asset.text(...)` call in an expression text. */
export function findAssetCalls(text: string): AssetCall[] {
  const calls: AssetCall[] = [];
  for (const match of text.matchAll(ASSET_CALL)) {
    const rest = text.slice((match.index ?? 0) + match[0].length);
    const literal = LITERAL_ARG.exec(rest);
    calls.push({ name: literal ? (literal[2] ?? "") : null });
  }
  return calls;
}

/** Every string value inside a parsed document (work list, no recursion). */
export function collectStrings(value: unknown): string[] {
  const out: string[] = [];
  const work: unknown[] = [value];
  while (work.length > 0) {
    const current = work.pop();
    if (typeof current === "string") {
      out.push(current);
    } else if (Array.isArray(current)) {
      for (let i = current.length - 1; i >= 0; i -= 1) {
        work.push(current[i]);
      }
    } else if (typeof current === "object" && current !== null) {
      const values = Object.values(current);
      for (let i = values.length - 1; i >= 0; i -= 1) {
        work.push(values[i]);
      }
    }
  }
  return out;
}
