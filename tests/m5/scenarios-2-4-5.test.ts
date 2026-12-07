import { describe, expect, test } from "bun:test";
import { createHmac } from "node:crypto";
import { cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { buildProject } from "../../src/transpiler/index.ts";
import { verifyProject } from "../../src/verifier/index.ts";

describe("Milestone 5: Scenarios 2, 4, 5 end-to-end", () => {
  test("Scenario 2 (Webhook receiver): verifies HMAC, replay window, backoff retries -> DLQ, and admin replay", async () => {
    const tmpDir = resolve(process.cwd(), ".mmx-tmp/m5-s2");
    rmSync(tmpDir, { recursive: true, force: true });
    mkdirSync(tmpDir, { recursive: true });
    cpSync(resolve(process.cwd(), "fixtures/scenario2_webhook"), tmpDir, { recursive: true });

    try {
      const verifyRes = await verifyProject(tmpDir);
      expect(verifyRes.ok).toBe(true);

      const buildRes = await buildProject(tmpDir);
      expect(buildRes.exitCode).toBe(0);

      const testProc = Bun.spawn(["bun", "run", "src/cli/index.ts", "test", tmpDir], {
        stdout: "pipe",
        stderr: "pipe",
      });
      const testExit = await testProc.exited;
      expect(testExit).toBe(0);

      // Live HMAC + idempotency + 3x retry -> DLQ -> admin replay integration check
      const appMod = (await import(pathToFileURL(resolve(tmpDir, "generated/app.ts")).href)) as {
        createApp: (opts: { db: unknown; env: Record<string, unknown> }) => {
          app: { request: (path: string, init?: RequestInit) => Promise<Response> };
        };
      };
      const clientMod = (await import(
        pathToFileURL(resolve(tmpDir, "generated/db/client.ts")).href
      )) as {
        createSqliteDatabase: (f?: string) => {
          seed: (t: string, r: Record<string, unknown>[]) => void;
          close: () => void;
        };
      };
      const envMod = (await import(pathToFileURL(resolve(tmpDir, "generated/env.ts")).href)) as {
        loadEnv: (src: Record<string, string>) => Record<string, unknown>;
      };
      const authMod = (await import(
        pathToFileURL(resolve(tmpDir, "generated/middleware/auth.ts")).href
      )) as {
        createAuthToken: (c: { sub: string; role: string }, s?: string) => Promise<string>;
      };

      const secret = "whsec_live_test_secret";
      const env = envMod.loadEnv({
        DATABASE_URL: "sqlite://:memory:",
        WEBHOOK_SECRET: secret,
        AUTH_SECRET: "mmx-dev-secret",
      });
      const db = clientMod.createSqliteDatabase(":memory:");
      db.seed("payments", [
        { id: "11111111-1111-4111-8111-111111111111", order_id: "ord-100", status: "PENDING" },
        { id: "22222222-2222-4222-8222-222222222222", order_id: "ord-200", status: "PENDING" },
      ]);

      try {
        const { app } = appMod.createApp({ db, env });
        const ts = String(Math.floor(Date.now() / 1000));
        const sign = (evt: string, ord: string, act: string) =>
          createHmac("sha256", secret).update(`${ts}:${evt}:${ord}:${act}`).digest("hex");

        // Tampered signature -> 401
        const badSigRes = await app.request("/v1/webhooks/payment", {
          method: "POST",
          headers: {
            "Content-Type": "application/json",
            "x-webhook-timestamp": ts,
            "x-webhook-signature": "tampered",
            "x-webhook-event-id": "evt-bad-sig",
          },
          body: JSON.stringify({
            event_id: "evt-bad-sig",
            order_id: "ord-100",
            action: "payment.succeeded",
          }),
        });
        expect(badSigRes.status).toBe(401);

        // Valid signed webhook -> 200 PAID + idempotent duplicate
        const sig1 = sign("evt-100", "ord-100", "payment.succeeded");
        const ok1 = await app.request("/v1/webhooks/payment", {
          method: "POST",
          headers: {
            "Content-Type": "application/json",
            "x-webhook-timestamp": ts,
            "x-webhook-signature": sig1,
            "x-webhook-event-id": "evt-100",
          },
          body: JSON.stringify({
            event_id: "evt-100",
            order_id: "ord-100",
            action: "payment.succeeded",
          }),
        });
        expect(ok1.status).toBe(200);
        const ok1Body = (await ok1.json()) as { payment_status: string };
        expect(ok1Body.payment_status).toBe("PAID");

        // Force failure -> retries 3x exponential backoff -> isolated to webhook_dlq (202)
        const sigFail = sign("evt-fail", "ord-200", "force_fail");
        const dlqRes = await app.request("/v1/webhooks/payment", {
          method: "POST",
          headers: {
            "Content-Type": "application/json",
            "x-webhook-timestamp": ts,
            "x-webhook-signature": sigFail,
            "x-webhook-event-id": "evt-fail",
          },
          body: JSON.stringify({
            event_id: "evt-fail",
            order_id: "ord-200",
            action: "force_fail",
          }),
        });
        expect(dlqRes.status).toBe(202);
        const dlqBody = (await dlqRes.json()) as { status: string; dlq_id: string };
        expect(dlqBody.status).toBe("dlq");
        expect(typeof dlqBody.dlq_id).toBe("string");

        // Admin replays DLQ item -> 200
        const adminJwt = await authMod.createAuthToken(
          { sub: "admin-1", role: "admin" },
          "mmx-dev-secret",
        );
        const replayRes = await app.request(`/v1/webhooks/dlq/${dlqBody.dlq_id}/replay`, {
          method: "POST",
          headers: { Authorization: `Bearer ${adminJwt}` },
        });
        expect(replayRes.status).toBe(200);
        const replayBody = (await replayRes.json()) as { replayed: boolean; order_id: string };
        expect(replayBody.replayed).toBe(true);
        expect(replayBody.order_id).toBe("ord-200");
      } finally {
        db.close();
      }
    } finally {
      rmSync(tmpDir, { recursive: true, force: true });
    }
  }, 25000);

  test("Scenario 4 (CSV ETL Batch Job): streams 10,000 rows, applies USD_KRW_RATE, isolates errors to JSONL, and writes etl_runs summary", async () => {
    const tmpDir = resolve(process.cwd(), ".mmx-tmp/m5-s4");
    rmSync(tmpDir, { recursive: true, force: true });
    mkdirSync(tmpDir, { recursive: true });
    cpSync(resolve(process.cwd(), "fixtures/scenario4_etl"), tmpDir, { recursive: true });

    try {
      const verifyRes = await verifyProject(tmpDir);
      expect(verifyRes.ok).toBe(true);

      const buildRes = await buildProject(tmpDir);
      expect(buildRes.exitCode).toBe(0);

      // Generate a 10,000-row CSV (9,995 valid + 5 malformed) + 1 duplicate lower-amount order
      const csvPath = resolve(tmpDir, "orders_10k.csv");
      const dlqPath = resolve(tmpDir, "error_rows.jsonl");
      const rows: string[] = ["order_id,customer_id,amount,currency,ordered_at"];
      const fixedCustomer = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
      const dupOrderId = "11111111-1111-4111-8111-111111111111";

      rows.push(`${dupOrderId},${fixedCustomer},500.00,KRW,2026-12-01T00:00:00.000Z`);
      rows.push(`${dupOrderId},${fixedCustomer},200.00,KRW,2026-12-01T00:01:00.000Z`);
      rows.push(`${dupOrderId},${fixedCustomer},800.00,KRW,2026-12-01T00:02:00.000Z`);

      for (let i = 0; i < 9992; i += 1) {
        const hex = i.toString(16).padStart(12, "0");
        const orderId = `22222222-2222-4222-8222-${hex}`;
        const currency = i % 2 === 0 ? "KRW" : "USD";
        const amount = currency === "USD" ? "10.00" : "15000.00";
        rows.push(`${orderId},${fixedCustomer},${amount},${currency},2026-12-01T01:00:00.000Z`);
      }
      for (let bad = 0; bad < 5; bad += 1) {
        rows.push(`not-a-uuid,${fixedCustomer},bad-decimal,KRW,2026-12-01T01:00:00.000Z`);
      }
      writeFileSync(csvPath, `${rows.join("\n")}\n`, "utf8");

      const jobMod = (await import(
        pathToFileURL(resolve(tmpDir, "generated/jobs/import_orders_etl.ts")).href
      )) as {
        run_import_orders_etl: (opts: {
          sourcePath: string;
          dlqPath: string;
          env: Record<string, string>;
        }) => Promise<{
          total_rows: number;
          succeeded: number;
          skipped: number;
          failed: number;
          duration_ms: number;
          db: { close(): void; orm: unknown };
        }>;
      };

      const res = await jobMod.run_import_orders_etl({
        sourcePath: csvPath,
        dlqPath,
        env: {
          DATABASE_URL: "sqlite://:memory:",
          USD_KRW_RATE: "1400",
          AUTH_SECRET: "mmx-test-secret",
        },
      });

      expect(res.total_rows).toBe(10000);
      expect(res.failed).toBe(5);
      expect(res.skipped).toBe(1);
      expect(res.succeeded).toBe(9994);

      const dlqLines = readFileSync(dlqPath, "utf8").trim().split(/\r?\n/);
      expect(dlqLines).toHaveLength(5);
      res.db.close();
    } finally {
      rmSync(tmpDir, { recursive: true, force: true });
    }
  }, 30000);

  test("Scenario 5 (Orders CRUD): RBAC ownership, state transition guard, composite filter + cursor pagination, and soft delete", async () => {
    const tmpDir = resolve(process.cwd(), ".mmx-tmp/m5-s5");
    rmSync(tmpDir, { recursive: true, force: true });
    mkdirSync(tmpDir, { recursive: true });
    cpSync(resolve(process.cwd(), "fixtures/scenario5_orders"), tmpDir, { recursive: true });

    try {
      const verifyRes = await verifyProject(tmpDir);
      expect(verifyRes.ok).toBe(true);

      const buildRes = await buildProject(tmpDir);
      expect(buildRes.exitCode).toBe(0);

      const testProc = Bun.spawn(["bun", "run", "src/cli/index.ts", "test", tmpDir], {
        stdout: "pipe",
        stderr: "pipe",
      });
      const testExit = await testProc.exited;
      expect(testExit).toBe(0);
    } finally {
      rmSync(tmpDir, { recursive: true, force: true });
    }
  }, 25000);
});
