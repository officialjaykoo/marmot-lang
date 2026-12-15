// Runs every task in both languages, one session at a time (marmot then ts per task), then scores.
// Usage: node --experimental-transform-types harness/run-all.ts <run id> [--model id] [--timeout-min n] [--only marmot|ts]
import { existsSync } from "node:fs";
import { join } from "node:path";
import { solve } from "./solve.ts";
import { AI_DIR, TASKS, isLang } from "./util.ts";

const [runId, ...rest] = process.argv.slice(2);
if (runId === undefined) {
  console.error("usage: run-all.ts <run id> [--model id] [--timeout-min n] [--only marmot|ts]");
  process.exit(64);
}
const opt = (name: string): string | undefined => {
  const i = rest.indexOf(name);
  return i >= 0 ? rest[i + 1] : undefined;
};
const only = opt("--only");
for (const task of TASKS) {
  for (const lang of ["marmot", "ts"] as const) {
    if (isLang(only) && only !== lang) continue;
    if (existsSync(join(AI_DIR, "runs", runId, lang, task, "final-judge.json"))) {
      console.log(`skip ${lang} ${task} (done)`);
      continue;
    }
    await solve(lang, task, runId, opt("--model") ?? "claude-opus-5-5", Number(opt("--timeout-min") ?? "40"));
  }
}
console.log("all done; score with: node --experimental-transform-types harness/score.ts", runId);
