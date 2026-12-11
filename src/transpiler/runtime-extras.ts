/**
 * Standard library members added in M14 (docs/spec/06-self-hosting.md G4/G5/G11). Each member is
 * emitted into generated/runtime.ts only when a project calls it, so the runtime of a project that
 * does not use them stays byte-identical. Positions in strings are UTF-16 code units (like
 * `str.slice`); every sort is code point order; nothing reads the clock, the locale or randomness.
 */

/** Namespaces that exist only when one of their members is used. */
export const EXTRA_NAMESPACES = ["map", "re", "set", "path"] as const;

type Helper = "codePoints" | "sortKey";

interface RuntimeExtra {
  readonly ns: "str" | "arr" | "fsHelpers" | (typeof EXTRA_NAMESPACES)[number];
  readonly name: string;
  readonly lines: readonly string[];
  readonly helpers?: readonly Helper[];
  /** Emitted when a step with this op exists (M15 fs ops) instead of when `ns.name(` is called. */
  readonly op?: string;
  /** A `node:fs` import the member needs, added to runtime.ts's import line. */
  readonly fsImport?: string;
}

const HELPER_LINES: Record<Helper, readonly string[]> = {
  codePoints: [
    "/** Unicode code point order (= UTF-8 byte order), independent of the locale. */",
    "function compareCodePoints(a: string, b: string): number {",
    "  let i = 0;",
    "  let j = 0;",
    "  while (i < a.length && j < b.length) {",
    "    const ca = a.codePointAt(i) ?? 0;",
    "    const cb = b.codePointAt(j) ?? 0;",
    "    if (ca !== cb) {",
    "      return ca < cb ? -1 : 1;",
    "    }",
    "    i += ca > 0xffff ? 2 : 1;",
    "    j += cb > 0xffff ? 2 : 1;",
    "  }",
    "  if (i < a.length) {",
    "    return 1;",
    "  }",
    "  return j < b.length ? -1 : 0;",
    "}",
  ],
  sortKey: [
    "/** Numbers before strings; numbers by value, strings by code point. */",
    "function compareSortKeys(a: string | number, b: string | number): number {",
    '  if (typeof a === "number" && typeof b === "number") {',
    "    return a < b ? -1 : a > b ? 1 : 0;",
    "  }",
    '  if (typeof a === "number") {',
    "    return -1;",
    "  }",
    '  if (typeof b === "number") {',
    "    return 1;",
    "  }",
    "  return compareCodePoints(a, b);",
    "}",
  ],
};

