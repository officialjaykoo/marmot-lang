// Scenario 6 (general-purpose tool) 4-way report: black-box pass counts, authored-source footprint,
// `mmx prompt` context size for C, and runtime latency. Writes benchmarks/results/general_benchmark_report.{json,md}.
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { buildPromptBundle } from "../src/cli/commands/prompt.ts";
import type { GeneralToolGroup } from "./suites/general_tool_contract.ts";
import { GENERAL_TOOL_GROUPS } from "./suites/general_tool_groups.ts";

const SUITE = "benchmarks/suites/scenario6_general_tool.test.ts";
const HASH_ITERATIONS = 300;
const GEN_ITERATIONS = 100;

interface GroupReport {
  readonly id: GeneralToolGroup["id"];
  readonly label: string;
  readonly blackbox: { readonly passed: number; readonly failed: number };
  readonly source: {
    readonly files: number;
    readonly lines: number;
    readonly tokens: number;
    /** Tokens without embedded contract tests (`tests[]` in IR); A1/A2/B embed none, so equal to `tokens`. */
    readonly tokensWithoutTests: number;
  };
  readonly latencyMs: {
    readonly hashSpec: { readonly p50: number; readonly p95: number };
    readonly genArtifact: { readonly p50: number; readonly p95: number };
  };
}

function runSuiteFor(groupId: string): { passed: number; failed: number } {
  const proc = Bun.spawnSync(["bun", "test", SUITE, "--test-name-pattern", `— ${groupId} \\(`], {
    stdout: "pipe",
    stderr: "pipe",
  });
  const out = `${proc.stdout.toString()}\n${proc.stderr.toString()}`;
  return {
    passed: Number(/(\d+)\s+pass/.exec(out)?.[1] ?? "0"),
    failed: Number(/(\d+)\s+fail/.exec(out)?.[1] ?? "0"),
  };
}

/** Share of a JSON document's size taken by its top-level `tests` array (same 2-space formatting on both sides). */
function testsShare(text: string): number {
  const doc: unknown = JSON.parse(text);
  if (typeof doc !== "object" || doc === null || Array.isArray(doc) || !("tests" in doc)) {
    return 0;
  }
  const { tests: _tests, ...rest } = doc;
  const full = JSON.stringify(doc, null, 2).length;
  return full === 0 ? 0 : 1 - JSON.stringify(rest, null, 2).length / full;
}

function sourceFootprint(files: readonly string[]): GroupReport["source"] {
  let chars = 0;
  let charsWithoutTests = 0;
  let lines = 0;
  for (const f of files) {
    const text = readFileSync(resolve(process.cwd(), f), "utf8").replace(/\r\n/g, "\n");
    chars += text.length;
    charsWithoutTests += f.endsWith(".mmx.json")
      ? text.length * (1 - testsShare(text))
      : text.length;
    lines += text.split("\n").filter((l) => l.trim().length > 0).length;
  }
  return {
    files: files.length,
    lines,
    tokens: Math.ceil(chars / 4),
    tokensWithoutTests: Math.ceil(charsWithoutTests / 4),
  };
}

function percentile(sorted: readonly number[], p: number): number {
  const idx = Math.min(sorted.length - 1, Math.ceil((p / 100) * sorted.length) - 1);
  return Math.round((sorted[Math.max(0, idx)] ?? 0) * 1000) / 1000;
}

async function measure(
  iterations: number,
  fn: (i: number) => Promise<unknown>,
): Promise<{ p50: number; p95: number }> {
  for (let i = 0; i < 10; i++) {
    await fn(i);
  }
  const samples: number[] = [];
  for (let i = 0; i < iterations; i++) {
    const t0 = performance.now();
    await fn(i);
    samples.push(performance.now() - t0);
  }
  samples.sort((a, b) => a - b);
  return { p50: percentile(samples, 50), p95: percentile(samples, 95) };
}

