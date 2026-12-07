import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import Decimal from "decimal.js";
import { eq } from "drizzle-orm";
import { runA1EtlJob } from "../baselines/a1_raw/scenario4_etl.ts";
import { runA2Scenario4EtlJob } from "../baselines/a2_framework/scenario4/etl_job.ts";
import { a2Schema } from "../baselines/a2_framework/shared/db.ts";
import { runBNaiveEtlJob } from "../baselines/b_naive_json/naive_runtime.ts";
import { type LoadedCJobRunner, buildAndLoadCJob, queryTableRows } from "./c_runner.ts";

const DUP_ORDER_ID = "11111111-1111-4111-8111-111111111111";
const USD_ORDER_ID = "22222222-2222-4222-8222-000000000001";
const CUSTOMER_ID = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";

interface Scenario4Result {
  readonly total_rows: number;
  readonly succeeded: number;
  readonly skipped: number;
  readonly failed: number;
  readonly duration_ms: number;
  getOrderRow(orderId: string): Promise<{ amount: string; krw_amount: string } | undefined>;
  getLatestRun(): Promise<
    { total_rows: number; succeeded: number; skipped: number; failed: number } | undefined
  >;
  close(): void;
}

function build10kCsvFixture(csvPath: string): void {
  const rows: string[] = ["order_id,customer_id,amount,currency,ordered_at"];
  // 3 duplicate rows for DUP_ORDER_ID: 500 -> 200 (skipped!) -> 800 (updated!)
  rows.push(`${DUP_ORDER_ID},${CUSTOMER_ID},500.00,KRW,2026-12-01T00:00:00.000Z`);
  rows.push(`${DUP_ORDER_ID},${CUSTOMER_ID},200.00,KRW,2026-12-01T00:01:00.000Z`);
  rows.push(`${DUP_ORDER_ID},${CUSTOMER_ID},800.00,KRW,2026-12-01T00:02:00.000Z`);

  // 9,992 distinct valid rows (odd indexes USD 10.00 -> 14000.00 KRW; even indexes KRW 15000.00)
  for (let i = 0; i < 9992; i += 1) {
    const hex = i.toString(16).padStart(12, "0");
    const orderId = `22222222-2222-4222-8222-${hex}`;
    const currency = i % 2 === 0 ? "KRW" : "USD";
    const amount = currency === "USD" ? "10.00" : "15000.00";
    rows.push(`${orderId},${CUSTOMER_ID},${amount},${currency},2026-12-01T01:00:00.000Z`);
  }

  // 5 malformed rows
  for (let bad = 0; bad < 5; bad += 1) {
    rows.push(`invalid-uuid-${bad},${CUSTOMER_ID},not-a-number,KRW,2026-12-01T01:00:00.000Z`);
  }
  writeFileSync(csvPath, `${rows.join("\n")}\n`, "utf8");
}

function registerScenario4BlackboxSuite(
  label: string,
  runTarget: (csvPath: string, dlqPath: string) => Promise<Scenario4Result>,
  getWorkDir: () => string,
  slug: string,
): void {
  describe(`Scenario 4 Blackbox Suite [${label}]`, () => {
    test("Streams 10,000 CSV rows, converts USD->KRW accurately, skips lower duplicate amount, writes 5 JSONL DLQ rows and etl_runs summary", async () => {
      const workDir = getWorkDir();
      const csvPath = resolve(workDir, `orders_10k_${slug}.csv`);
      const dlqPath = resolve(workDir, `error_rows_${slug}.jsonl`);
      build10kCsvFixture(csvPath);

      const res = await runTarget(csvPath, dlqPath);
      try {
        expect(res.total_rows).toBe(10000);
        expect(res.failed).toBe(5);
        expect(res.skipped).toBe(1);
        expect(res.succeeded).toBe(9994);

        const dlqLines = readFileSync(dlqPath, "utf8")
          .trim()
          .split(/\r?\n/)
          .filter((l) => l.length > 0);
        expect(dlqLines).toHaveLength(5);

        const dupRow = await res.getOrderRow(DUP_ORDER_ID);
        expect(dupRow).toBeDefined();
        expect(new Decimal(dupRow?.amount ?? "0").eq(new Decimal("800"))).toBe(true);

        const usdRow = await res.getOrderRow(USD_ORDER_ID);
        expect(usdRow).toBeDefined();
        expect(new Decimal(usdRow?.krw_amount ?? "0").eq(new Decimal("14000"))).toBe(true);

        const runSummary = await res.getLatestRun();
        expect(runSummary).toEqual({
          total_rows: 10000,
          succeeded: 9994,
          skipped: 1,
          failed: 5,
        });
      } finally {
        res.close();
      }
    }, 30000);
  });
}

const SUITE_TMP_DIR = resolve(process.cwd(), ".mmx-tmp/bench-s4-suite");
let cS4Runner: LoadedCJobRunner | undefined;

