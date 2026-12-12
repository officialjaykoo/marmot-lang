// Usage: bun run benchmarks/ai-authoring/harness/check-references.ts [taskId]
// Runs every task's judging cases against the reference solutions of both languages.
// Reference folders: reference/<lang>/<taskId>/. The worked example e0_example has no separate
// reference: its authoring-context solution context/<lang>/example/ is the reference.
import { existsSync, readdirSync } from "node:fs";
import { resolve } from "node:path";
import { loadCases, prepareLang } from "./prepare.ts";
import { runCases } from "./run-cases.ts";
import { AI_DIR, type Lang, TMP_ROOT } from "./util.ts";

const LANGS: readonly Lang[] = ["marmot", "ts"];

function referenceDir(lang: Lang, taskId: string): string {
  return taskId === "e0_example"
    ? resolve(AI_DIR, "context", lang, "example")
    : resolve(AI_DIR, "reference", lang, taskId);
}

async function main(): Promise<void> {
  const filter = process.argv[2];
  const tasks = readdirSync(resolve(AI_DIR, "tasks"), { withFileTypes: true })
    .filter((e) => e.isDirectory() && (filter === undefined || e.name === filter))
    .map((e) => e.name)
    .sort();
  if (tasks.length === 0) {
    console.error(`harness error: no task matches ${filter ?? "(any)"}`);
    process.exit(2);
  }

  let anyFailed = false;
  console.log("task\tlang\tresult");
  for (const taskId of tasks) {
    const cases = await loadCases(taskId);
    for (const lang of LANGS) {
      const dir = referenceDir(lang, taskId);
      if (!existsSync(dir)) {
        console.log(`${taskId}\t${lang}\tmissing`);
        continue;
      }
      const prepared = await prepareLang(lang, dir, resolve(TMP_ROOT, "ref", lang, taskId));
      if (!prepared.staticOk) {
        anyFailed = true;
        console.log(`${taskId}\t${lang}\tSTATIC FAIL (${prepared.staticErrors} errors)`);
        for (const m of prepared.staticMessages.slice(0, 40)) {
          console.log(`  - ${m}`);
        }
        continue;
      }
      const summary = await runCases(prepared, cases.cases);
      const ok = summary.failed === 0;
      anyFailed ||= !ok;
      console.log(
        `${taskId}\t${lang}\t${ok ? "PASS" : "FAIL"} (${summary.total - summary.failed}/${summary.total})`,
      );
      for (const f of summary.failures) {
        console.log(`  - ${f.name}: ${f.message}`);
      }
    }
  }
  process.exit(anyFailed ? 1 : 0);
}

await main();
