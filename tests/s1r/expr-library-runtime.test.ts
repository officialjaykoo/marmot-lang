import { describe, expect, test } from "bun:test";
import { cpSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { buildProject } from "../../src/transpiler/index.ts";

// S1.R R4 (docs/spec/06-self-hosting.md 5.2): the library functions are called through the
// expression language (so the expression -> runtime function translation is exercised), then the
// built fn is executed and its exact output is checked.

const MODEL = {
  schema_version: "0.1",
  kind: "model",
  domain: "s1rexpr",
  env: [{ name: "DATABASE_URL", type: "string", required: true }],
  capabilities: [{ id: "main_db", type: "sqlite", url: { $env: "DATABASE_URL" } }],
};

const STR_BODY: Record<string, string> = {
  codeAt0: "str.codeAt('A', 0)",
  codeAtEmoji: "str.codeAt('😀', 0)",
  codeAtOut: "str.codeAt('abc', 5)",
  indexOf: "str.indexOf('banana', 'an')",
  indexOfFrom: "str.indexOf('banana', 'an', 2)",
  indexOfMissing: "str.indexOf('banana', 'x')",
  lastIndexOf: "str.lastIndexOf('banana', 'an')",
  lastIndexOfMissing: "str.lastIndexOf('banana', 'x')",
  chars: "str.chars('a😀b')",
  digitYes: "str.isDigit('7')",
  digitNo: "str.isDigit('a')",
  digitEmpty: "str.isDigit('')",
  alphaYes: "str.isAlpha('Z')",
  alphaNo: "str.isAlpha('1')",
  alphaEmpty: "str.isAlpha('')",
  spaceYes: "str.isSpace(' ')",
  spaceTab: "str.isSpace('\\t')",
  spaceNo: "str.isSpace('x')",
  spaceEmpty: "str.isSpace('')",
};

const ARR_BODY: Record<string, string> = {
  zip: "arr.zip(input.words, [1, 2])",
  zipShortFirst: "arr.zip(['x'], input.words)",
  indexOf: "arr.indexOf(input.words, 'bb')",
  indexOfMissing: "arr.indexOf(input.words, 'zz')",
  anyYes: "arr.any(input.words, (w) => str.len(w) > 2)",
  anyNo: "arr.any(input.words, (w) => str.len(w) > 9)",
  allYes: "arr.all(input.words, (w) => str.len(w) > 0)",
  allNo: "arr.all(input.words, (w) => str.len(w) > 1)",
};

const MAP_BODY: Record<string, string> = {
  hasYes: "map.has(input.dict, 'a')",
  hasNo: "map.has(input.dict, 'zz')",
  set: "map.set(input.dict, 'c', 3)",
  setOverwrite: "map.set(input.dict, 'a', 9)",
  delete: "map.delete(input.dict, 'a')",
  deleteMissing: "map.delete(input.dict, 'zz')",
  original: "input.dict",
  fromEntries: "map.fromEntries([['k', 1], ['j', 2]])",
  values: "map.values(input.dict)",
  entries: "map.entries(input.dict)",
};

const SET_BODY: Record<string, string> = {
  hasYes: "set.has(input.words, 'bb')",
  hasNo: "set.has(input.words, 'zz')",
  add: "set.add(input.words, 'aa')",
  addDuplicate: "set.add(input.words, 'bb')",
  delete: "set.delete(input.words, 'bb')",
  union: "set.union(input.words, ['zz', 'a'])",
  intersect: "set.intersect(input.words, ['bb', 'zz', 'a'])",
};

const PATH_BODY: Record<string, string> = {
  dirNoSlash: "path.dirname('a.txt')",
  dirNested: "path.dirname('a/b/c.txt')",
  dirRootChild: "path.dirname('/a')",
  dirRoot: "path.dirname('/')",
  dirTrailing: "path.dirname('a/b/')",
  dirDotDot: "path.dirname('a/b/../c')",
  dirParentOnly: "path.dirname('..')",
  relSibling: "path.relative('/a/b', '/a/c')",
  relSame: "path.relative('a/b', 'a/b')",
  relUp: "path.relative('a/b/c', 'a')",
  relDown: "path.relative('a', 'a/b/c')",
  relDotDot: "path.relative('a/b/../c', 'a/d')",
  relTrailing: "path.relative('a/b/', 'a/b/c/')",
  relBackslash: "path.relative('a\\\\b', 'a\\\\c')",
};

function fn(id: string, extra: Record<string, unknown>): Record<string, unknown> {
  return { schema_version: "0.1", kind: "fn", id, ...extra };
}

const FILES: Record<string, unknown> = {
  "ir/models/s1rexpr.mmx.json": MODEL,
  "ir/fns/strs.mmx.json": fn("strs", {
    input: {},
    output: { type: "json" },
    steps: [{ id: "done", op: "return", body: STR_BODY }],
  }),
  "ir/fns/arrs.mmx.json": fn("arrs", {
    input: { words: { type: "array", items: { type: "string" } } },
    output: { type: "json" },
    steps: [{ id: "done", op: "return", body: ARR_BODY }],
  }),
  "ir/fns/maps.mmx.json": fn("maps", {
    input: { dict: { type: "map", values: { type: "int" } } },
    output: { type: "json" },
    steps: [{ id: "done", op: "return", body: MAP_BODY }],
  }),
  "ir/fns/sets.mmx.json": fn("sets", {
    input: { words: { type: "array", items: { type: "string" } } },
    output: { type: "json" },
    steps: [{ id: "done", op: "return", body: SET_BODY }],
  }),
  "ir/fns/paths.mmx.json": fn("paths", {
    input: {},
    output: { type: "json" },
    steps: [{ id: "done", op: "return", body: PATH_BODY }],
  }),
  "ir/fns/pick.mmx.json": fn("pick", {
    input: { n: { type: "int" } },
    output: { type: "json" },
    steps: [
      {
        id: "size",
        op: "select",
        cases: [
          { condition: "input.n > 100", value: "'huge'" },
          { condition: "input.n > 10", value: "'big'" },
          { condition: "input.n > 0", value: "'small'" },
        ],
        default: "'none'",
      },
      {
        id: "overlap",
        op: "select",
        cases: [
          { condition: "input.n > 0", value: "'first'" },
          { condition: "input.n > 5", value: "'second'" },
        ],
        default: "'dflt'",
      },
      { id: "done", op: "return", body: { size: "steps.size", overlap: "steps.overlap" } },
    ],
  }),
};

type Fn = (deps: {
  db: unknown;
  env: Record<string, unknown>;
  fetchImpl: typeof fetch;
  args: Record<string, unknown>;
}) => Promise<unknown>;

async function buildAndLoad() {
  const dir = resolve(process.cwd(), ".mmx-tmp/s1r-expr-library");
  rmSync(dir, { recursive: true, force: true });
  const src = mkdtempSync(join(tmpdir(), "mmx-s1r-expr-"));
  for (const [rel, doc] of Object.entries(FILES)) {
    mkdirSync(join(src, rel, ".."), { recursive: true });
    writeFileSync(join(src, rel), JSON.stringify(doc, null, 2), "utf8");
  }
  cpSync(join(src, "ir"), join(dir, "ir"), { recursive: true });
  rmSync(src, { recursive: true, force: true });
  const built = await buildProject(dir);
  expect(built.exitCode).toBe(0);
  const mod = (await import(pathToFileURL(resolve(dir, "generated/index.ts")).href)) as {
    createSqliteDatabase: (f?: string) => { close: () => void };
    loadEnv: (src: Record<string, string>) => Record<string, unknown>;
    fns: Record<string, Fn>;
  };
  return mod;
}

describe("S1.R R4: library functions called through expressions", () => {
  test("str, arr, map, set, select, path", async () => {
    const mod = await buildAndLoad();
    const db = mod.createSqliteDatabase(":memory:");
    try {
      const env = mod.loadEnv({ DATABASE_URL: "sqlite://:memory:" });
      const run = async (name: string, args: Record<string, unknown>): Promise<unknown> => {
        const f = mod.fns[name];
        expect(f).toBeDefined();
        return await f?.({ db, env, fetchImpl: fetch, args });
      };

      expect(await run("strs", {})).toEqual({
        codeAt0: 65,
        codeAtEmoji: 0x1f600,
        codeAtOut: -1,
        indexOf: 1,
        indexOfFrom: 3,
        indexOfMissing: -1,
        lastIndexOf: 3,
        lastIndexOfMissing: -1,
        chars: ["a", "😀", "b"],
        digitYes: true,
        digitNo: false,
        digitEmpty: false,
        alphaYes: true,
        alphaNo: false,
        alphaEmpty: false,
        spaceYes: true,
        spaceTab: true,
        spaceNo: false,
        spaceEmpty: false,
      });

      expect(await run("arrs", { words: ["a", "bb", "ccc"] })).toEqual({
        zip: [
          ["a", 1],
          ["bb", 2],
        ],
        zipShortFirst: [["x", "a"]],
        indexOf: 1,
        indexOfMissing: -1,
        anyYes: true,
        anyNo: false,
        allYes: true,
        allNo: false,
      });

      const dict = { b: 2, a: 1 };
      expect(await run("maps", { dict })).toEqual({
        hasYes: true,
        hasNo: false,
        set: { a: 1, b: 2, c: 3 },
        setOverwrite: { a: 9, b: 2 },
        delete: { b: 2 },
        deleteMissing: { a: 1, b: 2 },
        original: { a: 1, b: 2 },
        fromEntries: { j: 2, k: 1 },
        values: [1, 2],
        entries: [
          ["a", 1],
          ["b", 2],
        ],
      });
      // map.set / map.delete return new dictionaries (the input is unchanged).
      expect(dict).toEqual({ b: 2, a: 1 });

      expect(await run("sets", { words: ["bb", "a"] })).toEqual({
        hasYes: true,
        hasNo: false,
        add: ["a", "aa", "bb"],
        addDuplicate: ["a", "bb"],
        delete: ["a"],
        union: ["a", "bb", "zz"],
        intersect: ["a", "bb"],
      });

      expect(await run("pick", { n: 500 })).toEqual({ size: "huge", overlap: "first" });
      expect(await run("pick", { n: 50 })).toEqual({ size: "big", overlap: "first" });
      expect(await run("pick", { n: 3 })).toEqual({ size: "small", overlap: "first" });
      expect(await run("pick", { n: 0 })).toEqual({ size: "none", overlap: "dflt" });

      expect(await run("paths", {})).toEqual({
        dirNoSlash: ".",
        dirNested: "a/b",
        dirRootChild: "/",
        dirRoot: "/",
        dirTrailing: "a",
        dirDotDot: "a",
        dirParentOnly: ".",
        relSibling: "../c",
        relSame: "",
        relUp: "../..",
        relDown: "b/c",
        relDotDot: "../d",
        relTrailing: "c",
        relBackslash: "../c",
      });
    } finally {
      db.close();
    }
  }, 120000);
});
