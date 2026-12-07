import { createHmac } from "node:crypto";
import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { buildPromptBundle } from "../src/cli/commands/prompt.ts";
import { createA1TransferApp } from "./baselines/a1_raw/scenario1_transfer.ts";
import { createA1WebhookApp } from "./baselines/a1_raw/scenario2_webhook.ts";
import { createA1DashboardApp } from "./baselines/a1_raw/scenario3_dashboard.ts";
import { runA1EtlJob } from "./baselines/a1_raw/scenario4_etl.ts";
import { createA1OrdersApp } from "./baselines/a1_raw/scenario5_orders.ts";
import { createA2Scenario1Step0App } from "./baselines/a2_framework/scenario1/step0_app.ts";
import { createA2Scenario2WebhookApp } from "./baselines/a2_framework/scenario2/webhook_app.ts";
import { createA2Scenario3Step0App } from "./baselines/a2_framework/scenario3/step0_app.ts";
import { runA2Scenario4EtlJob } from "./baselines/a2_framework/scenario4/etl_job.ts";
import { createA2Scenario5OrdersApp } from "./baselines/a2_framework/scenario5/orders_app.ts";
import { createA2Token } from "./baselines/a2_framework/shared/auth.ts";
import { createA2SqliteDatabase } from "./baselines/a2_framework/shared/db.ts";
import {
  createBNaiveDashboardApp,
  createBNaiveOrdersApp,
  createBNaiveTransferApp,
  createBNaiveWebhookApp,
  runBNaiveEtlJob,
} from "./baselines/b_naive_json/naive_runtime.ts";
import {
  type FetchLike,
  type RequestApp,
  buildAndLoadCApp,
  buildAndLoadCJob,
  wrapFetchAsRequestApp,
} from "./suites/c_runner.ts";

interface LineDiffStats {
  changedFiles: number;
  addedLines: number;
  removedLines: number;
  totalChangedLines: number;
}

interface LatencyPair {
  readonly p50Ms: number;
  readonly p95Ms: number;
}