const EXTRAS: readonly RuntimeExtra[] = [
  // str (G4)
  { ns: "str", name: "len", lines: ["  len(s: string): number { return s.length; },"] },
  {
    ns: "str",
    name: "charAt",
    lines: ["  charAt(s: string, index: number): string { return s.charAt(index); },"],
  },
  {
    ns: "str",
    name: "codeAt",
    lines: ["  codeAt(s: string, index: number): number { return s.codePointAt(index) ?? -1; },"],
  },
  {
    ns: "str",
    name: "indexOf",
    lines: [
      "  indexOf(s: string, sub: string, from = 0): number { return s.indexOf(sub, from); },",
    ],
  },
  {
    ns: "str",
    name: "lastIndexOf",
    lines: [
      "  lastIndexOf(s: string, sub: string, from = Number.POSITIVE_INFINITY): number { return s.lastIndexOf(sub, from); },",
    ],
  },
  { ns: "str", name: "chars", lines: ["  chars(s: string): string[] { return Array.from(s); },"] },
  {
    ns: "str",
    name: "repeat",
    lines: [
      "  repeat(s: string, count: number): string { return s.repeat(Math.max(0, Math.trunc(count))); },",
    ],
  },
  {
    ns: "str",
    name: "isDigit",
    lines: ["  isDigit(s: string): boolean { return /^[0-9]+$/.test(s); },"],
  },
  {
    ns: "str",
    name: "isAlpha",
    lines: ["  isAlpha(s: string): boolean { return /^[A-Za-z]+$/.test(s); },"],
  },
  {
    ns: "str",
    name: "isSpace",
    lines: ["  isSpace(s: string): boolean { return /^[ \\t\\n\\r]+$/.test(s); },"],
  },
  {
    ns: "str",
    name: "quoteJson",
    lines: ["  quoteJson(s: string): string { return JSON.stringify(s); },"],
  },
  {
    ns: "str",
    name: "normalizeLf",
    lines: ['  normalizeLf(s: string): string { return s.replace(/\\r\\n?/g, "\\n"); },'],
  },
  {
    ns: "str",
    name: "utf8Len",
    lines: ["  utf8Len(s: string): number { return new TextEncoder().encode(s).length; },"],
  },
  // arr (G5)
  {
    ns: "arr",
    name: "sortBy",
    helpers: ["codePoints", "sortKey"],
    lines: [
      "  sortBy<T>(items: readonly T[], key: (item: T) => string | number): T[] {",
      "    return items",
      "      .map((item, index) => ({ item, index, key: key(item) }))",
      "      .sort((a, b) => compareSortKeys(a.key, b.key) || a.index - b.index)",
      "      .map((entry) => entry.item);",
      "  },",
    ],
  },
  {
    ns: "arr",
    name: "groupBy",
    lines: [
      "  groupBy<T>(items: readonly T[], key: (item: T) => string): Record<string, T[]> {",
      "    const groups: Record<string, T[]> = {};",
      "    for (const item of items) {",
      "      const k = key(item);",
      "      const group = Object.prototype.hasOwnProperty.call(groups, k) ? groups[k] : undefined;",
      "      if (group) {",
      "        group.push(item);",
      "      } else {",
      "        Object.defineProperty(groups, k, { value: [item], enumerable: true, writable: true, configurable: true });",
      "      }",
      "    }",
      "    return groups;",
      "  },",
    ],
  },
  {
    ns: "arr",
    name: "indexOf",
    lines: ["  indexOf<T>(items: readonly T[], val: T): number { return items.indexOf(val); },"],
  },
  {
    ns: "arr",
    name: "flatMap",
    lines: [
      "  flatMap<T, U>(items: readonly T[], fn: (item: T, index: number) => readonly U[]): U[] {",
      "    return items.flatMap((item, index) => [...fn(item, index)]);",
      "  },",
    ],
  },
  {
    ns: "arr",
    name: "any",
    lines: [
      "  any<T>(items: readonly T[], pred: (item: T) => boolean): boolean { return items.some((item) => pred(item)); },",
    ],
  },
  {
    ns: "arr",
    name: "all",
    lines: [
      "  all<T>(items: readonly T[], pred: (item: T) => boolean): boolean { return items.every((item) => pred(item)); },",
    ],
  },
  {
    ns: "arr",
    name: "enumerate",
    lines: [
      "  enumerate<T>(items: readonly T[]): [number, T][] { return items.map((item, index): [number, T] => [index, item]); },",
    ],
  },
  {
    ns: "arr",
    name: "zip",
    lines: [
      "  zip<A, B>(a: readonly A[], b: readonly B[]): [A, B][] {",
      "    const out: [A, B][] = [];",
      "    for (let i = 0; i < a.length && i < b.length; i += 1) {",
      "      const x = a[i];",
      "      const y = b[i];",
      "      if (x !== undefined && y !== undefined) {",
      "        out.push([x, y]);",
      "      }",
      "    }",
      "    return out;",
      "  },",
    ],
  },
  // map (G5): immutable string-keyed dictionaries (plain objects); keys come out in code point order.
  {
    ns: "map",
    name: "get",
    lines: [
      "  get<T>(m: Readonly<Record<string, T>>, key: string): T | null {",
      "    return Object.prototype.hasOwnProperty.call(m, key) ? (m[key] ?? null) : null;",
      "  },",
    ],
  },
  {
    ns: "map",
    name: "has",
    lines: [
      "  has<T>(m: Readonly<Record<string, T>>, key: string): boolean { return Object.prototype.hasOwnProperty.call(m, key); },",
    ],
  },
  {
    ns: "map",
    name: "set",
    lines: [
      "  set<T>(m: Readonly<Record<string, T>>, key: string, val: T): Record<string, T> {",
      "    return Object.fromEntries([...Object.entries(m), [key, val]]);",
      "  },",
    ],
  },
  {
    ns: "map",
    name: "delete",
    lines: [
      "  delete<T>(m: Readonly<Record<string, T>>, key: string): Record<string, T> {",
      "    return Object.fromEntries(Object.entries(m).filter(([k]) => k !== key));",
      "  },",
    ],
  },
  {
    ns: "map",
    name: "keys",
    helpers: ["codePoints"],
    lines: [
      "  keys<T>(m: Readonly<Record<string, T>>): string[] { return Object.keys(m).sort(compareCodePoints); },",
    ],
  },
  {
    ns: "map",
    name: "values",
    helpers: ["codePoints"],
    lines: [
      "  values<T>(m: Readonly<Record<string, T>>): T[] {",
      "    return Object.entries(m)",
      "      .sort(([a], [b]) => compareCodePoints(a, b))",
      "      .map(([, v]) => v);",
      "  },",
    ],
  },
  {
    ns: "map",
    name: "entries",
    helpers: ["codePoints"],
    lines: [
      "  entries<T>(m: Readonly<Record<string, T>>): [string, T][] {",
      "    return Object.entries(m).sort(([a], [b]) => compareCodePoints(a, b));",
      "  },",
    ],
  },
  {
    ns: "map",
    name: "fromEntries",
    lines: [
      "  fromEntries<T>(entries: readonly (readonly [string, T])[]): Record<string, T> {",
      "    return Object.fromEntries(entries);",
      "  },",
    ],
  },
  // re (G4): flags fixed to `u` (`gu` for matchAll), so results do not depend on caller state.
  {
    ns: "re",
    name: "test",
    lines: [
      '  test(pattern: string, s: string): boolean { return new RegExp(pattern, "u").test(s); },',
    ],
  },
  {
    ns: "re",
    name: "matchAll",
    lines: [
      "  matchAll(pattern: string, s: string): { match: string; index: number; groups: string[] }[] {",
      '    return Array.from(s.matchAll(new RegExp(pattern, "gu")), (m) => ({',
      "      match: m[0],",
      "      index: m.index ?? 0,",
      '      groups: m.slice(1).map((g) => g ?? ""),',
      "    }));",
      "  },",
    ],
  },
  // set (G5): a set is a string array without duplicates, in code point order.
  {
    ns: "set",
    name: "of",
    helpers: ["codePoints"],
    lines: [
      "  of(items: readonly string[]): string[] { return [...new Set(items)].sort(compareCodePoints); },",
    ],
  },
  {
    ns: "set",
    name: "has",
    lines: ["  has(s: readonly string[], val: string): boolean { return s.includes(val); },"],
  },
  {
    ns: "set",
    name: "add",
    helpers: ["codePoints"],
    lines: [
      "  add(s: readonly string[], val: string): string[] { return [...new Set([...s, val])].sort(compareCodePoints); },",
    ],
  },
  {
    ns: "set",
    name: "delete",
    lines: [
      "  delete(s: readonly string[], val: string): string[] { return s.filter((x) => x !== val); },",
    ],
  },
  {
    ns: "set",
    name: "union",
    helpers: ["codePoints"],
    lines: [
      "  union(a: readonly string[], b: readonly string[]): string[] { return [...new Set([...a, ...b])].sort(compareCodePoints); },",
    ],
  },
  {
    ns: "set",
    name: "intersect",
    helpers: ["codePoints"],
    lines: [
      "  intersect(a: readonly string[], b: readonly string[]): string[] {",
      "    return [...new Set(a.filter((x) => b.includes(x)))].sort(compareCodePoints);",
      "  },",
    ],
  },
  {
    ns: "set",
    name: "diff",
    helpers: ["codePoints"],
    lines: [
      "  diff(a: readonly string[], b: readonly string[]): string[] {",
      "    return [...new Set(a.filter((x) => !b.includes(x)))].sort(compareCodePoints);",
      "  },",
    ],
  },
  // fsHelpers (M15, G6): used by the fs_exists / fs_delete ops.
  {
    ns: "fsHelpers",
    name: "exists",
    op: "fs_exists",
    lines: [
      "  exists(rootDir: string, relPath: string): boolean {",
      "    return fsExistsSync(fsHelpers.resolveJailedPath(rootDir, relPath));",
      "  },",
    ],
  },
  {
    ns: "fsHelpers",
    name: "remove",
    op: "fs_delete",
    fsImport: "rmSync as fsRmSync",
    lines: [
      "  remove(rootDir: string, relPath: string, recursive: boolean): { path: string; deleted: boolean } {",
      "    const absPath = fsHelpers.resolveJailedPath(rootDir, relPath);",
      "    const absRoot = pathResolve(rootDir);",
      "    if (absPath === absRoot) {",
      "      throw new MmxSandboxError(`Refusing to delete the workspace root: ${relPath}`);",
      "    }",
      "    const cleanRel = pathRelative(absRoot, absPath).replace(/\\\\/g, '/');",
      "    if (!fsExistsSync(absPath)) {",
      "      return { path: cleanRel, deleted: false };",
      "    }",
      "    if (fsStatSync(absPath).isDirectory() && !recursive) {",
      "      throw new Error(`fs_delete of a folder needs recursive: true: ${relPath}`);",
      "    }",
      "    fsRmSync(absPath, { recursive, force: false });",
      "    return { path: cleanRel, deleted: true };",
      "  },",
    ],
  },
  // path (M15, G6): POSIX paths as plain strings, always `/`, no file system access.
  {
    ns: "path",
    name: "normalize",
    lines: [
      "  normalize(p: string): string {",
      '    const absolute = p.startsWith("/") || p.startsWith("\\\\");',
      "    const out: string[] = [];",
      '    for (const seg of p.replace(/\\\\/g, "/").split("/")) {',
      '      if (seg === "" || seg === ".") {',
      "        continue;",
      "      }",
      '      if (seg === "..") {',
      '        if (out.length > 0 && out[out.length - 1] !== "..") {',
      "          out.pop();",
      "        } else if (!absolute) {",
      '          out.push("..");',
      "        }",
      "        continue;",
      "      }",
      "      out.push(seg);",
      "    }",
      '    const joined = out.join("/");',
      '    return absolute ? `/${joined}` : joined === "" ? "." : joined;',
      "  },",
    ],
  },
  {
    ns: "path",
    name: "join",
    lines: [
      '  join(...parts: string[]): string { return path.normalize(parts.filter((x) => x !== "").join("/")); },',
    ],
  },
  {
    ns: "path",
    name: "dirname",
    lines: [
      "  dirname(p: string): string {",
      "    const n = path.normalize(p);",
      '    const at = n.lastIndexOf("/");',
      '    return at < 0 ? "." : at === 0 ? "/" : n.slice(0, at);',
      "  },",
    ],
  },
  {
    ns: "path",
    name: "basename",
    lines: [
      "  basename(p: string): string {",
      "    const n = path.normalize(p);",
      '    return n.slice(n.lastIndexOf("/") + 1);',
      "  },",
    ],
  },
  {
    ns: "path",
    name: "relative",
    lines: [
      "  relative(from: string, to: string): string {",
      '    const a = path.normalize(from).split("/").filter((x) => x !== "" && x !== ".");',
      '    const b = path.normalize(to).split("/").filter((x) => x !== "" && x !== ".");',
      "    let i = 0;",
      "    while (i < a.length && i < b.length && a[i] === b[i]) {",
      "      i += 1;",
      "    }",
      '    return [...a.slice(i).map(() => ".."), ...b.slice(i)].join("/");',
      "  },",
    ],
  },
];

