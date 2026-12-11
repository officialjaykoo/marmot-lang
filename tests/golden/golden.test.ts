import { describe, expect, test } from "bun:test";
import { existsSync, readFileSync } from "node:fs";
import { GOLDEN_MANIFEST_PATH, collectGolden } from "../../scripts/golden.ts";

// Golden outputs (docs/spec/06-self-hosting.md S0.4): every fixture's verify report, build output
// (generated/ + mmx.lock.json), `mmx prompt` bundles, and diagnostics for a fixed corpus of broken
// inputs must stay byte-identical. Regenerate only on purpose: `bun run golden:update`.
const MANIFEST_PATH = GOLDEN_MANIFEST_PATH;

function readManifest(): Record<string, string> {
  const parsed: unknown = JSON.parse(readFileSync(MANIFEST_PATH, "utf8"));
  if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) {
    throw new Error("tests/golden/manifest.json must be a JSON object");
  }
  const out: Record<string, string> = {};
  for (const [key, value] of Object.entries(parsed)) {
    if (typeof value === "string") {
      out[key] = value;
    }
  }
  return out;
}

describe("Golden compiler outputs (S0.4)", () => {
  test("manifest exists", () => {
    expect(existsSync(MANIFEST_PATH)).toBe(true);
  });

  test("every fixture output matches the golden manifest byte for byte", async () => {
    const expected = readManifest();
    const actual = await collectGolden();
    const keys = [...new Set([...Object.keys(expected), ...actual.keys()])].sort();
    const changed = keys.filter((key) => expected[key] !== actual.get(key));
    expect(changed).toEqual([]);
    expect(actual.size).toBeGreaterThan(300);
  }, 120_000);
});