async function latencyFor(group: GeneralToolGroup): Promise<GroupReport["latencyMs"]> {
  const ws = mkdtempSync(join(tmpdir(), `mmx-score6-${group.id}-`));
  const specAbs = join(ws, "input/spec.json");
  mkdirSync(dirname(specAbs), { recursive: true });
  writeFileSync(
    specAbs,
    JSON.stringify({ name: "Bench Tool", version: "2.0.1", tags: ["bench", "cli", "io"] }),
    "utf8",
  );
  const tool = await group.create(ws);
  try {
    const hashSpec = await measure(HASH_ITERATIONS, (i) =>
      tool.hashSpec({ name: `Bench ${i}`, version: "2.0.1", tags: ["b", " A ", "b"] }),
    );
    const genArtifact = await measure(GEN_ITERATIONS, () =>
      tool.genArtifact({ spec_path: "input/spec.json" }, {}),
    );
    return { hashSpec, genArtifact };
  } finally {
    tool.close();
    rmSync(ws, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
  }
}

async function main(): Promise<void> {
  const groups: GroupReport[] = [];
  for (const group of GENERAL_TOOL_GROUPS) {
    groups.push({
      id: group.id,
      label: group.label,
      blackbox: runSuiteFor(group.id),
      source: sourceFootprint(group.sourceFiles),
      latencyMs: await latencyFor(group),
    });
  }

  const prompt = await buildPromptBundle({
    projectDir: "fixtures/scenario11_general_purpose",
    scope: "ir/commands/gen_artifact.mmx.json",
  });

  const report = {
    scenario: "scenario6_general_tool (step 0)",
    suite: SUITE,
    groups,
    cPromptTokens: prompt.estimatedTokens,
    notes: [
      "Source tokens = authored characters / 4. B counts its JSON spec plus its interpreter (written for this scenario only). C counts only its IR (model + fn + command); the mmx toolchain is generic and not counted.",
      "C's IR embeds 4 contract tests (`tests[]`) that A1/A2/B do not have; the 'w/o embedded tests' column estimates C without them.",
      "Latency is in-process (no process spawn). C validates fn/command inputs with Zod on every call, which explains most of its overhead.",
      "AI-authoring metrics (M1 Pass@1, M2 fix rounds, M3 human interventions, M6 tokens) need real agent trials recorded with benchmarks/record-trial.ts.",
    ],
  };

  const md: string[] = [
    "# MarmotLang General-Purpose 4-Way Benchmark (Scenario 6, Step 0)",
    "",
    "Task: a spec-to-artifact tool — a reusable library function (`validate_and_hash_spec`) and a CLI command",
    "(`gen-artifact`) that reads a JSON spec inside a sandboxed workspace, writes Markdown, records a SQLite row,",
    "and fails with exit 1 (domain/input error) or exit 2 (bad arguments) plus a JSON line on stderr.",
    "",
    "| Group | Black-box (pass / fail) | Authored files | Non-empty lines | Source tokens | Tokens w/o embedded tests | `hashSpec` p50 / p95 ms | `gen-artifact` p50 / p95 ms |",
    "| --- | --- | --- | --- | --- | --- | --- | --- |",
    ...groups.map(
      (g) =>
        `| ${g.id} (${g.label}) | ${g.blackbox.passed} / ${g.blackbox.failed} | ${g.source.files} | ${g.source.lines} | ${g.source.tokens} | ${g.source.tokensWithoutTests} | ${g.latencyMs.hashSpec.p50} / ${g.latencyMs.hashSpec.p95} | ${g.latencyMs.genArtifact.p50} / ${g.latencyMs.genArtifact.p95} |`,
    ),
    "",
    `\`mmx prompt --scope ir/commands/gen_artifact.mmx.json\` context for C: ~${prompt.estimatedTokens} tokens.`,
    "",
    "## Notes",
    "",
    ...report.notes.map((n) => `- ${n}`),
    "",
  ];

  const outDir = resolve(process.cwd(), "benchmarks/results");
  mkdirSync(outDir, { recursive: true });
  writeFileSync(
    join(outDir, "general_benchmark_report.json"),
    `${JSON.stringify(report, null, 2)}\n`,
  );
  writeFileSync(join(outDir, "general_benchmark_report.md"), md.join("\n"));
  process.stdout.write(md.join("\n"));
}

if (import.meta.main) {
  await main();
}
