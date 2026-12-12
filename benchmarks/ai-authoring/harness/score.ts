// Aggregates benchmarks/ai-authoring/results.jsonl into result tables.
// Writes benchmarks/results/ai_authoring_results.json and replaces the block between
// `<!-- tables:start -->` and `<!-- tables:end -->` in benchmarks/results/ai_authoring_report.md
// (prints the tables when the report or its markers do not exist).
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { AI_DIR, type Lang, REPO_ROOT, isRecord } from "./util.ts";

interface AttemptRow {
  readonly lang: Lang;
  readonly task: string;
  readonly attempt: number;
  readonly static_ok: boolean;
  readonly static_errors: number;
  readonly tests_run: boolean;
  readonly tests_total: number;
  readonly tests_failed: number;
  readonly passed: boolean;
  readonly source_tokens: number;
  readonly source_tokens_no_tests: number;
}

interface TrialSummary {
  readonly lang: Lang;
  readonly task: string;
  readonly attempts: number;
  readonly passAt1: boolean;
  /** Repairs needed to pass (0..3), or null when no attempt passed. */
  readonly repairs: number | null;
  readonly staticErrors: number;
  readonly staticFailedAttempts: number;
  readonly runtimeFailures: number;
  readonly runtimeFailedAttempts: number;
  readonly firstStaticErrors: number;
  readonly firstTestsFailed: number | null;
  readonly testsTotal: number;
  readonly finalTokens: number;
  readonly finalTokensNoTests: number;
}

const LANGS: readonly Lang[] = ["marmot", "ts"];

function num(v: unknown, field: string): number {
  if (typeof v !== "number") throw new Error(`results.jsonl: '${field}' is not a number`);
  return v;
}

function bool(v: unknown, field: string): boolean {
  if (typeof v !== "boolean") throw new Error(`results.jsonl: '${field}' is not a boolean`);
  return v;
}

function parseRow(line: string): AttemptRow {
  const v: unknown = JSON.parse(line);
  if (!isRecord(v)) throw new Error("results.jsonl: line is not an object");
  const lang = v.lang;
  if (lang !== "marmot" && lang !== "ts") throw new Error("results.jsonl: bad lang");
  if (typeof v.task !== "string") throw new Error("results.jsonl: bad task");
  return {
    lang,
    task: v.task,
    attempt: num(v.attempt, "attempt"),
    static_ok: bool(v.static_ok, "static_ok"),
    static_errors: num(v.static_errors, "static_errors"),
    tests_run: bool(v.tests_run, "tests_run"),
    tests_total: num(v.tests_total, "tests_total"),
    tests_failed: num(v.tests_failed, "tests_failed"),
    passed: bool(v.passed, "passed"),
    source_tokens: num(v.source_tokens, "source_tokens"),
    source_tokens_no_tests: num(v.source_tokens_no_tests, "source_tokens_no_tests"),
  };
}

function summarize(rows: readonly AttemptRow[]): TrialSummary {
  const sorted = [...rows].sort((a, b) => a.attempt - b.attempt);
  const first = sorted[0];
  const last = sorted[sorted.length - 1];
  if (first === undefined || last === undefined) throw new Error("empty trial");
  const passing = sorted.find((r) => r.passed);
  const ran = sorted.filter((r) => r.tests_run);
  return {
    lang: first.lang,
    task: first.task,
    attempts: sorted.length,
    passAt1: first.attempt === 1 && first.passed,
    repairs: passing === undefined ? null : passing.attempt - 1,
    staticErrors: sorted.reduce((s, r) => s + r.static_errors, 0),
    staticFailedAttempts: sorted.filter((r) => !r.static_ok).length,
    runtimeFailures: ran.reduce((s, r) => s + r.tests_failed, 0),
    runtimeFailedAttempts: ran.filter((r) => r.tests_failed > 0).length,
    firstStaticErrors: first.static_errors,
    firstTestsFailed: first.tests_run ? first.tests_failed : null,
    testsTotal: Math.max(...sorted.map((r) => r.tests_total)),
    finalTokens: last.source_tokens,
    finalTokensNoTests: last.source_tokens_no_tests,
  };
}

function cell(v: number | null): string {
  return v === null ? "—" : String(v);
}

