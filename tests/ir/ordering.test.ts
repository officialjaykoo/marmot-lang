import { describe, expect, test } from "bun:test";
import { readFileSync, readdirSync, statSync } from "node:fs";
import { join, relative, resolve } from "node:path";
import { compareCodePoints } from "../../src/ir/ordering.ts";

// S0.2 (docs/spec/06-self-hosting.md): every ordering the compiler produces uses Unicode code point
// order, never the locale-dependent `localeCompare`, so any compiler stage yields the same bytes.
describe("compareCodePoints (S0.2)", () => {
  test("orders by Unicode code point, not by locale", () => {
    expect(["b", "a", "B", "_", "A", "1"].sort(compareCodePoints)).toEqual([
      "1",
      "A",
      "B",
      "_",
      "a",
      "b",
    ]);
  });

  test("a shorter prefix sorts first and equal strings compare as 0", () => {
    expect(compareCodePoints("ab", "abc")).toBe(-1);
    expect(compareCodePoints("abc", "ab")).toBe(1);
    expect(compareCodePoints("same", "same")).toBe(0);
    expect(compareCodePoints("", "a")).toBe(-1);
  });

  test("characters outside the BMP sort after U+FFFF (code points, not UTF-16 units)", () => {
    expect(compareCodePoints("\u{1F600}", "￿")).toBe(1);
    expect(compareCodePoints("￿", "\u{1F600}")).toBe(-1);
  });

  test("compiler source no longer calls localeCompare outside generated-runtime templates", () => {
    const srcDir = resolve(import.meta.dir, "../../src");
    const offenders: string[] = [];
    const walk = (dir: string): void => {
      for (const name of readdirSync(dir)) {
        const full = join(dir, name);
        if (statSync(full).isDirectory()) {
          walk(full);
          continue;
        }
        const lines = readFileSync(full, "utf8").split("\n");
        lines.forEach((line, index) => {
          const trimmed = line.trim();
          // Lines that start with a quote or backtick are code emitted into generated programs.
          const isRuntimeTemplate = trimmed.startsWith('"') || trimmed.startsWith("`");
          if (line.includes("localeCompare") && !isRuntimeTemplate) {
            offenders.push(`${relative(srcDir, full).replace(/\\/g, "/")}:${index + 1}`);
          }
        });
      }
    };
    walk(srcDir);
    expect(offenders).toEqual([]);
  });
});
