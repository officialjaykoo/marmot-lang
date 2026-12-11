/** Converts `\` separators to `/` and drops a leading `./`. */
export function normalizePosixPath(p: string): string {
  return p.replace(/\\/g, "/").replace(/^\.\//, "");
}
