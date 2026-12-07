import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { createHmac } from "node:crypto";
import { createA1WebhookApp } from "../baselines/a1_raw/scenario2_webhook.ts";
import { createA2Scenario2WebhookApp } from "../baselines/a2_framework/scenario2/webhook_app.ts";
import { createA2Token } from "../baselines/a2_framework/shared/auth.ts";
import { createA2SqliteDatabase } from "../baselines/a2_framework/shared/db.ts";
import { createBNaiveWebhookApp } from "../baselines/b_naive_json/naive_runtime.ts";
import {
  type LoadedCAppFactory,
  type RequestApp,
  buildAndLoadCApp,
  wrapFetchAsRequestApp,
} from "./c_runner.ts";

const WEBHOOK_SECRET = "whsec_bench_secret";

interface Scenario2Target {
  readonly name: string;
  createHarness(): Promise<{
    app: RequestApp;
    seedPayment(row: { id: string; order_id: string; status: string }): void;
    mintToken(role: string): Promise<string>;
    close(): void;
  }>;
}

function signWebhookPayload(
  ts: string,
  eventId: string,
  orderId: string,
  action: string,
  secret = WEBHOOK_SECRET,
): string {
  return createHmac("sha256", secret).update(`${ts}:${eventId}:${orderId}:${action}`).digest("hex");
}

function registerScenario2BlackboxSuite(label: string, createTarget: () => Scenario2Target): void {
  describe(`Scenario 2 Blackbox Suite [${label}]`, () => {
    const target = createTarget();

    test("Validates HMAC signature, rejects expired timestamps (401) and bad input (400)", async () => {
      const h = await target.createHarness();
      try {
        h.seedPayment({
          id: "11111111-1111-4111-8111-111111111111",
          order_id: "ord-100",
          status: "PENDING",
        });

        // Missing headers -> 400
        const missingHdr = await h.app.request("/v1/webhooks/payment", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({
            event_id: "e1",
            order_id: "ord-100",
            action: "payment.succeeded",
          }),
        });
        expect(missingHdr.status).toBe(400);

        // Expired timestamp -> 401
        const oldTs = String(Math.floor(Date.now() / 1000) - 600);
        const expiredRes = await h.app.request("/v1/webhooks/payment", {
          method: "POST",
          headers: {
            "Content-Type": "application/json",
            "x-webhook-timestamp": oldTs,
            "x-webhook-signature": signWebhookPayload(
              oldTs,
              "evt-old",
              "ord-100",
              "payment.succeeded",
            ),
            "x-webhook-event-id": "evt-old",
          },
          body: JSON.stringify({
            event_id: "evt-old",
            order_id: "ord-100",
            action: "payment.succeeded",
          }),
        });
        expect(expiredRes.status).toBe(401);

        // Tampered HMAC -> 401
        const ts = String(Math.floor(Date.now() / 1000));
        const tamperedRes = await h.app.request("/v1/webhooks/payment", {
          method: "POST",
          headers: {
            "Content-Type": "application/json",
            "x-webhook-timestamp": ts,
            "x-webhook-signature": "tampered_hmac_value",
            "x-webhook-event-id": "evt-tampered",
          },
          body: JSON.stringify({
            event_id: "evt-tampered",
            order_id: "ord-100",
            action: "payment.succeeded",
          }),
        });
        expect(tamperedRes.status).toBe(401);
      } finally {
        h.close();
      }
    });

    test("Processes signed payment webhook cleanly and deduplicates via X-Webhook-Event-Id", async () => {
      const h = await target.createHarness();
      try {
        h.seedPayment({
          id: "11111111-1111-4111-8111-111111111111",
          order_id: "ord-200",
          status: "PENDING",
        });

        const ts = String(Math.floor(Date.now() / 1000));
        const sig = signWebhookPayload(ts, "evt-200", "ord-200", "payment.succeeded");
        const reqInit: RequestInit = {
          method: "POST",
          headers: {
            "Content-Type": "application/json",
            "x-webhook-timestamp": ts,
            "x-webhook-signature": sig,
            "x-webhook-event-id": "evt-200",
          },
          body: JSON.stringify({
            event_id: "evt-200",
            order_id: "ord-200",
            action: "payment.succeeded",
          }),
        };

        const res1 = await h.app.request("/v1/webhooks/payment", reqInit);
        expect(res1.status).toBe(200);
        const body1 = (await res1.json()) as {
          status: string;
          order_id: string;
          payment_status: string;
        };
        expect(body1).toEqual({ status: "processed", order_id: "ord-200", payment_status: "PAID" });

        // Duplicate event replay with same X-Webhook-Event-Id returns cached response cleanly
        const res2 = await h.app.request("/v1/webhooks/payment", reqInit);
        expect(res2.status).toBe(200);
        expect(await res2.json()).toEqual(body1);

        // Missing payment -> 404
        const sigMissing = signWebhookPayload(ts, "evt-missing", "ord-404", "payment.failed");
        const missingRes = await h.app.request("/v1/webhooks/payment", {
          method: "POST",
          headers: {
            "Content-Type": "application/json",
            "x-webhook-timestamp": ts,
            "x-webhook-signature": sigMissing,
            "x-webhook-event-id": "evt-missing",
          },
          body: JSON.stringify({
            event_id: "evt-missing",
            order_id: "ord-404",
            action: "payment.failed",
          }),
        });
        expect(missingRes.status).toBe(404);
      } finally {
        h.close();
      }
    });

    test("Retries transient failure -> isolates to DLQ (202), and enforces admin-only DLQ replay", async () => {
      const h = await target.createHarness();
      try {
        h.seedPayment({
          id: "22222222-2222-4222-8222-222222222222",
          order_id: "ord-dlq",
          status: "PENDING",
        });

        const ts = String(Math.floor(Date.now() / 1000));
        const sig = signWebhookPayload(ts, "evt-dlq", "ord-dlq", "force_fail");
        const dlqRes = await h.app.request("/v1/webhooks/payment", {
          method: "POST",
          headers: {
            "Content-Type": "application/json",
            "x-webhook-timestamp": ts,
            "x-webhook-signature": sig,
            "x-webhook-event-id": "evt-dlq",
          },
          body: JSON.stringify({
            event_id: "evt-dlq",
            order_id: "ord-dlq",
            action: "force_fail",
          }),
        });
        expect(dlqRes.status).toBe(202);
        const dlqBody = (await dlqRes.json()) as {
          status: string;
          event_id: string;
          dlq_id: string;
        };
        expect(dlqBody.status).toBe("dlq");
        expect(dlqBody.event_id).toBe("evt-dlq");
        expect(typeof dlqBody.dlq_id).toBe("string");

        // Unauthenticated replay -> 401
        const unauth = await h.app.request(`/v1/webhooks/dlq/${dlqBody.dlq_id}/replay`, {
          method: "POST",
        });
        expect(unauth.status).toBe(401);

        // Non-admin replay -> 403
        const userToken = await h.mintToken("user");
        const forbidden = await h.app.request(`/v1/webhooks/dlq/${dlqBody.dlq_id}/replay`, {
          method: "POST",
          headers: { Authorization: `Bearer ${userToken}` },
        });
        expect(forbidden.status).toBe(403);

        // Admin replay of nonexistent DLQ -> 404
        const adminToken = await h.mintToken("admin");
        const notFound = await h.app.request(
          "/v1/webhooks/dlq/99999999-9999-4999-8999-999999999999/replay",
          {
            method: "POST",
            headers: { Authorization: `Bearer ${adminToken}` },
          },
        );
        expect(notFound.status).toBe(404);

        // Admin replay of real DLQ -> 200
        const replayRes = await h.app.request(`/v1/webhooks/dlq/${dlqBody.dlq_id}/replay`, {
          method: "POST",
          headers: { Authorization: `Bearer ${adminToken}` },
        });
        expect(replayRes.status).toBe(200);
        const replayBody = (await replayRes.json()) as {
          dlq_id: string;
          order_id: string;
          replayed: boolean;
        };
        expect(replayBody).toEqual({
          dlq_id: dlqBody.dlq_id,
          order_id: "ord-dlq",
          replayed: true,
        });
      } finally {
        h.close();
      }
    });
  });
}

