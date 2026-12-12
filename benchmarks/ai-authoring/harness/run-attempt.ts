// Usage: bun run benchmarks/ai-authoring/harness/run-attempt.ts <marmot|ts> <taskId> <attempt>
// Snapshots runs/<lang>/<task>/work/ as attempt-<n>/, runs the static check and the judging cases,
// appends one line to results.jsonl and prints the feedback text the authoring AI will see.
import { cpSync, existsSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { loadCases, prepareLang } from "./prepare.ts";
import { type CaseSummary, runCases } from "./run-cases.ts";
import { AI_DIR, type Lang, type Prepared, TMP_ROOT, isLang, isRecord, listFiles } from "./util.ts";

const MAX_MESSAGES = 40;
const RESULTS_FILE = resolve(AI_DIR, "results.jsonl");

function usage(): never {
  console.error("usage: run-attempt.ts <marmot|ts> <taskId> <attempt>");
  process.exit(64);
}

function sourceStats(dir: string, lang: Lang): { files: string[]; chars: number; noTests: number } {
  const files = listFiles(dir);
  let chars = 0;
  let noTests = 0;
  for (const file of files) {
    const text = readFileSync(resolve(dir, file), "utf8");
    chars += text.length;
    if (lang === "marmot" && file.endsWith(".mmx.json")) {
      const doc: unknown = JSON.parse(text);
      if (isRecord(doc)) {
        // Scale the raw size by the share of the document that is not `tests`, measured on one
        // canonical serialization, so the two counts stay comparable whatever the file's layout.
        const { tests: _tests, ...rest } = doc;
        const share = JSON.stringify(rest).length / JSON.stringify(doc).length;
        noTests += Math.round(text.length * share);
      } else {
        noTests += text.length;
      }
    } else {
      noTests += text.length;
    }
  }
  return { files, chars, noTests };
}

export function feedbackText(attempt: number, prepared: Prepared, summary?: CaseSummary): string {
  if (!prepared.staticOk) {
    const lines = prepared.staticMessages.slice(0, MAX_MESSAGES).map((m) => `- ${m}`);
    return [
      `Attempt ${attempt}: FAILED at the static check (${prepared.staticErrors} errors). Fix these errors:`,
      ...lines,
    ].join("\n");
  }
  if (summary === undefined || summary.failed === 0) {
    const total = summary?.total ?? 0;
    return `Attempt ${attempt}: PASSED (static check ok, ${total}/${total} tests passed)`;
  }
  const lines = summary.failures.map((f) => `- ${f.name}: ${f.message}`);
  return [
    `Attempt ${attempt}: static check ok; ${summary.failed} of ${summary.total} tests FAILED:`,
    ...lines,
  ].join("\n");
}

function upsertResult(row: Record<string, unknown>): void {
  const existing = existsSync(RESULTS_FILE)
    ? readFileSync(RESULTS_FILE, "utf8")
        .split("\n")
        .filter((l) => l.trim() !== "")
    : [];
  const kept = existing.filter((line) => {
    try {
      const old: unknown = JSON.parse(line);
      return !(
        isRecord(old) &&
        old.lang === row.lang &&
        old.task === row.task &&
        old.attempt === row.attempt
      );
    } catch {
      return true;
    }
  });
  kept.push(JSON.stringify(row));
  writeFileSync(RESULTS_FILE, `${kept.join("\n")}\n`, "utf8");
}

async function main(): Promise<void> {
  const [langArg, taskId, attemptArg] = process.argv.slice(2);
  const attempt = Number(attemptArg);
  if (
    langArg === undefined ||
    !isLang(langArg) ||
    taskId === undefined ||
    !Number.isInteger(attempt) ||
    attempt < 1
  ) {
    usage();
  }
  const lang: Lang = langArg;
  const runDir = resolve(AI_DIR, "runs", lang, taskId);
  const workSrc = resolve(runDir, "work");
  if (!existsSync(workSrc)) {
    console.error(`harness error: missing folder ${workSrc}`);
    process.exit(2);
  }
  if (!existsSync(resolve(AI_DIR, "tasks", taskId, "cases.ts"))) {
    console.error(`harness error: missing tasks/${taskId}/cases.ts`);
    process.exit(2);
  }

  const snapshot = resolve(runDir, `attempt-${attempt}`);
  rmSync(snapshot, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
  cpSync(workSrc, snapshot, { recursive: true });

  const prepared = await prepareLang(
    lang,
    snapshot,
    resolve(TMP_ROOT, lang, taskId, `attempt-${attempt}`),
  );
  let summary: CaseSummary | undefined;
  if (prepared.staticOk) {
    const cases = await loadCases(taskId);
    summary = await runCases(prepared, cases.cases);
  }

  const stats = sourceStats(snapshot, lang);
  const failures = summary?.failures ?? [];
  const row = {
    lang,
    task: taskId,
    attempt,
    static_ok: prepared.staticOk,
    static_errors: prepared.staticErrors,
    static_messages: prepared.staticMessages.slice(0, MAX_MESSAGES),
    tests_run: summary !== undefined,
    tests_total: summary?.total ?? 0,
    tests_failed: summary?.failed ?? 0,
    failures,
    passed: prepared.staticOk && summary !== undefined && summary.failed === 0,
    source_files: stats.files,
    source_chars: stats.chars,
    source_tokens: Math.ceil(stats.chars / 4),
    source_tokens_no_tests: Math.ceil(stats.noTests / 4),
    recorded_at: new Date().toISOString(),
  };
  upsertResult(row);

  const feedback = feedbackText(attempt, prepared, summary);
  writeFileSync(resolve(snapshot, "FEEDBACK.txt"), `${feedback}\n`, "utf8");
  console.log(feedback);
}

await main();
