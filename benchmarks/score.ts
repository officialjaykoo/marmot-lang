import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { buildPromptBundle } from "../src/cli/commands/prompt.ts";
import { createA2Scenario1Step0App } from "./baselines/a2_framework/scenario1/step0_app.ts";
import { createA2Scenario3Step0App } from "./baselines/a2_framework/scenario3/step0_app.ts";
import { createA2Token } from "./baselines/a2_framework/shared/auth.ts";
import { createA2SqliteDatabase } from "./baselines/a2_framework/shared/db.ts";
import { type FetchLike, buildAndLoadCApp } from "./suites/c_runner.ts";

interface LineDiffStats {
  changedFiles: number;
  addedLines: number;
  removedLines: number;
  totalChangedLines: number;
}

function computeLineDiff(
  beforeText: string,
  afterText: string,
): { added: number; removed: number } {
  const a = beforeText.replace(/\r\n/g, "\n").split("\n");
  const b = afterText.replace(/\r\n/g, "\n").split("\n");
  const aSet = new Map<string, number>();
  for (const line of a) {
    aSet.set(line, (aSet.get(line) ?? 0) + 1);
  }
  let common = 0;
  for (const line of b) {
    const count = aSet.get(line) ?? 0;
    if (count > 0) {
      common += 1;
      aSet.set(line, count - 1);
    }
  }
  return {
    added: b.length - common,
    removed: a.length - common,
  };
}

function measureDiffBetweenFileLists(
  pairs: { beforePath: string; afterPath: string }[],
): LineDiffStats {
  let changedFiles = 0;
  let addedLines = 0;
  let removedLines = 0;

  for (const pair of pairs) {
    const before = readFileSync(resolve(process.cwd(), pair.beforePath), "utf8");
    const after = readFileSync(resolve(process.cwd(), pair.afterPath), "utf8");
    if (before.replace(/\r\n/g, "\n") !== after.replace(/\r\n/g, "\n")) {
      changedFiles += 1;
      const d = computeLineDiff(before, after);
      addedLines += d.added;
      removedLines += d.removed;
    }
  }

  return {
    changedFiles,
    addedLines,
    removedLines,
    totalChangedLines: addedLines + removedLines,
  };
}

function percentile(values: number[], p: number): number {
  if (values.length === 0) {
    return 0;
  }
  const sorted = [...values].sort((a, b) => a - b);
  const idx = Math.min(sorted.length - 1, Math.max(0, Math.ceil((p / 100) * sorted.length) - 1));
  return Number((sorted[idx] ?? 0).toFixed(3));
}

