// Prints (and saves to context-tokens.json) the token estimate, ceil(chars / 4), of each language's
// authoring context: the guide, the worked example and the documents the guide points to.
import { existsSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { AI_DIR, REPO_ROOT, listFiles } from "./util.ts";

// Paths are relative to the repository root. A folder entry means every file below it.
const CONTEXT: Record<string, readonly string[]> = {
  marmot: [
    "benchmarks/ai-authoring/context/marmot/GUIDE.md",
    "benchmarks/ai-authoring/context/marmot/example",
    "docs/mmx-ir-reference.md",
  ],
  ts: ["benchmarks/ai-authoring/context/ts/GUIDE.md", "benchmarks/ai-authoring/context/ts/example"],
};

function filesOf(rel: string): string[] {
  const abs = resolve(REPO_ROOT, rel);
  if (!existsSync(abs)) {
    return [];
  }
  return statSync(abs).isDirectory() ? listFiles(abs).map((f) => `${rel}/${f}`) : [rel];
}

const report: Record<string, { tokens: number; files: Record<string, number>; missing: string[] }> =
  {};
for (const [lang, entries] of Object.entries(CONTEXT)) {
  const files: Record<string, number> = {};
  const missing: string[] = [];
  for (const entry of entries) {
    const found = filesOf(entry);
    if (found.length === 0) {
      missing.push(entry);
      console.log(`missing: ${entry}`);
    }
    for (const file of found) {
      files[file] = Math.ceil(readFileSync(resolve(REPO_ROOT, file), "utf8").length / 4);
    }
  }
  const tokens = Object.values(files).reduce((a, b) => a + b, 0);
  report[lang] = { tokens, files, missing };
}

writeFileSync(
  resolve(AI_DIR, "context-tokens.json"),
  `${JSON.stringify(report, null, 2)}\n`,
  "utf8",
);
console.log(JSON.stringify(report, null, 2));
