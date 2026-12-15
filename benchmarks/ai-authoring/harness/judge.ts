// The hidden acceptance test run.
// Usage: node --experimental-transform-types harness/judge.ts <marmot|ts> <task> <workDir> [--log file.jsonl] [--json]
// Static check (marmot: `marmot check` + `marmot build`; ts: strict tsc + banned patterns), then the
// task's cases. Prints the feedback the solver sees (failing test names and messages only), appends
// one JSON line to --log, and exits 0 only when every test passed.
import { appendFileSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { prepareMarmot } from "./adapter-marmot.ts";
import { prepareTs } from "./adapter-ts.ts";
import type { TaskCases, TaskInstance } from "./types.ts";
import { AI_DIR, type Lang, isLang, withTimeout } from "./util.ts";

export interface Prepared {
  staticOk: boolean;
  staticMessages: string[];
  /** Error codes of the static check (MARMOT-E…, TS…), one per error. */
  codes: string[];
  createInstance?: () => Promise<TaskInstance>;
}

export interface JudgeResult {
  t: number;
  lang: Lang;
  task: string;
  staticOk: boolean;
  staticErrors: number;
  codes: string[];
  total: number;
  passed: number;
  failures: { name: string; message: string }[];
  ms: number;
}

const MAX_MESSAGES = 40;

export async function judge(lang: Lang, task: string, workDir: string): Promise<{ result: JudgeResult; feedback: string }> {
  const started = Date.now();
  const judgeDir = mkdtempSync(join(tmpdir(), `ai-judge-${lang}-${task}-`));
  const mod: unknown = await import(pathToFileURL(join(AI_DIR, "tasks", task, "cases.ts")).href);
  const cases = (mod as { default: TaskCases }).default.cases;
  try {
    const prepared = lang === "marmot" ? await prepareMarmot(workDir, judgeDir) : await prepareTs(workDir, judgeDir);
    const failures: { name: string; message: string }[] = [];
    if (prepared.staticOk && prepared.createInstance !== undefined) {
      for (const c of cases) {
        const inst = await prepared.createInstance();
        try {
          await withTimeout(c.run(inst), 60_000, c.name);
        } catch (e) {
          failures.push({ name: c.name, message: (e instanceof Error ? e.message : String(e)).slice(0, 500) });
        } finally {
          inst.close();
        }
      }
    }
    const result: JudgeResult = {
      t: Date.now(),
      lang,
      task,
      staticOk: prepared.staticOk,
      staticErrors: prepared.staticOk ? 0 : prepared.staticMessages.length,
      codes: prepared.codes,
      total: cases.length,
      passed: prepared.staticOk ? cases.length - failures.length : 0,
      failures,
      ms: Date.now() - started,
    };
    let feedback: string;
    if (!prepared.staticOk) {
      feedback = [
        `FAILED at the static check (${prepared.staticMessages.length} errors); no test was run:`,
        ...prepared.staticMessages.slice(0, MAX_MESSAGES).map((m) => `- ${m}`),
      ].join("\n");
    } else if (failures.length === 0) {
      feedback = `PASSED: static check ok, ${cases.length}/${cases.length} tests passed.`;
    } else {
      feedback = [
        `static check ok; ${failures.length} of ${cases.length} tests FAILED:`,
        ...failures.map((f) => `- ${f.name}: ${f.message}`),
      ].join("\n");
    }
    return { result, feedback };
  } finally {
    try {
      rmSync(judgeDir, { recursive: true, force: true, maxRetries: 3 });
    } catch {
      // a server child may still hold a file on Windows; the temp folder is left behind
    }
  }
}

if (import.meta.main) {
  const [lang, task, workDir, ...rest] = process.argv.slice(2);
  if (!isLang(lang) || task === undefined || workDir === undefined) {
    console.error("usage: judge.ts <marmot|ts> <task> <workDir> [--log file.jsonl] [--json]");
    process.exit(64);
  }
  const logIdx = rest.indexOf("--log");
  const log = logIdx >= 0 ? rest[logIdx + 1] : undefined;
  const { result, feedback } = await judge(lang, task, workDir);
  if (log !== undefined) appendFileSync(log, `${JSON.stringify(result)}\n`);
  console.log(rest.includes("--json") ? JSON.stringify(result) : feedback);
  process.exit(result.staticOk && result.failures.length === 0 ? 0 : 1);
}