describe("Scenario 4 4-Way ETL Setup", () => {
  beforeAll(async () => {
    rmSync(SUITE_TMP_DIR, { recursive: true, force: true });
    mkdirSync(SUITE_TMP_DIR, { recursive: true });
    cS4Runner = await buildAndLoadCJob("fixtures/scenario4_etl", "bench-c-s4", "import_orders_etl");
  }, 20000);

  afterAll(() => {
    rmSync(SUITE_TMP_DIR, { recursive: true, force: true });
    cS4Runner?.cleanup();
  });

  registerScenario4BlackboxSuite(
    "A1: Raw TS (sqlite)",
    async (csvPath, dlqPath) => {
      const r = await runA1EtlJob({ sourcePath: csvPath, dlqPath, usdKrwRate: "1400" });
      return {
        total_rows: r.total_rows,
        succeeded: r.succeeded,
        skipped: r.skipped,
        failed: r.failed,
        duration_ms: r.duration_ms,
        getOrderRow: async (orderId) => r.getOrderRow(orderId),
        getLatestRun: async () => r.getLatestRun(),
        close: () => r.close(),
      };
    },
    () => SUITE_TMP_DIR,
    "a1",
  );

  registerScenario4BlackboxSuite(
    "A2: Opinionated TS (Drizzle+Zod)",
    async (csvPath, dlqPath) => {
      const r = await runA2Scenario4EtlJob({ sourcePath: csvPath, dlqPath, usdKrwRate: "1400" });
      return {
        total_rows: r.total_rows,
        succeeded: r.succeeded,
        skipped: r.skipped,
        failed: r.failed,
        duration_ms: r.duration_ms,
        async getOrderRow(orderId) {
          const rows = await r.db.orm
            .select()
            .from(a2Schema.orders_etl)
            .where(eq(a2Schema.orders_etl.order_id, orderId));
          const hit = rows[0];
          return hit ? { amount: hit.amount, krw_amount: hit.krw_amount } : undefined;
        },
        async getLatestRun() {
          const rows = await r.db.orm.select().from(a2Schema.etl_runs);
          const hit = rows[0];
          return hit
            ? {
                total_rows: hit.total_rows,
                succeeded: hit.succeeded,
                skipped: hit.skipped,
                failed: hit.failed,
              }
            : undefined;
        },
        close: () => r.db.close(),
      };
    },
    () => SUITE_TMP_DIR,
    "a2",
  );

  registerScenario4BlackboxSuite(
    "B: Naive JSON Spec",
    async (csvPath, dlqPath) => {
      const r = await runBNaiveEtlJob({ sourcePath: csvPath, dlqPath, usdKrwRate: "1400" });
      return {
        total_rows: r.total_rows,
        succeeded: r.succeeded,
        skipped: r.skipped,
        failed: r.failed,
        duration_ms: r.duration_ms,
        async getOrderRow(orderId) {
          const rows = await r.db.orm
            .select()
            .from(a2Schema.orders_etl)
            .where(eq(a2Schema.orders_etl.order_id, orderId));
          const hit = rows[0];
          return hit ? { amount: hit.amount, krw_amount: hit.krw_amount } : undefined;
        },
        async getLatestRun() {
          const rows = await r.db.orm.select().from(a2Schema.etl_runs);
          const hit = rows[0];
          return hit
            ? {
                total_rows: hit.total_rows,
                succeeded: hit.succeeded,
                skipped: hit.skipped,
                failed: hit.failed,
              }
            : undefined;
        },
        close: () => r.db.close(),
      };
    },
    () => SUITE_TMP_DIR,
    "b",
  );

  registerScenario4BlackboxSuite(
    "C: MarmotLang (MMX-IR)",
    async (csvPath, dlqPath) => {
      if (!cS4Runner) {
        throw new Error("C S4 runner not initialized");
      }
      const r = await cS4Runner.runJob({
        sourcePath: csvPath,
        dlqPath,
        env: {
          DATABASE_URL: "sqlite://:memory:",
          USD_KRW_RATE: "1400",
          AUTH_SECRET: "mmx-dev-secret",
        },
      });
      const schema = cS4Runner.schema;
      return {
        total_rows: r.total_rows,
        succeeded: r.succeeded,
        skipped: r.skipped,
        failed: r.failed,
        duration_ms: r.duration_ms,
        async getOrderRow(orderId) {
          const rows = await queryTableRows(r.db.orm, schema, "orders_etl", {
            col: "order_id",
            value: orderId,
          });
          const hit = rows[0];
          if (!hit || typeof hit.amount !== "string" || typeof hit.krw_amount !== "string") {
            return undefined;
          }
          return { amount: hit.amount, krw_amount: hit.krw_amount };
        },
        async getLatestRun() {
          const rows = await queryTableRows(r.db.orm, schema, "etl_runs");
          const hit = rows[0];
          if (
            !hit ||
            typeof hit.total_rows !== "number" ||
            typeof hit.succeeded !== "number" ||
            typeof hit.skipped !== "number" ||
            typeof hit.failed !== "number"
          ) {
            return undefined;
          }
          return {
            total_rows: hit.total_rows,
            succeeded: hit.succeeded,
            skipped: hit.skipped,
            failed: hit.failed,
          };
        },
        close: () => r.db.close(),
      };
    },
    () => SUITE_TMP_DIR,
    "c",
  );
});