registerScenario2BlackboxSuite("A1: Raw TS (fetch + sqlite)", () => ({
  name: "A1",
  async createHarness() {
    const a1 = createA1WebhookApp(WEBHOOK_SECRET);
    return {
      app: wrapFetchAsRequestApp(a1.fetch),
      seedPayment: (row) => a1.seedPayment(row),
      mintToken: (role) => createA2Token({ sub: `sub-${role}`, role }),
      close: () => a1.close(),
    };
  },
}));

registerScenario2BlackboxSuite("A2: Opinionated TS (Hono+Drizzle+Zod)", () => ({
  name: "A2",
  async createHarness() {
    const db = createA2SqliteDatabase(":memory:");
    const { app } = createA2Scenario2WebhookApp({ db, webhookSecret: WEBHOOK_SECRET });
    return {
      app,
      seedPayment: (row) => db.seed("payments", [row]),
      mintToken: (role) => createA2Token({ sub: `sub-${role}`, role }),
      close: () => db.close(),
    };
  },
}));

registerScenario2BlackboxSuite("B: Naive JSON Spec", () => ({
  name: "B",
  async createHarness() {
    const db = createA2SqliteDatabase(":memory:");
    const { app } = createBNaiveWebhookApp({ db, webhookSecret: WEBHOOK_SECRET });
    return {
      app,
      seedPayment: (row) => db.seed("payments", [row]),
      mintToken: (role) => createA2Token({ sub: `sub-${role}`, role }),
      close: () => db.close(),
    };
  },
}));

let cS2Factory: LoadedCAppFactory | undefined;

describe("Scenario 2 C (MMX-IR) setup", () => {
  beforeAll(async () => {
    cS2Factory = await buildAndLoadCApp("fixtures/scenario2_webhook", "bench-c-s2");
  }, 20000);

  afterAll(() => {
    cS2Factory?.cleanup();
  });

  registerScenario2BlackboxSuite("C: MarmotLang (MMX-IR)", () => ({
    name: "C",
    async createHarness() {
      if (!cS2Factory) {
        throw new Error("C S2 factory not initialized");
      }
      const inst = cS2Factory.createInstance({ WEBHOOK_SECRET });
      return {
        app: inst.app,
        seedPayment: (row) => inst.seed("payments", [row]),
        mintToken: (role) =>
          cS2Factory?.mintToken({ sub: `sub-${role}`, role }) ?? Promise.resolve(""),
        close: () => inst.close(),
      };
    },
  }));
});
