// Reads the raw logs of one run (runs/<id>/<lang>/<task>/) and writes
// results/<id>.jsonl (one row per task and language) and results/<id>-scoreboard.md.
// Usage: node --experimental-transform-types harness/score.ts <run id>
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { JudgeResult } from "./judge.ts";
import { AI_DIR, type Lang, TASKS, isRecord } from "./util.ts";

type Kind = "tests" | "marmot check" | "marmot fix" | "marmot test" | "marmot run" | "marmot build" | "tsc" | "node";

export interface CmdRun {
  t: number;
  kinds: Kind[];
  command: string;
  failed: boolean;
  /** Compiler error codes (MARMOT-E…, TS…), "runtime: …" stops, "test: <name>" failures. */
  problems: string[];
  output: string;
}

export interface Row {
  task: string;
  lang: Lang;
  modelRequested: string;
  modelServed: string;
  claudeCli: string;
  marmotCommit: string;
  finalPass: boolean;
  finalPassed: number;
  total: number;
  secondsToGreen: number | null;
  secondsTotal: number;
  attemptsToGreen: number;
  commandsToGreen: number;
  testRunsToGreen: number;
  checkRunsToGreen: number;
  failedRunsToGreen: number;
  firstTryPass: boolean;
  firstTestRunPass: boolean;
  failedRuns: number;
  recoveredRuns: number;
  fixRuns: number;
  tokens: { input: number; cacheCreation: number; cacheRead: number; output: number; total: number };
  costUsd: number;
  turns: number;
  timedOut: boolean;
  problems: { problem: string; firstAtS: number; runs: number; resolved: boolean; viaMarmotFix: boolean }[];
}

