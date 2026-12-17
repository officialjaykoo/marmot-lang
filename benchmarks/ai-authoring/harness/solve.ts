// One solver run: a fresh `claude -p` session solves one task in one language in an empty folder.
// Usage: node --experimental-transform-types harness/solve.ts <marmot|ts> <task> [--run <id>] [--model <id>] [--timeout-min <n>]
//
// The solver sees only its work folder: the task text plus the per-language test contract, and for
// marmot what `marmot init` creates (AGENTS.md, intent.md, ...) together with llms.txt and the docs
// it links to. It never sees the compiler source, the test cases or the reference solutions.
// `node run-tests.mjs` in the work folder runs the hidden tests (harness/judge.ts) and logs each run.
// Raw output: runs/<id>/<lang>/<task>/ (meta.json, prompt.txt, transcript.jsonl, judge-log.jsonl,
// final-judge.json, solution/).
import { spawn } from "node:child_process";
import { cpSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { TSCONFIG, linkNodeModules } from "./adapter-ts.ts";
import { judge } from "./judge.ts";
import { scrubDir } from "./scrub.ts";
import { AI_DIR, HARNESS_DIR, REPO_ROOT, type Lang, TASKS, copySources, isLang, resetDir, runProc } from "./util.ts";

const DEFAULT_MODEL = "claude-opus-5-5";
const TOOLS = "Bash,PowerShell,Read,Write,Edit,Glob,Grep";

function arg(rest: string[], name: string): string | undefined {
  const i = rest.indexOf(name);
  return i >= 0 ? rest[i + 1] : undefined;
}

const RUN_TESTS = `// Runs the hidden acceptance tests for this task and prints the result.
import { spawnSync } from "node:child_process";
const cmd = JSON.parse(process.env.AI_BENCH_JUDGE ?? "null");
if (!Array.isArray(cmd)) {
  console.error("AI_BENCH_JUDGE is not set: run this inside the benchmark session");
  process.exit(2);
}
const r = spawnSync(cmd[0], cmd.slice(1), { stdio: "inherit" });
process.exit(r.status ?? 1);
`;

const DONE_WHEN = "\n## Done when\n\n- `node run-tests.mjs` (the hidden acceptance tests) prints `PASSED`.\n";

export function benchRoot(): string {
  return process.env.AI_BENCH_ROOT ?? join(tmpdir(), "marmot-ai-bench");
}

/** marmot.exe and its runtime library, copied once so the solver's PATH never points into the repository. */
async function marmotBinDir(): Promise<string> {
  const bin = join(benchRoot(), "bin");
  mkdirSync(bin, { recursive: true });
  for (const f of ["marmot.exe", "libmarmot_rt.a"]) {
    cpSync(join(REPO_ROOT, "target", "release", f), join(bin, f));
  }
  return bin;
}

function taskText(task: string): string {
  return readFileSync(join(AI_DIR, "tasks", task, "task.md"), "utf8");
}

function contract(lang: Lang): string {
  return readFileSync(join(AI_DIR, "contract", `${lang}.md`), "utf8");
}

export function promptFor(lang: Lang): string {
  const first =
    lang === "marmot"
      ? "Start by reading AGENTS.md: it explains this project, its language (MarmotLang) and its tools. The task is in intent.md."
      : "The task is in TASK.md, which also says how the tests call your code.";
  return [
    `You are working in a project folder. Implement the task in ${lang === "marmot" ? "MarmotLang (`.marmot.ts`)" : "TypeScript"}.`,
    first,
    "Work only inside this folder; do not read files outside it.",
    "`node run-tests.mjs` runs the hidden acceptance tests and prints the failing test names and messages. The task is done when it prints PASSED.",
  ].join("\n");
}

async function setupWorkDir(lang: Lang, task: string, work: string, marmot: string): Promise<void> {
  resetDir(work);
  if (lang === "marmot") {
    const init = await runProc(marmot, ["init", work]);
    if (init.exitCode !== 0) throw new Error(`marmot init failed: ${init.stdout}${init.stderr}`);
    writeFileSync(join(work, "intent.md"), `${taskText(task)}\n${contract("marmot")}${DONE_WHEN}`);
    cpSync(join(REPO_ROOT, "llms.txt"), join(work, "llms.txt"));
    for (const f of ["marmot-rules.md", "ts-syntax.md", "builtins.md"]) {
      cpSync(join(REPO_ROOT, "docs", f), join(work, "docs", f));
    }
    // since 2026-12-15 (47e9da7) the index pages above link to these folders (llms.txt names them)
    for (const d of ["reference", "rules", "builtins", "syntax", "errors"]) {
      cpSync(join(REPO_ROOT, "docs", d), join(work, "docs", d), { recursive: true });
    }
  } else {
    writeFileSync(join(work, "TASK.md"), `${taskText(task)}\n${contract("ts")}${DONE_WHEN}`);
    writeFileSync(join(work, "package.json"), '{ "private": true, "type": "module" }\n');
    writeFileSync(join(work, "tsconfig.json"), `${JSON.stringify(TSCONFIG, null, 2)}\n`);
    linkNodeModules(work);
  }
  writeFileSync(join(work, "run-tests.mjs"), RUN_TESTS);
}

export async function solve(lang: Lang, task: string, runId: string, model: string, timeoutMin: number): Promise<void> {
  const out = join(AI_DIR, "runs", runId, lang, task);
  resetDir(out);
  const work = join(benchRoot(), runId, `${lang}-${task}`);
  const bin = await marmotBinDir();
  const marmot = join(bin, "marmot.exe");
  process.env.MARMOT_BIN = marmot; // for the final judge run in this process
  await setupWorkDir(lang, task, work, marmot);

  const judgeLog = join(out, "judge-log.jsonl");
  writeFileSync(judgeLog, "");
  const judgeCmd = [
    process.execPath,
    "--experimental-transform-types",
    "--disable-warning=ExperimentalWarning",
    join(HARNESS_DIR, "judge.ts"),
    lang,
    task,
    work,
    "--log",
    judgeLog,
  ];
  const env = {
    ...process.env,
    PATH: `${bin};${process.env.PATH ?? ""}`,
    MARMOT_BIN: marmot,
    AI_BENCH_JUDGE: JSON.stringify(judgeCmd),
  };
  const prompt = promptFor(lang);
  writeFileSync(join(out, "prompt.txt"), `${prompt}\n`);
  const claudeVersion = (await runProc("claude", ["--version"], { env })).stdout.trim();
  const commit = (await runProc("git", ["rev-parse", "HEAD"], { cwd: REPO_ROOT })).stdout.trim();
  const args = [
    "-p",
    "--model",
    model,
    "--output-format",
    "stream-json",
    "--verbose",
    "--strict-mcp-config",
    "--mcp-config",
    '{"mcpServers":{}}',
    "--setting-sources",
    "project",
    "--disable-slash-commands",
    "--no-session-persistence",
    "--tools",
    TOOLS,
    "--allowedTools",
    TOOLS,
  ];
  const meta: Record<string, unknown> = {
    lang,
    task,
    runId,
    modelRequested: model,
    claudeCli: claudeVersion,
    marmotCommit: commit,
    node: process.version,
    workDir: "<bench root>/" + `${runId}/${lang}-${task}`,
    claudeArgs: args,
  };
  const transcript = join(out, "transcript.jsonl");
  writeFileSync(transcript, "");
  const start = Date.now();
  meta.startEpochMs = start;
  const lines: string[] = [];
  let stderr = "";
  const exitCode = await new Promise<number>((done) => {
    const child = spawn("claude", args, { cwd: work, env, stdio: ["pipe", "pipe", "pipe"], windowsHide: true });
    const timer = setTimeout(() => {
      meta.timedOut = true;
      child.kill();
    }, timeoutMin * 60_000);
    createInterface({ input: child.stdout }).on("line", (line: string) => {
      const t = Date.now() - start;
      let e: unknown = line;
      try {
        e = JSON.parse(line);
      } catch {
        // keep the raw line
      }
      lines.push(JSON.stringify({ t, e }));
      if (lines.length % 20 === 0) writeFileSync(transcript, `${lines.join("\n")}\n`);
    });
    child.stderr.setEncoding("utf8").on("data", (d: string) => {
      stderr += d;
    });
    child.on("close", (code) => {
      clearTimeout(timer);
      done(code ?? -1);
    });
    child.stdin.end(prompt);
  });
  meta.endEpochMs = Date.now();
  meta.exitCode = exitCode;
  meta.timedOut ??= false;
  writeFileSync(transcript, `${lines.join("\n")}\n`);
  if (stderr.trim() !== "") writeFileSync(join(out, "claude-stderr.txt"), stderr);

  const final = await judge(lang, task, work);
  writeFileSync(join(out, "final-judge.json"), `${JSON.stringify(final.result, null, 2)}\n`);
  copySources(work, join(out, "solution"), lang === "marmot" ? [".marmot.ts", "VERIFIED.md"] /* VERIFIED.md: only runs made before init dropped it */ : [".ts"]);
  writeFileSync(join(out, "meta.json"), `${JSON.stringify(meta, null, 2)}\n`);
  scrubDir(out); // no local user name in committed logs
  console.log(
    `${lang} ${task}: exit ${exitCode}, ${((meta.endEpochMs as number) - start) / 1000} s, final ${final.result.passed}/${final.result.total}`,
  );
}

if (import.meta.main) {
  const [lang, task, ...rest] = process.argv.slice(2);
  if (!isLang(lang) || task === undefined || !(TASKS as readonly string[]).includes(task)) {
    console.error("usage: solve.ts <marmot|ts> <task> [--run id] [--model id] [--timeout-min n]");
    process.exit(64);
  }
  const runId = arg(rest, "--run") ?? new Date().toISOString().slice(0, 10);
  if (!existsSync(join(REPO_ROOT, "target", "release", "marmot.exe"))) {
    console.error("build the compiler first: cargo build --release -p marmot-cli");
    process.exit(1);
  }
  await solve(lang, task, runId, arg(rest, "--model") ?? DEFAULT_MODEL, Number(arg(rest, "--timeout-min") ?? "40"));
}