/** `ns.name(` as a library call (not a member of something else, e.g. `steps.map.x`). */
const LIBRARY_CALL = /(?<![\w.$])(str|arr|map|re|set|path)\.([A-Za-z][A-Za-z0-9]*)\s*\(/g;

/** `"op": "<name>"` in an IR text. */
const STEP_OP = /"op"\s*:\s*"([a-z_]+)"/g;

/** The M14 members a set of IR texts calls, in registry order. */
export function usedRuntimeExtras(texts: Iterable<string>): RuntimeExtra[] {
  const called = new Set<string>();
  const ops = new Set<string>();
  for (const text of texts) {
    for (const match of text.matchAll(LIBRARY_CALL)) {
      called.add(`${match[1]}.${match[2]}`);
    }
    for (const match of text.matchAll(STEP_OP)) {
      ops.add(match[1] ?? "");
    }
  }
  // path.join / dirname / basename / relative call path.normalize.
  if ([...called].some((name) => name.startsWith("path."))) {
    called.add("path.normalize");
  }
  return EXTRAS.filter((extra) =>
    extra.op !== undefined ? ops.has(extra.op) : called.has(`${extra.ns}.${extra.name}`),
  );
}

/** The extra namespaces (`map`, `re`, `set`) a text calls. */
export function calledExtraNamespaces(text: string): string[] {
  const names = new Set<string>();
  for (const match of text.matchAll(LIBRARY_CALL)) {
    const ns = match[1];
    if (ns === "map" || ns === "re" || ns === "set" || ns === "path") {
      names.add(ns);
    }
  }
  return EXTRA_NAMESPACES.filter((ns) => names.has(ns));
}

/**
 * Adds the given members to runtime.ts lines: `str`/`arr` members go at the end of their existing
 * object, helpers and new namespaces (`map`, `re`, `set`, in that order) at the end of the file.
 */
export function applyRuntimeExtras(lines: string[], extras: readonly RuntimeExtra[]): void {
  if (extras.length === 0) {
    return;
  }
  for (const extra of extras) {
    if (extra.fsImport !== undefined) {
      const at = lines.findIndex((line) => line.endsWith('from "node:fs";'));
      const line = lines[at];
      if (line !== undefined) {
        lines[at] = line.replace(
          "readFileSync as fsReadFileSync, ",
          `readFileSync as fsReadFileSync, ${extra.fsImport}, `,
        );
      }
    }
  }
  for (const ns of ["str", "arr", "fsHelpers"] as const) {
    const members = extras.filter((extra) => extra.ns === ns).flatMap((extra) => extra.lines);
    if (members.length > 0) {
      const start = lines.indexOf(`export const ${ns} = {`);
      const end = lines.indexOf("};", start);
      lines.splice(end, 0, ...members);
    }
  }
  const tail: string[] = [];
  const helpers = new Set(extras.flatMap((extra) => extra.helpers ?? []));
  for (const helper of ["codePoints", "sortKey"] as const) {
    if (helpers.has(helper)) {
      tail.push(...HELPER_LINES[helper], "");
    }
  }
  for (const ns of EXTRA_NAMESPACES) {
    const members = extras.filter((extra) => extra.ns === ns).flatMap((extra) => extra.lines);
    if (members.length > 0) {
      tail.push(`export const ${ns} = {`, ...members, "};", "");
    }
  }
  lines.push(...tail);
}