function classify(command: string): Kind[] {
  const kinds: Kind[] = [];
  for (const piece of command.split(/&&|\|\||;|\n|\|/)) {
    if (/\bnode(\.exe)?["']?\s[^\n]*run-tests\.mjs/.test(piece)) kinds.push("tests");
    else {
      const m = /\bmarmot(?:\.exe)?["']?\s+(check|fix|test|run|build)\b/.exec(piece);
      if (m !== null) kinds.push(`marmot ${m[1]}` as Kind);
      else if (/\btsc\b/.test(piece)) kinds.push("tsc");
      else if (/(^|[\s&"'/\\])node(\.exe)?["']?\s/.test(piece)) kinds.push("node");
    }
  }
  return kinds;
}

const FAIL_RE = /FAILED|\bFAIL\b|\b[1-9]\d* failed\b|\b[1-9]\d* files? did not compile|: [1-9]\d* errors?\b/;

function problemsOf(out: string): string[] {
  const found = new Set<string>();
  for (const m of out.matchAll(/error\[(MARMOT-E\d+)\]: ([^\n]*)/g)) found.add(`${m[1]}: ${m[2]?.trim()}`);
  for (const m of out.matchAll(/\{[^{}]*"code":\s*"(MARMOT-E\d+)"[^{}]*\}/g)) {
    const text = m[0];
    if (/"severity":\s*"WARNING"/.test(text)) continue;
    const msg = /"message":\s*"((?:[^"\\]|\\.)*)"/.exec(text)?.[1] ?? "";
    found.add(`${m[1]}: ${msg}`);
  }
  for (const m of out.matchAll(/error (TS\d+): ([^\n]*)/g)) found.add(`${m[1]}: ${m[2]?.trim()}`);
  for (const m of out.matchAll(/^marmot: ([^\n]*)/gm)) found.add(`runtime: ${m[1]?.trim()}`);
  const failedTests = /tests FAILED:\n([\s\S]*)/.exec(out)?.[1] ?? "";
  for (const m of failedTests.matchAll(/^- ([^:\n]+):/gm)) found.add(`test: ${m[1]}`);
  return [...found];
}

function resultText(content: unknown): string {
  if (typeof content === "string") return content;
  if (Array.isArray(content)) {
    return content.map((c) => (isRecord(c) && typeof c.text === "string" ? c.text : "")).join("\n");
  }
  return "";
}

export function loadRuns(dir: string): { runs: CmdRun[]; result: Record<string, unknown> | undefined; models: Set<string> } {
  const uses = new Map<string, { t: number; command: string }>();
  const runs: CmdRun[] = [];
  const models = new Set<string>();
  let result: Record<string, unknown> | undefined;
  for (const line of readFileSync(join(dir, "transcript.jsonl"), "utf8").split("\n")) {
    if (line.trim() === "") continue;
    const { t, e } = JSON.parse(line) as { t: number; e: unknown };
    if (!isRecord(e)) continue;
    if (e.type === "result") result = e;
    const msg = isRecord(e.message) ? e.message : undefined;
    if (msg === undefined || !Array.isArray(msg.content)) continue;
    if (e.type === "assistant" && typeof msg.model === "string") models.add(msg.model);
    for (const c of msg.content as unknown[]) {
      if (!isRecord(c)) continue;
      if (c.type === "tool_use" && (c.name === "Bash" || c.name === "PowerShell") && isRecord(c.input)) {
        uses.set(String(c.id), { t, command: String(c.input.command ?? "") });
      }
      if (c.type === "tool_result") {
        const use = uses.get(String(c.tool_use_id));
        if (use === undefined) continue;
        const kinds = classify(use.command);
        if (kinds.length === 0) continue;
        const output = resultText(c.content);
        runs.push({
          t: use.t,
          kinds,
          command: use.command,
          failed: c.is_error === true || FAIL_RE.test(output) || problemsOf(output).length > 0,
          problems: problemsOf(output),
          output,
        });
      }
    }
  }
  return { runs, result, models };
}

function scoreOne(runId: string, lang: Lang, task: string): Row | undefined {
  const dir = join(AI_DIR, "runs", runId, lang, task);
  if (!existsSync(join(dir, "meta.json"))) return undefined;
  const meta = JSON.parse(readFileSync(join(dir, "meta.json"), "utf8")) as Record<string, unknown>;
  const start = Number(meta.startEpochMs);
  const judgeLog = readFileSync(join(dir, "judge-log.jsonl"), "utf8")
    .split("\n")
    .filter((l) => l.trim() !== "")
    .map((l) => JSON.parse(l) as JudgeResult);
  const final = JSON.parse(readFileSync(join(dir, "final-judge.json"), "utf8")) as JudgeResult;
  const green = judgeLog.find((j) => j.staticOk && j.failures.length === 0);
  const greenRel = green === undefined ? Number.POSITIVE_INFINITY : green.t - start;
  const { runs, result, models } = loadRuns(dir);
  const before = runs.filter((r) => r.t <= greenRel);
  const count = (rs: CmdRun[], pred: (k: Kind) => boolean): number =>
    rs.reduce((n, r) => n + r.kinds.filter(pred).length, 0);

  // A failed run is recovered when a later run of the same first kind does not fail.
  let recovered = 0;
  runs.forEach((r, i) => {
    if (r.failed && runs.slice(i + 1).some((n) => n.kinds.some((k) => r.kinds.includes(k)) && !n.failed)) recovered += 1;
  });

  const problems: Row["problems"] = [];
  runs.forEach((r, i) => {
    for (const p of r.problems) {
      const existing = problems.find((q) => q.problem === p);
      if (existing !== undefined) {
        existing.runs += 1;
        continue;
      }
      const later = runs.slice(i + 1);
      const sameKindLater = later.filter((n) => n.kinds[0] === r.kinds[0] || n.kinds.includes("tests"));
      const resolvedAt = sameKindLater.findIndex((n) => !n.problems.includes(p) && !n.failed);
      const resolved = resolvedAt >= 0 || (final.staticOk && final.failures.length === 0);
      const nextOk = resolvedAt >= 0 ? runs.indexOf(sameKindLater[resolvedAt] as CmdRun) : runs.length;
      const viaMarmotFix = runs.slice(i + 1, nextOk + 1).some((n) => n.kinds.includes("marmot fix"));
      problems.push({ problem: p, firstAtS: Math.round(r.t / 100) / 10, runs: 1, resolved, viaMarmotFix });
    }
  });

  const mu = isRecord(result?.modelUsage) ? result.modelUsage : {};
  const tok = { input: 0, cacheCreation: 0, cacheRead: 0, output: 0, total: 0 };
  let cost = 0;
  for (const v of Object.values(mu)) {
    if (!isRecord(v)) continue;
    tok.input += Number(v.inputTokens ?? 0);
    tok.cacheCreation += Number(v.cacheCreationInputTokens ?? 0);
    tok.cacheRead += Number(v.cacheReadInputTokens ?? 0);
    tok.output += Number(v.outputTokens ?? 0);
    cost += Number(v.costUSD ?? 0);
  }
  tok.total = tok.input + tok.cacheCreation + tok.cacheRead + tok.output;
  const served = [...new Set([...Object.keys(mu), ...models])].sort().join(", ");
  const firstTest = judgeLog[0];
  return {
    task,
    lang,
    modelRequested: String(meta.modelRequested),
    modelServed: served,
    claudeCli: String(meta.claudeCli),
    marmotCommit: String(meta.marmotCommit).slice(0, 7),
    finalPass: final.staticOk && final.failures.length === 0,
    finalPassed: final.passed,
    total: final.total,
    secondsToGreen: green === undefined ? null : Math.round((green.t - start) / 100) / 10,
    secondsTotal: Math.round((Number(meta.endEpochMs) - start) / 100) / 10,
    attemptsToGreen: before.length,
    commandsToGreen: count(before, () => true),
    testRunsToGreen: count(before, (k) => k === "tests"),
    checkRunsToGreen: count(before, (k) => k !== "tests"),
    failedRunsToGreen: before.filter((r) => r.failed).length,
    firstTryPass: green !== undefined && before.every((r) => !r.failed),
    firstTestRunPass: firstTest !== undefined && firstTest.staticOk && firstTest.failures.length === 0,
    failedRuns: runs.filter((r) => r.failed).length,
    recoveredRuns: recovered,
    fixRuns: count(runs, (k) => k === "marmot fix"),
    tokens: tok,
    costUsd: Math.round(cost * 100) / 100,
    turns: Number(result?.num_turns ?? 0),
    timedOut: meta.timedOut === true,
    problems,
  };
}

function fmtS(s: number | null): string {
  if (s === null) return "—";
  return s >= 60 ? `${Math.floor(s / 60)}m${String(Math.round(s % 60)).padStart(2, "0")}s` : `${s.toFixed(0)}s`;
}

function kTok(n: number): string {
  return `${(n / 1000).toFixed(0)}k`;
}

export function scoreboard(runId: string, rows: Row[]): string {
  const out: string[] = [];
  const models = [...new Set(rows.map((r) => r.modelServed))].join("; ");
  out.push(`# AI authoring benchmark ${runId}: marmot vs TypeScript`, "");
  out.push(
    `Generated by \`harness/score.ts ${runId}\` from \`runs/${runId}/\`. Solver model requested: \`${rows[0]?.modelRequested ?? "?"}\`; served (from the session's model usage): \`${models}\`. Claude Code CLI ${rows[0]?.claudeCli ?? "?"}, marmot commit \`${rows[0]?.marmotCommit ?? "?"}\`.`,
    "",
    "## Per task",
    "",
    "| Task | Lang | Model | Passed (final) | Time to green | Session time | Attempts to green (commands: tests / check+run) | Failed runs to green | First-try pass | Failed runs fixed | Tokens (total / output) | Cost |",
    "| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |",
  );
  for (const r of rows) {
    out.push(
      `| ${r.task} | ${r.lang} | \`${r.modelServed}\` | ${r.finalPass ? "yes" : "**no**"} ${r.finalPassed}/${r.total} | ${fmtS(r.secondsToGreen)} | ${fmtS(r.secondsTotal)}${r.timedOut ? " (timeout)" : ""} | ${r.attemptsToGreen} (${r.testRunsToGreen} / ${r.checkRunsToGreen}) | ${r.failedRunsToGreen} | ${r.firstTryPass ? "yes" : "no"} | ${r.recoveredRuns}/${r.failedRuns} | ${kTok(r.tokens.total)} / ${kTok(r.tokens.output)} | $${r.costUsd.toFixed(2)} |`,
    );
  }
  out.push("", "## Totals", "");
  out.push(
    "| Lang | Tasks passed | Sum time to green | Median time to green | Attempts to green | Failed runs to green | First-try pass | Failed runs fixed | Tokens total / output | Cost |",
    "| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |",
  );
  for (const lang of ["marmot", "ts"] as const) {
    const rs = rows.filter((r) => r.lang === lang);
    if (rs.length === 0) continue;
    const greens = rs.map((r) => r.secondsToGreen).filter((s): s is number => s !== null).sort((a, b) => a - b);
    const sum = greens.reduce((a, b) => a + b, 0);
    const median = greens.length === 0 ? null : (greens[Math.floor((greens.length - 1) / 2)] ?? null);
    const add = (f: (r: Row) => number): number => rs.reduce((n, r) => n + f(r), 0);
    out.push(
      `| ${lang} | ${rs.filter((r) => r.finalPass).length}/${rs.length} | ${fmtS(sum)}${greens.length < rs.length ? ` (${greens.length} green)` : ""} | ${fmtS(median)} | ${add((r) => r.attemptsToGreen)} | ${add((r) => r.failedRunsToGreen)} | ${rs.filter((r) => r.firstTryPass).length}/${rs.length} | ${add((r) => r.recoveredRuns)}/${add((r) => r.failedRuns)} | ${kTok(add((r) => r.tokens.total))} / ${kTok(add((r) => r.tokens.output))} | $${add((r) => r.costUsd).toFixed(2)} |`,
    );
  }
  out.push("", "## Errors the solver hit (marmot)", "");
  out.push("| Task | Error | First at | Runs | Resolved | Via `marmot fix` |", "| --- | --- | --- | --- | --- | --- |");
  for (const r of rows.filter((x) => x.lang === "marmot")) {
    for (const p of r.problems) {
      out.push(
        `| ${r.task} | ${p.problem.replace(/\|/g, "\\|").slice(0, 160)} | ${fmtS(p.firstAtS)} | ${p.runs} | ${p.resolved ? "yes" : "no"} | ${p.viaMarmotFix ? "yes" : "no"} |`,
      );
    }
  }
  out.push("", "## Errors the solver hit (TypeScript)", "");
  out.push("| Task | Error | First at | Runs | Resolved |", "| --- | --- | --- | --- | --- |");
  for (const r of rows.filter((x) => x.lang === "ts")) {
    for (const p of r.problems) {
      out.push(
        `| ${r.task} | ${p.problem.replace(/\|/g, "\\|").slice(0, 160)} | ${fmtS(p.firstAtS)} | ${p.runs} | ${p.resolved ? "yes" : "no"} |`,
      );
    }
  }
  out.push(
    "",
    "Columns: *time to green* = wall time from the session start to the first `node run-tests.mjs` that passed every hidden test. *Attempts* = shell calls up to then that ran at least one compile/check/test command (hidden tests, `marmot check|fix|test|run|build`, `tsc`, `node`); in brackets the single commands inside them (one call may chain several). *First-try pass* = no failing run before green. *Failed runs fixed* = failing runs followed later by a passing run of the same kind. Tokens are the whole session (input + cache + output) from Claude Code's model usage.",
    "",
  );
  return out.join("\n");
}

if (import.meta.main) {
  const runId = process.argv[2];
  if (runId === undefined) {
    console.error("usage: score.ts <run id>");
    process.exit(64);
  }
  const rows: Row[] = [];
  for (const task of TASKS) {
    for (const lang of ["marmot", "ts"] as const) {
      const row = scoreOne(runId, lang, task);
      if (row !== undefined) rows.push(row);
    }
  }
  mkdirSync(join(AI_DIR, "results"), { recursive: true });
  writeFileSync(join(AI_DIR, "results", `${runId}.jsonl`), rows.map((r) => JSON.stringify(r)).join("\n") + "\n");
  writeFileSync(join(AI_DIR, "results", `${runId}-scoreboard.md`), scoreboard(runId, rows));
  console.log(scoreboard(runId, rows));
}