interface FourWayLatency {
  readonly A1: LatencyPair;
  readonly A2: LatencyPair;
  readonly B: LatencyPair;
  readonly C: LatencyPair;
  readonly cVsA2P95OverheadPct: number;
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

function estimateTokensFromFiles(paths: string[]): number {
  let totalChars = 0;
  for (const p of paths) {
    totalChars += readFileSync(resolve(process.cwd(), p), "utf8").length;
  }
  return Math.ceil(totalChars / 4);
}

async function measureRequestLatency(
  iterations: number,
  runOnce: (i: number) => Promise<Response>,
): Promise<LatencyPair> {
  for (let i = 0; i < 20; i += 1) {
    const warm = await runOnce(-(i + 1));
    if (warm.status >= 400) {
      throw new Error(`Warmup request failed with status ${warm.status}`);
    }
  }
  const times: number[] = [];
  for (let i = 0; i < iterations; i += 1) {
    const t0 = performance.now();
    const res = await runOnce(i);
    if (res.status >= 400) {
      throw new Error(`Benchmark request failed with status ${res.status}`);
    }
    times.push(performance.now() - t0);
  }
  return {
    p50Ms: percentile(times, 50),
    p95Ms: percentile(times, 95),
  };
}

function overheadPct(a2: LatencyPair, c: LatencyPair): number {
  return a2.p95Ms > 0 ? Number((((c.p95Ms - a2.p95Ms) / a2.p95Ms) * 100).toFixed(2)) : 0;
}

async function measureScenario1FourWay(): Promise<FourWayLatency> {
  const iterations = 200;
  const fromId = "11111111-1111-4111-8111-111111111111";
  const toId = "22222222-2222-4222-8222-222222222222";
  const ownerA = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
  const ownerB = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";

  const a1 = createA1TransferApp(0);
  const a2Db = createA2SqliteDatabase(":memory:");
  const a2 = createA2Scenario1Step0App(a2Db);
  const bDb = createA2SqliteDatabase(":memory:");
  const b = createBNaiveTransferApp(0, bDb);
  const cFactory = await buildAndLoadCApp("fixtures/scenario1_transfer", "score-4w-s1");
  const cInst = cFactory.createInstance();

  const seedRows = [
    { id: fromId, owner_id: ownerA, balance: "100000.00", currency: "KRW" as const },
    { id: toId, owner_id: ownerB, balance: "0.00", currency: "KRW" as const },
  ];
  for (const r of seedRows) {
    a1.db.seedAccount(r);
  }
  a2Db.seed("accounts", seedRows);
  bDb.seed("accounts", seedRows);
  cInst.seed("accounts", seedRows);

  const a2Token = await createA2Token({ sub: ownerA, role: "user" });
  const cToken = await cFactory.mintToken({ sub: ownerA, role: "user" });
  const a1App = wrapFetchAsRequestApp(a1.fetch);

  try {
    const mkReq =
      (app: RequestApp, tok: string, prefix: string) =>
      (i: number): Promise<Response> | Response =>
        app.request("/v1/transfers", {
          method: "POST",
          headers: {
            "Content-Type": "application/json",
            Authorization: `Bearer ${tok}`,
            "Idempotency-Key": `${prefix}-${i}`,
          },
          body: JSON.stringify({ from_account_id: fromId, to_account_id: toId, amount: "1.00" }),
        });

    const A1 = await measureRequestLatency(iterations, async (i) => mkReq(a1App, a2Token, "a1")(i));
    const A2 = await measureRequestLatency(iterations, async (i) =>
      mkReq(a2.app, a2Token, "a2")(i),
    );
    const B = await measureRequestLatency(iterations, async (i) => mkReq(b.app, a2Token, "b")(i));
    const C = await measureRequestLatency(iterations, async (i) =>
      mkReq(cInst.app, cToken, "c")(i),
    );
    return { A1, A2, B, C, cVsA2P95OverheadPct: overheadPct(A2, C) };
  } finally {
    a1.db.close();
    a2Db.close();
    bDb.close();
    cInst.close();
    cFactory.cleanup();
  }
}

async function measureScenario2FourWay(): Promise<FourWayLatency> {
  const iterations = 200;
  const secret = "whsec_bench_score";

  const a1 = createA1WebhookApp(secret);
  const a2Db = createA2SqliteDatabase(":memory:");
  const a2 = createA2Scenario2WebhookApp({ db: a2Db, webhookSecret: secret });
  const bDb = createA2SqliteDatabase(":memory:");
  const b = createBNaiveWebhookApp({ db: bDb, webhookSecret: secret });
  const cFactory = await buildAndLoadCApp("fixtures/scenario2_webhook", "score-4w-s2");
  const cInst = cFactory.createInstance({ WEBHOOK_SECRET: secret });

  const seedRow = {
    id: "11111111-1111-4111-8111-111111111111",
    order_id: "ord-1",
    status: "PENDING",
  };
  a1.seedPayment(seedRow);
  a2Db.seed("payments", [seedRow]);
  bDb.seed("payments", [seedRow]);
  cInst.seed("payments", [seedRow]);

  const a1App = wrapFetchAsRequestApp(a1.fetch);
  const ts = String(Math.floor(Date.now() / 1000));

  try {
    const mkReq = (app: RequestApp, prefix: string) => async (i: number) => {
      const evt = `${prefix}-evt-${i}`;
      const sig = createHmac("sha256", secret)
        .update(`${ts}:${evt}:ord-1:payment.succeeded`)
        .digest("hex");
      return app.request("/v1/webhooks/payment", {
        method: "POST",
        headers: {
          "Content-Type": "application/json",
          "x-webhook-timestamp": ts,
          "x-webhook-signature": sig,
          "x-webhook-event-id": evt,
        },
        body: JSON.stringify({ event_id: evt, order_id: "ord-1", action: "payment.succeeded" }),
      });
    };

    const A1 = await measureRequestLatency(iterations, mkReq(a1App, "a1"));
    const A2 = await measureRequestLatency(iterations, mkReq(a2.app, "a2"));
    const B = await measureRequestLatency(iterations, mkReq(b.app, "b"));
    const C = await measureRequestLatency(iterations, mkReq(cInst.app, "c"));
    return { A1, A2, B, C, cVsA2P95OverheadPct: overheadPct(A2, C) };
  } finally {
    a1.close();
    a2Db.close();
    bDb.close();
    cInst.close();
    cFactory.cleanup();
  }
}

async function measureScenario3FourWay(): Promise<FourWayLatency> {
  const iterations = 200;
  const userId = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
  const mockFetch: FetchLike = async (input) => {
    const url = typeof input === "string" ? input : input instanceof URL ? input.href : input.url;
    if (url.includes("/users/")) {
      return Response.json({ name: "Alice", tier: "GOLD" }, { status: 200 });
    }
    return Response.json({ score: 780 }, { status: 200 });
  };

  const a1 = createA1DashboardApp({
    baseUrl: "http://mock.local",
    fetchImpl: mockFetch,
    mode: "step0",
  });
  const a2 = createA2Scenario3Step0App({
    profileServiceUrl: "http://mock.local",
    creditServiceUrl: "http://mock.local",
    fetchImpl: mockFetch,
  });
  const b = createBNaiveDashboardApp({
    baseUrl: "http://mock.local",
    fetchImpl: mockFetch,
    mode: "step0",
  });
  const cFactory = await buildAndLoadCApp("fixtures/scenario3_dashboard", "score-4w-s3");
  const cInst = cFactory.createInstance(
    { PROFILE_SERVICE_URL: "http://mock.local", CREDIT_SERVICE_URL: "http://mock.local" },
    mockFetch,
  );

  const a2Token = await createA2Token({ sub: userId, role: "user" });
  const cToken = await cFactory.mintToken({ sub: userId, role: "user" });
  const a1App = wrapFetchAsRequestApp(a1.fetch);

  try {
    const mkReq = (app: RequestApp, tok: string) => async () =>
      app.request(`/v1/dashboard/${userId}`, { headers: { Authorization: `Bearer ${tok}` } });

    const A1 = await measureRequestLatency(iterations, mkReq(a1App, a2Token));
    const A2 = await measureRequestLatency(iterations, mkReq(a2.app, a2Token));
    const B = await measureRequestLatency(iterations, mkReq(b.app, a2Token));
    const C = await measureRequestLatency(iterations, mkReq(cInst.app, cToken));
    return { A1, A2, B, C, cVsA2P95OverheadPct: overheadPct(A2, C) };
  } finally {
    cInst.close();
    cFactory.cleanup();
  }
}

async function measureScenario4FourWay(): Promise<{
  a1DurationMs: number;
  a2DurationMs: number;
  bDurationMs: number;
  cDurationMs: number;
  a2RowsPerSec: number;
  cRowsPerSec: number;
}> {
  const workDir = resolve(process.cwd(), ".mmx-tmp/score-4w-s4-csv");
  rmSync(workDir, { recursive: true, force: true });
  mkdirSync(workDir, { recursive: true });
  const csvPath = resolve(workDir, "orders_10k.csv");
  const customerId = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
  const rows = ["order_id,customer_id,amount,currency,ordered_at"];
  for (let i = 0; i < 9995; i += 1) {
    const hex = i.toString(16).padStart(12, "0");
    rows.push(
      `22222222-2222-4222-8222-${hex},${customerId},${i % 2 === 0 ? "15000.00" : "10.00"},${i % 2 === 0 ? "KRW" : "USD"},2026-12-01T01:00:00.000Z`,
    );
  }
  for (let bad = 0; bad < 5; bad += 1) {
    rows.push(`bad-${bad},${customerId},nan,KRW,2026-12-01T01:00:00.000Z`);
  }
  writeFileSync(csvPath, `${rows.join("\n")}\n`, "utf8");

  const cRunner = await buildAndLoadCJob(
    "fixtures/scenario4_etl",
    "score-4w-s4-c",
    "import_orders_etl",
  );
  try {
    const rA1 = await runA1EtlJob({
      sourcePath: csvPath,
      dlqPath: resolve(workDir, "dlq_a1.jsonl"),
      usdKrwRate: "1400",
    });
    rA1.close();

    const rA2 = await runA2Scenario4EtlJob({
      sourcePath: csvPath,
      dlqPath: resolve(workDir, "dlq_a2.jsonl"),
      usdKrwRate: "1400",
    });
    rA2.db.close();

    const rB = await runBNaiveEtlJob({
      sourcePath: csvPath,
      dlqPath: resolve(workDir, "dlq_b.jsonl"),
      usdKrwRate: "1400",
    });
    rB.db.close();

    const rC = await cRunner.runJob({
      sourcePath: csvPath,
      dlqPath: resolve(workDir, "dlq_c.jsonl"),
      env: {
        DATABASE_URL: "sqlite://:memory:",
        USD_KRW_RATE: "1400",
        AUTH_SECRET: "mmx-dev-secret",
      },
    });
    rC.db.close();

    return {
      a1DurationMs: rA1.duration_ms,
      a2DurationMs: rA2.duration_ms,
      bDurationMs: rB.duration_ms,
      cDurationMs: rC.duration_ms,
      a2RowsPerSec: rA2.duration_ms > 0 ? Math.round((10000 / rA2.duration_ms) * 1000) : 10000,
      cRowsPerSec: rC.duration_ms > 0 ? Math.round((10000 / rC.duration_ms) * 1000) : 10000,
    };
  } finally {
    cRunner.cleanup();
    rmSync(workDir, { recursive: true, force: true });
  }
}

async function measureScenario5FourWay(): Promise<FourWayLatency> {
  const iterations = 200;
  const userA = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
  const a1 = createA1OrdersApp();
  const a2Db = createA2SqliteDatabase(":memory:");
  const a2 = createA2Scenario5OrdersApp({ db: a2Db });
  const bDb = createA2SqliteDatabase(":memory:");
  const b = createBNaiveOrdersApp({ db: bDb });
  const cFactory = await buildAndLoadCApp("fixtures/scenario5_orders", "score-4w-s5");
  const cInst = cFactory.createInstance();

  const orders = Array.from({ length: 10 }, (_, idx) => ({
    id: `11111111-1111-4111-8111-00000000000${idx}`,
    customer_id: userA,
    status: "PAID" as const,
    total_amount: `${100 + idx * 10}.00`,
    deleted_at: null,
    created_at: `2026-12-01T00:00:0${idx}.000Z`,
  }));
  for (const o of orders) {
    a1.seedOrder(o);
  }
  a2Db.seed("orders", orders);
  bDb.seed("orders", orders);
  cInst.seed("orders", orders);

  const a2Token = await createA2Token({ sub: userA, role: "user" });
  const cToken = await cFactory.mintToken({ sub: userA, role: "user" });
  const a1App = wrapFetchAsRequestApp(a1.fetch);

  try {
    const mkReq = (app: RequestApp, tok: string) => async () =>
      app.request("/v1/orders?status=PAID&min_amount=120.00&limit=5", {
        headers: { Authorization: `Bearer ${tok}` },
      });

    const A1 = await measureRequestLatency(iterations, mkReq(a1App, a2Token));
    const A2 = await measureRequestLatency(iterations, mkReq(a2.app, a2Token));
    const B = await measureRequestLatency(iterations, mkReq(b.app, a2Token));
    const C = await measureRequestLatency(iterations, mkReq(cInst.app, cToken));
    return { A1, A2, B, C, cVsA2P95OverheadPct: overheadPct(A2, C) };
  } finally {
    a1.close();
    a2Db.close();
    bDb.close();
    cInst.close();
    cFactory.cleanup();
  }
}

function runSuite(file: string): { exitCode: number; passCount: number; failCount: number } {
  const proc = Bun.spawnSync(["bun", "test", file], { stdout: "pipe", stderr: "pipe" });
  const out = `${proc.stdout.toString()}\n${proc.stderr.toString()}`;
  const passMatch = /(\d+)\s+pass/.exec(out);
  const failMatch = /(\d+)\s+fail/.exec(out);
  return {
    exitCode: proc.exitCode,
    passCount: passMatch?.[1] ? Number.parseInt(passMatch[1], 10) : 0,
    failCount: failMatch?.[1] ? Number.parseInt(failMatch[1], 10) : 0,
  };
}

export async function generateFinalBenchmarkReport(): Promise<{
  jsonPath: string;
  mdPath: string;
}> {
  const s1 = runSuite("benchmarks/suites/scenario1_transfer.test.ts");
  const s2 = runSuite("benchmarks/suites/scenario2_webhook.test.ts");
  const s3 = runSuite("benchmarks/suites/scenario3_dashboard.test.ts");
  const s4 = runSuite("benchmarks/suites/scenario4_etl.test.ts");
  const s5 = runSuite("benchmarks/suites/scenario5_orders.test.ts");

  const diffS1 = {
    A2: measureDiffBetweenFileLists([
      {
        beforePath: "benchmarks/baselines/a2_framework/scenario1/step0_app.ts",
        afterPath: "benchmarks/baselines/a2_framework/scenario1/step1_app.ts",
      },
    ]),
    B: measureDiffBetweenFileLists([
      {
        beforePath: "benchmarks/baselines/b_naive_json/specs/scenario1_step0.json",
        afterPath: "benchmarks/baselines/b_naive_json/specs/scenario1_step1.json",
      },
    ]),
    C: measureDiffBetweenFileLists([
      {
        beforePath: "fixtures/scenario1_transfer/ir/models/banking.mmx.json",
        afterPath: "benchmarks/candidates/c_mmx/scenario1_step1/ir/models/banking.mmx.json",
      },
      {
        beforePath: "fixtures/scenario1_transfer/ir/endpoints/transfer_funds.mmx.json",
        afterPath:
          "benchmarks/candidates/c_mmx/scenario1_step1/ir/endpoints/transfer_funds.mmx.json",
      },
    ]),
  };

  const diffS3 = {
    A2: measureDiffBetweenFileLists([
      {
        beforePath: "benchmarks/baselines/a2_framework/scenario3/step0_app.ts",
        afterPath: "benchmarks/baselines/a2_framework/scenario3/step2_app.ts",
      },
    ]),
    B: measureDiffBetweenFileLists([
      {
        beforePath: "benchmarks/baselines/b_naive_json/specs/scenario3_step0.json",
        afterPath: "benchmarks/baselines/b_naive_json/specs/scenario3_step2.json",
      },
    ]),
    C: measureDiffBetweenFileLists([
      {
        beforePath: "fixtures/scenario3_dashboard/ir/models/dashboard.mmx.json",
        afterPath: "benchmarks/candidates/c_mmx/scenario3_step2/ir/models/dashboard.mmx.json",
      },
      {
        beforePath: "fixtures/scenario3_dashboard/ir/endpoints/get_user_dashboard.mmx.json",
        afterPath:
          "benchmarks/candidates/c_mmx/scenario3_step2/ir/endpoints/get_user_dashboard.mmx.json",
      },
    ]),
  };

  const promptS1 = await buildPromptBundle({
    projectDir: "fixtures/scenario1_transfer",
    scope: "ir/endpoints/transfer_funds.mmx.json",
  });
  const promptS2 = await buildPromptBundle({
    projectDir: "fixtures/scenario2_webhook",
    scope: "ir/endpoints/receive_payment_webhook.mmx.json",
  });
  const promptS3 = await buildPromptBundle({
    projectDir: "fixtures/scenario3_dashboard",
    scope: "ir/endpoints/get_user_dashboard.mmx.json",
  });
  const promptS4 = await buildPromptBundle({
    projectDir: "fixtures/scenario4_etl",
    scope: "ir/jobs/import_orders_etl.mmx.json",
  });
  const promptS5 = await buildPromptBundle({
    projectDir: "fixtures/scenario5_orders",
    scope: "ir/endpoints/list_orders.mmx.json",
  });

  const m6Tokens = {
    scenario1: {
      a1SourceTokens: estimateTokensFromFiles([
        "benchmarks/baselines/a1_raw/scenario1_transfer.ts",
      ]),
      a2SourceTokens: estimateTokensFromFiles([
        "benchmarks/baselines/a2_framework/scenario1/step0_app.ts",
      ]),
      bSpecTokens: estimateTokensFromFiles([
        "benchmarks/baselines/b_naive_json/specs/scenario1_step0.json",
      ]),
      cIrTokens: estimateTokensFromFiles([
        "fixtures/scenario1_transfer/ir/endpoints/transfer_funds.mmx.json",
      ]),
      cPromptBundleTokens: promptS1.estimatedTokens,
    },
    scenario2: {
      a1SourceTokens: estimateTokensFromFiles(["benchmarks/baselines/a1_raw/scenario2_webhook.ts"]),
      a2SourceTokens: estimateTokensFromFiles([
        "benchmarks/baselines/a2_framework/scenario2/webhook_app.ts",
      ]),
      bSpecTokens: estimateTokensFromFiles([
        "benchmarks/baselines/b_naive_json/specs/scenario2_webhook.json",
      ]),
      cIrTokens: estimateTokensFromFiles([
        "fixtures/scenario2_webhook/ir/endpoints/receive_payment_webhook.mmx.json",
        "fixtures/scenario2_webhook/ir/endpoints/replay_webhook_dlq.mmx.json",
      ]),
      cPromptBundleTokens: promptS2.estimatedTokens,
    },
    scenario3: {
      a1SourceTokens: estimateTokensFromFiles([
        "benchmarks/baselines/a1_raw/scenario3_dashboard.ts",
      ]),
      a2SourceTokens: estimateTokensFromFiles([
        "benchmarks/baselines/a2_framework/scenario3/step0_app.ts",
      ]),
      bSpecTokens: estimateTokensFromFiles([
        "benchmarks/baselines/b_naive_json/specs/scenario3_step0.json",
      ]),
      cIrTokens: estimateTokensFromFiles([
        "fixtures/scenario3_dashboard/ir/endpoints/get_user_dashboard.mmx.json",
      ]),
      cPromptBundleTokens: promptS3.estimatedTokens,
    },
    scenario4: {
      a1SourceTokens: estimateTokensFromFiles(["benchmarks/baselines/a1_raw/scenario4_etl.ts"]),
      a2SourceTokens: estimateTokensFromFiles([
        "benchmarks/baselines/a2_framework/scenario4/etl_job.ts",
      ]),
      bSpecTokens: estimateTokensFromFiles([
        "benchmarks/baselines/b_naive_json/specs/scenario4_etl.json",
      ]),
      cIrTokens: estimateTokensFromFiles([
        "fixtures/scenario4_etl/ir/jobs/import_orders_etl.mmx.json",
      ]),
      cPromptBundleTokens: promptS4.estimatedTokens,
    },
    scenario5: {
      a1SourceTokens: estimateTokensFromFiles(["benchmarks/baselines/a1_raw/scenario5_orders.ts"]),
      a2SourceTokens: estimateTokensFromFiles([
        "benchmarks/baselines/a2_framework/scenario5/orders_app.ts",
      ]),
      bSpecTokens: estimateTokensFromFiles([
        "benchmarks/baselines/b_naive_json/specs/scenario5_orders.json",
      ]),
      cIrTokens: estimateTokensFromFiles([
        "fixtures/scenario5_orders/ir/endpoints/create_order.mmx.json",
        "fixtures/scenario5_orders/ir/endpoints/list_orders.mmx.json",
        "fixtures/scenario5_orders/ir/endpoints/get_order.mmx.json",
        "fixtures/scenario5_orders/ir/endpoints/update_order_status.mmx.json",
        "fixtures/scenario5_orders/ir/endpoints/delete_order.mmx.json",
      ]),
      cPromptBundleTokens: promptS5.estimatedTokens,
    },
  };

  const latS1 = await measureScenario1FourWay();
  const latS2 = await measureScenario2FourWay();
  const latS3 = await measureScenario3FourWay();
  const etlS4 = await measureScenario4FourWay();
  const latS5 = await measureScenario5FourWay();

  const totalPassed = s1.passCount + s2.passCount + s3.passCount + s4.passCount + s5.passCount;
  const totalFailed = s1.failCount + s2.failCount + s3.failCount + s4.failCount + s5.failCount;
  const allSuitesPassed =
    s1.exitCode === 0 &&
    s2.exitCode === 0 &&
    s3.exitCode === 0 &&
    s4.exitCode === 0 &&
    s5.exitCode === 0;

  const report = {
    protocol:
      "4-Way Full Benchmark (A1 Raw TS, A2 Hono+Drizzle+Zod, B Naive JSON, C MarmotLang MMX-IR) across Scenarios 1-5",
    blackbox_suites: {
      scenario1: s1,
      scenario2: s2,
      scenario3: s3,
      scenario4: s4,
      scenario5: s5,
      total_passed: totalPassed,
      total_failed: totalFailed,
      all_passed: allSuitesPassed,
    },
    metrics: {
      M1_pass_at_1: { status: "PENDING_LLM_TRIAL" },
      M2_avg_repair_rounds: { status: "PENDING_LLM_TRIAL" },
      M3_human_interventions: { status: "PENDING_LLM_TRIAL" },
      M4_regression_rate: { status: "PENDING_LLM_TRIAL" },
      M5_blast_radius_diff_loc: {
        scenario1_step0_to_step1: diffS1,
        scenario3_step0_to_step2: diffS3,
      },
      M6_source_and_prompt_tokens: m6Tokens,
      M7_schema_complexity_curve: { status: "PENDING_LLM_TRIAL" },
      M8_runtime_performance: {
        scenario1_transfer_ms: latS1,
        scenario2_webhook_ms: latS2,
        scenario3_dashboard_ms: latS3,
        scenario4_10k_etl: etlS4,
        scenario5_orders_query_ms: latS5,
      },
    },
    limitations: [
      "M1-M4 and M7 require live Zero-API interactive LLM trials and remain marked PENDING_LLM_TRIAL.",
      "PostgreSQL live container testing (--pg) was not executed because Docker is unavailable in this environment.",
    ],
  };

  const resultsDir = resolve(process.cwd(), "benchmarks/results");
  mkdirSync(resultsDir, { recursive: true });
  const jsonPath = resolve(resultsDir, "final_benchmark_report.json");
  const mdPath = resolve(resultsDir, "final_benchmark_report.md");

  writeFileSync(jsonPath, `${JSON.stringify(report, null, 2)}\n`, "utf8");

  const md = [
    "# MarmotLang v0.1 Final 4-Way Benchmark Report",
    "",
    "Comparison Groups: **A1** (Raw TS `fetch`+SQLite), **A2** (Hono+Drizzle+Zod), **B** (Naive JSON Spec Interpreter), **C** (MarmotLang `MMX-IR`).",
    "",
    "## 1. 4-Way Blackbox Test Matrix (Scenarios 1–5)",
    "",
    "| Scenario | Exit Code | Passed | Failed |",
    "| --- | --- | --- | --- |",
    `| Scenario 1: Banking Transfer + Concurrency | ${s1.exitCode} | ${s1.passCount} | ${s1.failCount} |`,
    `| Scenario 2: Webhook HMAC + Retry + DLQ | ${s2.exitCode} | ${s2.passCount} | ${s2.failCount} |`,
    `| Scenario 3: Dashboard Aggregation + Timeout | ${s3.exitCode} | ${s3.passCount} | ${s3.failCount} |`,
    `| Scenario 4: 10,000-Row CSV ETL Stream | ${s4.exitCode} | ${s4.passCount} | ${s4.failCount} |`,
    `| Scenario 5: Orders CRUD + RBAC + Filters | ${s5.exitCode} | ${s5.passCount} | ${s5.failCount} |`,
    `| **Total** | **${allSuitesPassed ? 0 : 1}** | **${totalPassed}** | **${totalFailed}** |`,
    "",
    "## 2. M5 Evolution Blast-Radius Diff & M6 Token Footprint",
    "",
    "| Scenario | Diff LOC (A2 / B / C) | Source Tokens (A1 / A2 / B / C IR) | `mmx prompt` Compact Tokens (C) |",
    "| --- | --- | --- | --- |",
    `| Scenario 1 | ${diffS1.A2.totalChangedLines} / ${diffS1.B.totalChangedLines} / ${diffS1.C.totalChangedLines} | ${m6Tokens.scenario1.a1SourceTokens} / ${m6Tokens.scenario1.a2SourceTokens} / ${m6Tokens.scenario1.bSpecTokens} / ${m6Tokens.scenario1.cIrTokens} | ${m6Tokens.scenario1.cPromptBundleTokens} |`,
    `| Scenario 2 | N/A | ${m6Tokens.scenario2.a1SourceTokens} / ${m6Tokens.scenario2.a2SourceTokens} / ${m6Tokens.scenario2.bSpecTokens} / ${m6Tokens.scenario2.cIrTokens} | ${m6Tokens.scenario2.cPromptBundleTokens} |`,
    `| Scenario 3 | ${diffS3.A2.totalChangedLines} / ${diffS3.B.totalChangedLines} / ${diffS3.C.totalChangedLines} | ${m6Tokens.scenario3.a1SourceTokens} / ${m6Tokens.scenario3.a2SourceTokens} / ${m6Tokens.scenario3.bSpecTokens} / ${m6Tokens.scenario3.cIrTokens} | ${m6Tokens.scenario3.cPromptBundleTokens} |`,
    `| Scenario 4 | N/A | ${m6Tokens.scenario4.a1SourceTokens} / ${m6Tokens.scenario4.a2SourceTokens} / ${m6Tokens.scenario4.bSpecTokens} / ${m6Tokens.scenario4.cIrTokens} | ${m6Tokens.scenario4.cPromptBundleTokens} |`,
    `| Scenario 5 | N/A | ${m6Tokens.scenario5.a1SourceTokens} / ${m6Tokens.scenario5.a2SourceTokens} / ${m6Tokens.scenario5.bSpecTokens} / ${m6Tokens.scenario5.cIrTokens} | ${m6Tokens.scenario5.cPromptBundleTokens} |`,
    "",
    "## 3. M8 Runtime Latency (p50 / p95 ms) & 10k ETL Throughput",
    "",
    "| Scenario | A1 (Raw) | A2 (Hono+Drizzle+Zod) | B (Naive JSON) | C (MarmotLang) | C vs A2 p95 Delta |",
    "| --- | --- | --- | --- | --- | --- |",
    `| S1 Transfer | ${latS1.A1.p50Ms} / ${latS1.A1.p95Ms} ms | ${latS1.A2.p50Ms} / ${latS1.A2.p95Ms} ms | ${latS1.B.p50Ms} / ${latS1.B.p95Ms} ms | ${latS1.C.p50Ms} / ${latS1.C.p95Ms} ms | ${latS1.cVsA2P95OverheadPct >= 0 ? "+" : ""}${latS1.cVsA2P95OverheadPct}% |`,
    `| S2 Webhook | ${latS2.A1.p50Ms} / ${latS2.A1.p95Ms} ms | ${latS2.A2.p50Ms} / ${latS2.A2.p95Ms} ms | ${latS2.B.p50Ms} / ${latS2.B.p95Ms} ms | ${latS2.C.p50Ms} / ${latS2.C.p95Ms} ms | ${latS2.cVsA2P95OverheadPct >= 0 ? "+" : ""}${latS2.cVsA2P95OverheadPct}% |`,
    `| S3 Dashboard | ${latS3.A1.p50Ms} / ${latS3.A1.p95Ms} ms | ${latS3.A2.p50Ms} / ${latS3.A2.p95Ms} ms | ${latS3.B.p50Ms} / ${latS3.B.p95Ms} ms | ${latS3.C.p50Ms} / ${latS3.C.p95Ms} ms | ${latS3.cVsA2P95OverheadPct >= 0 ? "+" : ""}${latS3.cVsA2P95OverheadPct}% |`,
    `| S4 10k ETL | ${etlS4.a1DurationMs} ms | ${etlS4.a2DurationMs} ms (${etlS4.a2RowsPerSec} rows/s) | ${etlS4.bDurationMs} ms | ${etlS4.cDurationMs} ms (${etlS4.cRowsPerSec} rows/s) | N/A (Batch) |`,
    `| S5 Orders Query | ${latS5.A1.p50Ms} / ${latS5.A1.p95Ms} ms | ${latS5.A2.p50Ms} / ${latS5.A2.p95Ms} ms | ${latS5.B.p50Ms} / ${latS5.B.p95Ms} ms | ${latS5.C.p50Ms} / ${latS5.C.p95Ms} ms | ${latS5.cVsA2P95OverheadPct >= 0 ? "+" : ""}${latS5.cVsA2P95OverheadPct}% |`,
    "",
    "## 4. Pending Multi-Round AI Metrics (Zero-API Protocol)",
    "- **M1 (Pass@1), M2 (Avg Repair Rounds), M3 (Human Interventions), M4 (Regression Rate), M7 (Schema Complexity Curve)**: Marked `PENDING_LLM_TRIAL` because `mmx` strictly enforces Zero-API / Zero-MCP offline CLI boundaries.",
    "- **PostgreSQL `--pg` mode**: Requires Docker (`Testcontainers`) or `TEST_DATABASE_URL`, not executed locally because Docker is unavailable in this environment.",
    "",
  ];

  writeFileSync(mdPath, md.join("\n"), "utf8");
  return { jsonPath, mdPath };
}

export async function generatePhase1BenchmarkReport(): Promise<{
  jsonPath: string;
  mdPath: string;
}> {
  return generateFinalBenchmarkReport();
}

if (import.meta.main) {
  const { jsonPath, mdPath } = await generateFinalBenchmarkReport();
  console.log(
    `Generated Final 4-Way Benchmark report:\n- ${jsonPath.replace(/\\/g, "/")}\n- ${mdPath.replace(/\\/g, "/")}`,
  );
}