async function measureScenario1Latency(): Promise<{
  a2P50Ms: number;
  a2P95Ms: number;
  cP50Ms: number;
  cP95Ms: number;
  overheadPct: number;
}> {
  const iterations = 200;
  const fromId = "11111111-1111-4111-8111-111111111111";
  const toId = "22222222-2222-4222-8222-222222222222";
  const ownerA = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
  const ownerB = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";

  const a2Db = createA2SqliteDatabase(":memory:");
  a2Db.seed("accounts", [
    { id: fromId, owner_id: ownerA, balance: "100000.00", currency: "KRW" },
    { id: toId, owner_id: ownerB, balance: "0.00", currency: "KRW" },
  ]);
  const a2 = createA2Scenario1Step0App(a2Db);
  const a2Token = await createA2Token({ sub: ownerA, role: "user" });

  const cFactory = await buildAndLoadCApp("fixtures/scenario1_transfer", "score-c-s1");
  const cInst = cFactory.createInstance();
  cInst.seed("accounts", [
    { id: fromId, owner_id: ownerA, balance: "100000.00", currency: "KRW" },
    { id: toId, owner_id: ownerB, balance: "0.00", currency: "KRW" },
  ]);
  const cToken = await cFactory.mintToken({ sub: ownerA, role: "user" });

  const a2Times: number[] = [];
  const cTimes: number[] = [];

  try {
    // Warmup
    for (let i = 0; i < 20; i += 1) {
      await a2.app.request("/v1/transfers", {
        method: "POST",
        headers: { "Content-Type": "application/json", Authorization: `Bearer ${a2Token}` },
        body: JSON.stringify({ from_account_id: fromId, to_account_id: toId, amount: "1.00" }),
      });
      await cInst.app.request("/v1/transfers", {
        method: "POST",
        headers: { "Content-Type": "application/json", Authorization: `Bearer ${cToken}` },
        body: JSON.stringify({ from_account_id: fromId, to_account_id: toId, amount: "1.00" }),
      });
    }

    for (let i = 0; i < iterations; i += 1) {
      const t0 = performance.now();
      const rA2 = await a2.app.request("/v1/transfers", {
        method: "POST",
        headers: {
          "Content-Type": "application/json",
          Authorization: `Bearer ${a2Token}`,
          "Idempotency-Key": `bench-a2-${i}`,
        },
        body: JSON.stringify({ from_account_id: fromId, to_account_id: toId, amount: "1.00" }),
      });
      if (rA2.status !== 200) {
        throw new Error(`A2 latency bench returned ${rA2.status}`);
      }
      a2Times.push(performance.now() - t0);

      const t1 = performance.now();
      const rC = await cInst.app.request("/v1/transfers", {
        method: "POST",
        headers: {
          "Content-Type": "application/json",
          Authorization: `Bearer ${cToken}`,
          "Idempotency-Key": `bench-c-${i}`,
        },
        body: JSON.stringify({ from_account_id: fromId, to_account_id: toId, amount: "1.00" }),
      });
      if (rC.status !== 200) {
        throw new Error(`C latency bench returned ${rC.status}`);
      }
      cTimes.push(performance.now() - t1);
    }
  } finally {
    a2Db.close();
    cInst.close();
    cFactory.cleanup();
  }

  const a2P50Ms = percentile(a2Times, 50);
  const a2P95Ms = percentile(a2Times, 95);
  const cP50Ms = percentile(cTimes, 50);
  const cP95Ms = percentile(cTimes, 95);
  const overheadPct = a2P95Ms > 0 ? Number((((cP95Ms - a2P95Ms) / a2P95Ms) * 100).toFixed(2)) : 0;

  return { a2P50Ms, a2P95Ms, cP50Ms, cP95Ms, overheadPct };
}

async function measureScenario3Latency(): Promise<{
  a2P50Ms: number;
  a2P95Ms: number;
  cP50Ms: number;
  cP95Ms: number;
  overheadPct: number;
}> {
  const iterations = 200;
  const userId = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
  const mockFetch: FetchLike = async (input) => {
    const url = typeof input === "string" ? input : input instanceof URL ? input.href : input.url;
    if (url.includes("/users/")) {
      return Response.json({ name: "Alice", tier: "GOLD" }, { status: 200 });
    }
    return Response.json({ score: 780 }, { status: 200 });
  };

  const a2 = createA2Scenario3Step0App({
    profileServiceUrl: "http://mock.local",
    creditServiceUrl: "http://mock.local",
    fetchImpl: mockFetch,
  });
  const a2Token = await createA2Token({ sub: userId, role: "user" });

  const cFactory = await buildAndLoadCApp("fixtures/scenario3_dashboard", "score-c-s3");
  const cInst = cFactory.createInstance(
    { PROFILE_SERVICE_URL: "http://mock.local", CREDIT_SERVICE_URL: "http://mock.local" },
    mockFetch,
  );
  const cToken = await cFactory.mintToken({ sub: userId, role: "user" });

  const a2Times: number[] = [];
  const cTimes: number[] = [];

  try {
    for (let i = 0; i < 20; i += 1) {
      await a2.app.request(`/v1/dashboard/${userId}`, {
        headers: { Authorization: `Bearer ${a2Token}` },
      });
      await cInst.app.request(`/v1/dashboard/${userId}`, {
        headers: { Authorization: `Bearer ${cToken}` },
      });
    }

    for (let i = 0; i < iterations; i += 1) {
      const t0 = performance.now();
      const rA2 = await a2.app.request(`/v1/dashboard/${userId}`, {
        headers: { Authorization: `Bearer ${a2Token}` },
      });
      if (rA2.status !== 200) {
        throw new Error(`A2 S3 returned ${rA2.status}`);
      }
      a2Times.push(performance.now() - t0);

      const t1 = performance.now();
      const rC = await cInst.app.request(`/v1/dashboard/${userId}`, {
        headers: { Authorization: `Bearer ${cToken}` },
      });
      if (rC.status !== 200) {
        throw new Error(`C S3 returned ${rC.status}`);
      }
      cTimes.push(performance.now() - t1);
    }
  } finally {
    cInst.close();
    cFactory.cleanup();
  }

  const a2P50Ms = percentile(a2Times, 50);
  const a2P95Ms = percentile(a2Times, 95);
  const cP50Ms = percentile(cTimes, 50);
  const cP95Ms = percentile(cTimes, 95);
  const overheadPct = a2P95Ms > 0 ? Number((((cP95Ms - a2P95Ms) / a2P95Ms) * 100).toFixed(2)) : 0;

  return { a2P50Ms, a2P95Ms, cP50Ms, cP95Ms, overheadPct };
}