function render(trials: readonly TrialSummary[]): string {
  const out: string[] = [];
  out.push("### 과제별 결과", "");
  out.push(
    "| 과제 | 언어 | 첫 시도 통과 | 통과까지 수정 | 시도 수 | 실행 전 오류 (실패 회차) | 실행 후 실패 테스트 (실패 회차) | 1회차: 실행 전 오류 / 실패 테스트 | 최종 소스 토큰 (tests 제외) |",
  );
  out.push("| --- | --- | --- | --- | --- | --- | --- | --- | --- |");
  for (const t of trials) {
    out.push(
      `| ${t.task} | ${t.lang} | ${t.passAt1 ? "예" : "아니오"} | ${t.repairs === null ? "실패" : t.repairs} | ${t.attempts} | ${t.staticErrors} (${t.staticFailedAttempts}) | ${t.runtimeFailures} (${t.runtimeFailedAttempts}) | ${t.firstStaticErrors} / ${cell(t.firstTestsFailed)} of ${t.testsTotal} | ${t.finalTokens} (${t.finalTokensNoTests}) |`,
    );
  }
  out.push("", "### 언어별 합계", "");
  out.push(
    "| 언어 | 시행 | 첫 시도 통과 | 최종 통과 | 평균 수정 (통과한 시행) | 실행 전 오류 합 | 실행 전 실패 회차 | 실행 후 실패 테스트 합 | 실행 후 실패 회차 | 소스 토큰 합 (tests 제외) |",
  );
  out.push("| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |");
  for (const lang of LANGS) {
    const ts = trials.filter((t) => t.lang === lang);
    if (ts.length === 0) continue;
    const passed = ts.filter((t) => t.repairs !== null);
    const avgRepairs =
      passed.length === 0
        ? "—"
        : (passed.reduce((s, t) => s + (t.repairs ?? 0), 0) / passed.length).toFixed(2);
    const sum = (f: (t: TrialSummary) => number): number => ts.reduce((s, t) => s + f(t), 0);
    out.push(
      `| ${lang} | ${ts.length} | ${ts.filter((t) => t.passAt1).length}/${ts.length} | ${passed.length}/${ts.length} | ${avgRepairs} | ${sum((t) => t.staticErrors)} | ${sum((t) => t.staticFailedAttempts)} | ${sum((t) => t.runtimeFailures)} | ${sum((t) => t.runtimeFailedAttempts)} | ${sum((t) => t.finalTokens)} (${sum((t) => t.finalTokensNoTests)}) |`,
    );
  }
  return out.join("\n");
}

// Optional argument: another results file (e.g. results-pilot.jsonl); then only print the tables.
const resultsArg = process.argv[2];
const resultsPath = resolve(AI_DIR, resultsArg ?? "results.jsonl");
if (!existsSync(resultsPath)) {
  console.error("no results.jsonl yet");
  process.exit(1);
}
const rows = readFileSync(resultsPath, "utf8")
  .split("\n")
  .filter((l) => l.trim().length > 0)
  .map(parseRow);
const groups = new Map<string, AttemptRow[]>();
for (const r of rows) {
  const key = `${r.task}\u0000${r.lang}`;
  groups.set(key, [...(groups.get(key) ?? []), r]);
}
const keys = [...groups.keys()].sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));
const trials = keys.map((k) => summarize(groups.get(k) ?? []));

if (resultsArg !== undefined) {
  console.log(render(trials));
  process.exit(0);
}
writeFileSync(
  resolve(REPO_ROOT, "benchmarks/results/ai_authoring_results.json"),
  `${JSON.stringify({ trials }, null, 2)}\n`,
  "utf8",
);
const tables = render(trials);
const reportPath = resolve(REPO_ROOT, "benchmarks/results/ai_authoring_report.md");
const START = "<!-- tables:start -->";
const END = "<!-- tables:end -->";
const report = existsSync(reportPath) ? readFileSync(reportPath, "utf8") : "";
const s = report.indexOf(START);
const e = report.indexOf(END);
if (s >= 0 && e > s) {
  writeFileSync(
    reportPath,
    `${report.slice(0, s + START.length)}\n${tables}\n${report.slice(e)}`,
    "utf8",
  );
  console.log(`updated tables in ${reportPath}`);
} else {
  console.log(tables);
}
