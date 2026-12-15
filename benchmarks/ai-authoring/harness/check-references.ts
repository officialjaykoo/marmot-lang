// Runs the judge on the reference solutions: every task must pass 100% in both languages.
// Usage: node --experimental-transform-types harness/check-references.ts [marmot|ts] [task]
import { join } from "node:path";
import { judge } from "./judge.ts";
import { AI_DIR, TASKS, isLang } from "./util.ts";

const [onlyLang, onlyTask] = process.argv.slice(2);
let bad = 0;
for (const lang of ["marmot", "ts"] as const) {
  if (isLang(onlyLang) && onlyLang !== lang) continue;
  for (const task of TASKS) {
    if (onlyTask !== undefined && onlyTask !== task) continue;
    const { result, feedback } = await judge(lang, task, join(AI_DIR, "reference", lang, task));
    const ok = result.staticOk && result.failures.length === 0;
    if (!ok) bad += 1;
    console.log(`${ok ? "ok  " : "FAIL"} ${lang} ${task} ${result.passed}/${result.total} (${result.ms} ms)`);
    if (!ok) console.log(feedback);
  }
}
process.exit(bad === 0 ? 0 : 1);