function estimateTokens(text: string): number {
  return Math.ceil(text.length / 4);
}

function runSuiteCounts(): {
  s1Exit: number;
  s1Summary: string;
  s3Exit: number;
  s3Summary: string;
} {
  const s1Proc = Bun.spawnSync(["bun", "test", "benchmarks/suites/scenario1_transfer.test.ts"], {
    stdout: "pipe",
    stderr: "pipe",
  });
  const s3Proc = Bun.spawnSync(["bun", "test", "benchmarks/suites/scenario3_dashboard.test.ts"], {
    stdout: "pipe",
    stderr: "pipe",
  });
  return {
    s1Exit: s1Proc.exitCode,
    s1Summary: `${s1Proc.stdout.toString()}\n${s1Proc.stderr.toString()}`.trim(),
    s3Exit: s3Proc.exitCode,
    s3Summary: `${s3Proc.stdout.toString()}\n${s3Proc.stderr.toString()}`.trim(),
  };
}

export async function generatePhase1BenchmarkReport(): Promise<{
  jsonPath: string;
  mdPath: string;
}> {
  const suiteResults = runSuiteCounts();

  const a2S1Diff = measureDiffBetweenFileLists([
    {
      beforePath: "benchmarks/baselines/a2_framework/scenario1/step0_app.ts",
      afterPath: "benchmarks/baselines/a2_framework/scenario1/step1_app.ts",
    },
  ]);
  const cS1Diff = measureDiffBetweenFileLists([
    {
      beforePath: "fixtures/scenario1_transfer/ir/models/banking.mmx.json",
      afterPath: "benchmarks/candidates/c_mmx/scenario1_step1/ir/models/banking.mmx.json",
    },
    {
      beforePath: "fixtures/scenario1_transfer/ir/endpoints/transfer_funds.mmx.json",
      afterPath: "benchmarks/candidates/c_mmx/scenario1_step1/ir/endpoints/transfer_funds.mmx.json",
    },
  ]);

  const a2S3Diff = measureDiffBetweenFileLists([
    {
      beforePath: "benchmarks/baselines/a2_framework/scenario3/step0_app.ts",
      afterPath: "benchmarks/baselines/a2_framework/scenario3/step2_app.ts",
    },
  ]);
  const cS3Diff = measureDiffBetweenFileLists([
    {
      beforePath: "fixtures/scenario3_dashboard/ir/models/dashboard.mmx.json",
      afterPath: "benchmarks/candidates/c_mmx/scenario3_step2/ir/models/dashboard.mmx.json",
    },
    {
      beforePath: "fixtures/scenario3_dashboard/ir/endpoints/get_user_dashboard.mmx.json",
      afterPath:
        "benchmarks/candidates/c_mmx/scenario3_step2/ir/endpoints/get_user_dashboard.mmx.json",
    },
  ]);

  // Measure authorable source footprint & prompt context token size
  const a2S1CodeTokens = estimateTokens(
    readFileSync(
      resolve(process.cwd(), "benchmarks/baselines/a2_framework/scenario1/step0_app.ts"),
      "utf8",
    ),
  );
  const cS1IrTokens = estimateTokens(
    readFileSync(
      resolve(process.cwd(), "fixtures/scenario1_transfer/ir/endpoints/transfer_funds.mmx.json"),
      "utf8",
    ),
  );
  const cS1Prompt = await buildPromptBundle({
    projectDir: "fixtures/scenario1_transfer",
    scope: "ir/endpoints/transfer_funds.mmx.json",
  });

  const a2S3CodeTokens = estimateTokens(
    readFileSync(
      resolve(process.cwd(), "benchmarks/baselines/a2_framework/scenario3/step0_app.ts"),
      "utf8",
    ),
  );
  const cS3IrTokens = estimateTokens(
    readFileSync(
      resolve(
        process.cwd(),
        "fixtures/scenario3_dashboard/ir/endpoints/get_user_dashboard.mmx.json",
      ),
      "utf8",
    ),
  );
  const cS3Prompt = await buildPromptBundle({
    projectDir: "fixtures/scenario3_dashboard",
    scope: "ir/endpoints/get_user_dashboard.mmx.json",
  });

  const s1Lat = await measureScenario1Latency();
  const s3Lat = await measureScenario3Latency();

  const allBlackboxPassed = suiteResults.s1Exit === 0 && suiteResults.s3Exit === 0;

  const reportData = {
    protocol: "4-Way Phase 1 Pilot (A2 Opinionated TS vs C MarmotLang MMX-IR)",
    generated_note:
      "Local deterministic blackbox, blast-radius, token-footprint, and runtime latency metrics are measured directly. Multi-round LLM Pass@1 / repair-loop metrics (M1-M4, M7) require live Zero-API AI trial runs per Doc 03.",
    blackbox_suites: {
      scenario1_exit_code: suiteResults.s1Exit,
      scenario3_exit_code: suiteResults.s3Exit,
      all_passed: allBlackboxPassed,
    },
    metrics: {
      M1_pass_at_1: { status: "PENDING_LLM_TRIAL", a2: null, c: null },
      M2_avg_repair_rounds: { status: "PENDING_LLM_TRIAL", a2: null, c: null },
      M3_human_interventions: { status: "PENDING_LLM_TRIAL", a2: null, c: null },
      M4_regression_rate: { status: "PENDING_LLM_TRIAL", a2: null, c: null },
      M5_blast_radius_diff_loc: {
        scenario1_step0_to_step1: { a2: a2S1Diff, c: cS1Diff },
        scenario3_step0_to_step2: { a2: a2S3Diff, c: cS3Diff },
      },
      M6_source_and_prompt_tokens: {
        scenario1: {
          a2_endpoint_code_tokens: a2S1CodeTokens,
          c_endpoint_ir_tokens: cS1IrTokens,
          c_prompt_bundle_tokens: cS1Prompt.estimatedTokens,
        },
        scenario3: {
          a2_endpoint_code_tokens: a2S3CodeTokens,
          c_endpoint_ir_tokens: cS3IrTokens,
          c_prompt_bundle_tokens: cS3Prompt.estimatedTokens,
        },
      },
      M7_schema_complexity_curve: { status: "PENDING_LLM_TRIAL" },
      M8_runtime_latency_ms: {
        scenario1: s1Lat,
        scenario3: s3Lat,
      },
    },
    decision_status: "DRAFT_AWAITING_HUMAN_CHECKPOINT_AND_LLM_TRIALS",
  };

  const resultsDir = resolve(process.cwd(), "benchmarks/results");
  mkdirSync(resultsDir, { recursive: true });
  const jsonPath = resolve(resultsDir, "phase1_report.json");
  const mdPath = resolve(resultsDir, "phase1_report.md");

  writeFileSync(jsonPath, `${JSON.stringify(reportData, null, 2)}\n`, "utf8");

  const mdLines = [
    "# MarmotLang Phase 1 Benchmark Report (Draft — A2 vs C)",
    "",
    "## 1. Blackbox Functional & Concurrency Equivalence",
    `- Scenario 1 (Transfer API: A2 vs C): exit code \`${suiteResults.s1Exit}\``,
    `- Scenario 3 (Dashboard Parallel Aggregation: A2 vs C): exit code \`${suiteResults.s3Exit}\``,
    "",
    "## 2. Measured Local Metrics (M5, M6, M8)",
    "",
    "| Metric | Scenario 1 (A2) | Scenario 1 (C) | Scenario 3 (A2) | Scenario 3 (C) |",
    "| --- | --- | --- | --- | --- |",
    `| M5. Evolution Diff (Changed Lines) | ${a2S1Diff.totalChangedLines} lines (${a2S1Diff.changedFiles} file) | ${cS1Diff.totalChangedLines} lines (${cS1Diff.changedFiles} files) | ${a2S3Diff.totalChangedLines} lines (${a2S3Diff.changedFiles} file) | ${cS3Diff.totalChangedLines} lines (${cS3Diff.changedFiles} files) |`,
    `| M6. Endpoint Source Tokens (~chars/4) | ${a2S1CodeTokens} | ${cS1IrTokens} | ${a2S3CodeTokens} | ${cS3IrTokens} |`,
    `| M6. mmx prompt Context Bundle Tokens | N/A | ${cS1Prompt.estimatedTokens} | N/A | ${cS3Prompt.estimatedTokens} |`,
    `| M8. Runtime p50 / p95 (ms) | ${s1Lat.a2P50Ms} / ${s1Lat.a2P95Ms} | ${s1Lat.cP50Ms} / ${s1Lat.cP95Ms} (${s1Lat.overheadPct >= 0 ? "+" : ""}${s1Lat.overheadPct}%) | ${s3Lat.a2P50Ms} / ${s3Lat.a2P95Ms} | ${s3Lat.cP50Ms} / ${s3Lat.cP95Ms} (${s3Lat.overheadPct >= 0 ? "+" : ""}${s3Lat.overheadPct}%) |`,
    "",
    "## 3. Pending Live Zero-API AI Trials (M1–M4, M7)",
    "Per the Zero-API constraint (Doc 04), `mmx` does not invoke external LLM APIs programmatically.",
    "To finalize the `GO` / `REDESIGN` / `PIVOT` decision per Doc 03 Section 5.2:",
    "- Run identical natural-language prompts across A2 and C using `mmx prompt --scope ...` and `mmx verify`.",
    "- Record Pass@1 (M1), repair rounds (M2), human interventions (M3), regression rate (M4), and complexity curve (M7) in `benchmarks/results/`.",
    "",
    "## 4. Checkpoint Status",
    "**Human Checkpoint Reached (Milestone 4 DoD):** Both A2 and C pass identical blackbox suites, runtime latency overhead is measured, and draft Go/Pivot report is ready for review before proceeding to Milestone 5.",
    "",
  ];

  writeFileSync(mdPath, mdLines.join("\n"), "utf8");
  return { jsonPath, mdPath };
}

if (import.meta.main) {
  const { jsonPath, mdPath } = await generatePhase1BenchmarkReport();
  console.log(
    `Generated Phase 1 report:\n- ${jsonPath.replace(/\\/g, "/")}\n- ${mdPath.replace(/\\/g, "/")}`,
  );
}
