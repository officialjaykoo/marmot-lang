import { describe, expect, test } from "bun:test";
import { cpSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { compileProject } from "../../src/core/compile.ts";
import { readProjectSource } from "../../src/ir/loader.ts";
import { buildProject } from "../../src/transpiler/index.ts";
import { verifyProject } from "../../src/verifier/index.ts";

// M14 (docs/spec/06-self-hosting.md S1, G4/G5/G11): str/arr additions, re.*, map.* with the
// `map` type, set.*, and code point order for every new sort. New members are emitted only when
// a project calls them.

const MODEL = {
  schema_version: "0.1",
  kind: "model",
  domain: "m14",
  env: [{ name: "DATABASE_URL", type: "string", required: true }],
  capabilities: [{ id: "main_db", type: "sqlite", url: { $env: "DATABASE_URL" } }],
};

const CALLS: Record<string, string> = {
  s_len: "str.len(input.text)",
  s_char: "str.charAt(input.text, 0)",
  s_code: "str.codeAt(input.text, 0)",
  s_index: "str.indexOf(input.text, 'a')",
  s_last: "str.lastIndexOf(input.text, 'a')",
  s_chars: "str.chars(input.text)",
  s_repeat: "str.repeat(input.text, 2)",
  s_digit: "str.isDigit(input.text)",
  s_alpha: "str.isAlpha(input.text)",
  s_space: "str.isSpace(input.text)",
  s_quote: "str.quoteJson(input.text)",
  s_lf: "str.normalizeLf(input.text)",
  s_utf8: "str.utf8Len(input.text)",
  a_sort: "arr.sortBy(input.words, (w) => w)",
  a_group: "arr.groupBy(input.words, (w) => str.charAt(w, 0))",
  a_index: "arr.indexOf(input.words, 'x')",
  a_flat: "arr.flatMap(input.words, (w) => str.chars(w))",
  a_any: "arr.any(input.words, (w) => str.len(w) > 3)",
  a_all: "arr.all(input.words, (w) => str.len(w) > 0)",
  a_enum: "arr.enumerate(input.words)",
  a_zip: "arr.zip(input.words, input.words)",
  r_test: "re.test('^[a-z]+$', input.text)",
  r_all: "re.matchAll('[0-9]+', input.text)",
  m_get: "map.get(input.dict, 'a')",
  m_has: "map.has(input.dict, 'a')",
  m_set: "map.set(input.dict, 'b', 2)",
  m_del: "map.delete(input.dict, 'a')",
  m_keys: "map.keys(input.dict)",
  m_values: "map.values(input.dict)",
  m_entries: "map.entries(input.dict)",
  m_from: "map.fromEntries([['k', 1]])",
  t_of: "set.of(input.words)",
  t_has: "set.has(input.words, 'x')",
  t_add: "set.add(input.words, 'x')",
  t_del: "set.delete(input.words, 'x')",
  t_union: "set.union(input.words, ['z'])",
  t_inter: "set.intersect(input.words, ['z'])",
  t_diff: "set.diff(input.words, ['z'])",
};

const USES_ALL = {
  schema_version: "0.1",
  kind: "fn",
  id: "uses_all",
  input: {
    text: { type: "string" },
    words: { type: "array", items: { type: "string" } },
    dict: { type: "map", values: { type: "int" } },
  },
  output: { type: "map", values: { type: "int" } },
  steps: [
    ...Object.entries(CALLS).map(([id, value]) => ({ id, op: "let", value })),
    { id: "done", op: "return", value: "steps.m_set" },
  ],
};

function project(files: Record<string, unknown>): string {
  const dir = mkdtempSync(join(tmpdir(), "mmx-m14-"));
  const all: Record<string, unknown> = { "ir/models/m14.mmx.json": MODEL, ...files };
  for (const [rel, doc] of Object.entries(all)) {
    mkdirSync(join(dir, rel, ".."), { recursive: true });
    writeFileSync(join(dir, rel), JSON.stringify(doc, null, 2), "utf8");
  }
  return dir;
}

interface Runtime {
  str: Record<string, (...args: never[]) => unknown> & {
    len: (s: string) => number;
    charAt: (s: string, i: number) => string;
    codeAt: (s: string, i: number) => number;
    indexOf: (s: string, sub: string, from?: number) => number;
    lastIndexOf: (s: string, sub: string) => number;
    chars: (s: string) => string[];
    repeat: (s: string, n: number) => string;
    isDigit: (s: string) => boolean;
    isAlpha: (s: string) => boolean;
    isSpace: (s: string) => boolean;
    quoteJson: (s: string) => string;
    normalizeLf: (s: string) => string;
    utf8Len: (s: string) => number;
  };
  arr: {
    sortBy: <T>(items: T[], key: (x: T) => string | number) => T[];
    groupBy: <T>(items: T[], key: (x: T) => string) => Record<string, T[]>;
    indexOf: <T>(items: T[], v: T) => number;
    flatMap: <T, U>(items: T[], fn: (x: T, i: number) => U[]) => U[];
    any: <T>(items: T[], p: (x: T) => boolean) => boolean;
    all: <T>(items: T[], p: (x: T) => boolean) => boolean;
    enumerate: <T>(items: T[]) => [number, T][];
    zip: <A, B>(a: A[], b: B[]) => [A, B][];
  };
  re: {
    test: (p: string, s: string) => boolean;
    matchAll: (p: string, s: string) => { match: string; index: number; groups: string[] }[];
  };
  map: {
    get: <T>(m: Record<string, T>, k: string) => T | null;
    has: <T>(m: Record<string, T>, k: string) => boolean;
    set: <T>(m: Record<string, T>, k: string, v: T) => Record<string, T>;
    delete: <T>(m: Record<string, T>, k: string) => Record<string, T>;
    keys: <T>(m: Record<string, T>) => string[];
    values: <T>(m: Record<string, T>) => T[];
    entries: <T>(m: Record<string, T>) => [string, T][];
    fromEntries: <T>(e: [string, T][]) => Record<string, T>;
  };
  set: {
    of: (items: string[]) => string[];
    has: (s: string[], v: string) => boolean;
    add: (s: string[], v: string) => string[];
    delete: (s: string[], v: string) => string[];
    union: (a: string[], b: string[]) => string[];
    intersect: (a: string[], b: string[]) => string[];
    diff: (a: string[], b: string[]) => string[];
  };
}

describe("M14: string, regex, map and set library", () => {
  test("every new member type-checks in the verifier", async () => {
    const dir = project({ "ir/fns/uses_all.mmx.json": USES_ALL });
    try {
      const report = await verifyProject(dir);
      expect(report.diagnostics).toEqual([]);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test("a map column is rejected (MMX-E001)", async () => {
    const dir = project({
      "ir/models/m14.mmx.json": {
        ...MODEL,
        tables: [
          {
            id: "notes",
            columns: { id: { type: "uuid" }, tags: { type: "map", values: { type: "string" } } },
            primary_key: ["id"],
          },
        ],
      },
    });
    try {
      const report = await verifyProject(dir);
      expect(report.diagnostics.map((d) => d.code)).toEqual(["MMX-E001"]);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test("members, helpers and imports are emitted only when called", () => {
    const one = project({
      "ir/fns/one.mmx.json": {
        schema_version: "0.1",
        kind: "fn",
        id: "one",
        input: { text: { type: "string" } },
        output: { type: "boolean" },
        steps: [{ id: "done", op: "return", value: "re.test('^a', input.text)" }],
      },
    });
    try {
      const result = compileProject(readProjectSource(one));
      expect(result.exitCode).toBe(0);
      const file = (p: string) => result.outputs.find((f) => f.relPath === p)?.content ?? "";
      const runtime = file("generated/runtime.ts");
      expect(runtime).toContain("export const re = {");
      expect(runtime).not.toContain("matchAll(");
      expect(runtime).not.toContain("export const map = {");
      expect(runtime).not.toContain("function compareSortKeys");
      expect(runtime.split("function compareCodePoints(").length - 1).toBe(1);
      expect(file("generated/fns/one.ts")).toContain(", re, runMap,");
      expect(file("generated/index.ts")).toContain(", math, re, sec,");
      expect(file("generated/fns/one.ts")).not.toContain(" map,");
    } finally {
      rmSync(one, { recursive: true, force: true });
    }
  });

  test("runtime behaviour: code point order, immutability, fixed regex flags", async () => {
    const dir = resolve(process.cwd(), ".mmx-tmp/m14-stdlib");
    rmSync(dir, { recursive: true, force: true });
    const src = project({ "ir/fns/uses_all.mmx.json": USES_ALL });
    cpSync(src, dir, { recursive: true });
    rmSync(src, { recursive: true, force: true });
    const built = await buildProject(dir);
    expect(built.exitCode).toBe(0);
    const rt = (await import(pathToFileURL(resolve(dir, "generated/runtime.ts")).href)) as Runtime;

    expect(rt.str.len("a😀")).toBe(3);
    expect(rt.str.chars("a😀")).toEqual(["a", "😀"]);
    expect(rt.str.codeAt("😀", 0)).toBe(0x1f600);
    expect(rt.str.codeAt("", 0)).toBe(-1);
    expect(rt.str.charAt("abc", 5)).toBe("");
    expect(rt.str.indexOf("banana", "na", 3)).toBe(4);
    expect(rt.str.lastIndexOf("banana", "na")).toBe(4);
    expect(rt.str.repeat("ab", -1)).toBe("");
    expect(rt.str.isDigit("0123")).toBe(true);
    expect(rt.str.isDigit("")).toBe(false);
    expect(rt.str.isAlpha("abZ")).toBe(true);
    expect(rt.str.isAlpha("é")).toBe(false);
    expect(rt.str.isSpace(" \t\r\n")).toBe(true);
    expect(rt.str.quoteJson('a"\n\\')).toBe('"a\\"\\n\\\\"');
    expect(rt.str.normalizeLf("a\r\nb\rc\n")).toBe("a\nb\nc\n");
    expect(rt.str.utf8Len("é😀")).toBe(6);

    // Code point order, not UTF-16 order: U+FFFF sorts before U+1F600.
    expect(rt.arr.sortBy(["b", "😀", "￿", "a", "B", "é"], (w) => w)).toEqual([
      "B",
      "a",
      "b",
      "é",
      "￿",
      "😀",
    ]);
    expect(
      rt.arr
        .sortBy(
          [
            { k: 2, n: "x" },
            { k: 1, n: "y" },
            { k: 2, n: "z" },
          ],
          (r) => r.k,
        )
        .map((r) => r.n),
    ).toEqual(["y", "x", "z"]);
    const groups = rt.arr.groupBy(["apple", "avocado", "kiwi", "__proto__"], (w) =>
      w === "__proto__" ? w : w.charAt(0),
    );
    expect(Object.keys(groups)).toEqual(["a", "k", "__proto__"]);
    expect(groups.a).toEqual(["apple", "avocado"]);
    expect(rt.arr.flatMap(["ab", "c"], (w) => w.split(""))).toEqual(["a", "b", "c"]);
    expect(rt.arr.any([1, 5], (n) => n > 4)).toBe(true);
    expect(rt.arr.all([1, 5], (n) => n > 4)).toBe(false);
    expect(rt.arr.enumerate(["x", "y"])).toEqual([
      [0, "x"],
      [1, "y"],
    ]);
    expect(rt.arr.zip([1, 2, 3], ["a", "b"])).toEqual([
      [1, "a"],
      [2, "b"],
    ]);
    expect(rt.arr.indexOf(["a", "b"], "b")).toBe(1);

    expect(rt.re.test("^\\p{L}+$", "héllo")).toBe(true);
    expect(rt.re.matchAll("([a-z])([0-9])?", "a1b")).toEqual([
      { match: "a1", index: 0, groups: ["a", "1"] },
      { match: "b", index: 2, groups: ["b", ""] },
    ]);

    const m = rt.map.fromEntries([
      ["b", 2],
      ["a", 1],
    ]);
    const m2 = rt.map.set(m, "__proto__", 3);
    expect(rt.map.keys(m2)).toEqual(["__proto__", "a", "b"]);
    expect(rt.map.get(m2, "__proto__")).toBe(3);
    expect(rt.map.keys(m)).toEqual(["a", "b"]);
    expect(rt.map.get(m, "toString")).toBeNull();
    expect(rt.map.has(m, "a")).toBe(true);
    expect(rt.map.delete(m, "a")).toEqual({ b: 2 });
    expect(m).toEqual({ b: 2, a: 1 });
    expect(rt.map.values(m)).toEqual([1, 2]);
    expect(rt.map.entries(m)).toEqual([
      ["a", 1],
      ["b", 2],
    ]);

    expect(rt.set.of(["b", "a", "b"])).toEqual(["a", "b"]);
    expect(rt.set.add(["a"], "A")).toEqual(["A", "a"]);
    expect(rt.set.has(["a"], "a")).toBe(true);
    expect(rt.set.delete(["a", "b"], "a")).toEqual(["b"]);
    expect(rt.set.union(["b"], ["a", "b"])).toEqual(["a", "b"]);
    expect(rt.set.intersect(["a", "b"], ["b", "c"])).toEqual(["b"]);
    expect(rt.set.diff(["a", "b"], ["b"])).toEqual(["a"]);
  }, 120000);

  test("scenario14_text_templates: a text template generator", async () => {
    const dir = resolve(process.cwd(), ".mmx-tmp/m14-templates");
    rmSync(dir, { recursive: true, force: true });
    mkdirSync(dir, { recursive: true });
    cpSync(resolve(process.cwd(), "fixtures/scenario14_text_templates"), dir, { recursive: true });

    const report = await verifyProject(dir);
    expect(report.diagnostics).toEqual([]);
    const built = await buildProject(dir);
    expect(built.exitCode).toBe(0);
    const testProc = Bun.spawn(["bun", "run", "src/cli/index.ts", "test", dir], {
      stdout: "pipe",
      stderr: "pipe",
    });
    expect(await testProc.exited).toBe(0);
  }, 120000);
});
