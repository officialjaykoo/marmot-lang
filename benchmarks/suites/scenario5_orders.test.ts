import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { createA1OrdersApp } from "../baselines/a1_raw/scenario5_orders.ts";
import { createA2Scenario5OrdersApp } from "../baselines/a2_framework/scenario5/orders_app.ts";
import { createA2Token } from "../baselines/a2_framework/shared/auth.ts";
import { createA2SqliteDatabase } from "../baselines/a2_framework/shared/db.ts";
import { createBNaiveOrdersApp } from "../baselines/b_naive_json/naive_runtime.ts";
import {
  type LoadedCAppFactory,
  type RequestApp,
  buildAndLoadCApp,
  wrapFetchAsRequestApp,
} from "./c_runner.ts";

const USER_A = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const USER_B = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
const ADMIN_1 = "cccccccc-cccc-4ccc-8ccc-cccccccccccc";

interface Scenario5Target {
  readonly name: string;
  createHarness(): Promise<{
    app: RequestApp;
    seedOrder(row: {
      id: string;
      customer_id: string;
      status: string;
      total_amount: string;
      deleted_at: string | null;
      created_at?: string;
    }): void;
    mintToken(sub: string, role: string): Promise<string>;
    close(): void;
  }>;
}

function registerScenario5BlackboxSuite(label: string, createTarget: () => Scenario5Target): void {
  describe(`Scenario 5 Blackbox Suite [${label}]`, () => {
    const target = createTarget();

    test("Enforces auth (401/403), owner-scoped GET/PATCH, and valid state transitions (409 on invalid)", async () => {
      const h = await target.createHarness();
      try {
        // Unauthenticated -> 401
        const noAuth = await h.app.request("/v1/orders");
        expect(noAuth.status).toBe(401);

        // Wrong role -> 403
        const guestToken = await h.mintToken(USER_A, "guest");
        const guestRes = await h.app.request("/v1/orders", {
          headers: { Authorization: `Bearer ${guestToken}` },
        });
        expect(guestRes.status).toBe(403);

        const userAToken = await h.mintToken(USER_A, "user");
        const userBToken = await h.mintToken(USER_B, "user");
        const adminToken = await h.mintToken(ADMIN_1, "admin");

        // Invalid amount -> 400
        const badCreate = await h.app.request("/v1/orders", {
          method: "POST",
          headers: { "Content-Type": "application/json", Authorization: `Bearer ${userAToken}` },
          body: JSON.stringify({ total_amount: "-10.00" }),
        });
        expect(badCreate.status).toBe(400);

        // Create valid order as User A -> 201 PENDING
        const createRes = await h.app.request("/v1/orders", {
          method: "POST",
          headers: { "Content-Type": "application/json", Authorization: `Bearer ${userAToken}` },
          body: JSON.stringify({ total_amount: "250.00" }),
        });
        expect(createRes.status).toBe(201);
        const created = (await createRes.json()) as {
          id: string;
          customer_id: string;
          status: string;
          total_amount: string;
        };
        expect(created.customer_id).toBe(USER_A);
        expect(created.status).toBe("PENDING");
        expect(created.total_amount).toBe("250.00");

        // Owner can GET -> 200
        const getOwn = await h.app.request(`/v1/orders/${created.id}`, {
          headers: { Authorization: `Bearer ${userAToken}` },
        });
        expect(getOwn.status).toBe(200);

        // Other user cannot GET -> 403
        const getOther = await h.app.request(`/v1/orders/${created.id}`, {
          headers: { Authorization: `Bearer ${userBToken}` },
        });
        expect(getOther.status).toBe(403);

        // Admin can GET -> 200
        const getAdmin = await h.app.request(`/v1/orders/${created.id}`, {
          headers: { Authorization: `Bearer ${adminToken}` },
        });
        expect(getAdmin.status).toBe(200);

        // Invalid transition PENDING -> SHIPPED -> 409
        const badTrans = await h.app.request(`/v1/orders/${created.id}/status`, {
          method: "PATCH",
          headers: { "Content-Type": "application/json", Authorization: `Bearer ${userAToken}` },
          body: JSON.stringify({ status: "SHIPPED" }),
        });
        expect(badTrans.status).toBe(409);

        // Valid transition PENDING -> PAID -> SHIPPED -> 200
        const paidRes = await h.app.request(`/v1/orders/${created.id}/status`, {
          method: "PATCH",
          headers: { "Content-Type": "application/json", Authorization: `Bearer ${userAToken}` },
          body: JSON.stringify({ status: "PAID" }),
        });
        expect(paidRes.status).toBe(200);

        const shippedRes = await h.app.request(`/v1/orders/${created.id}/status`, {
          method: "PATCH",
          headers: { "Content-Type": "application/json", Authorization: `Bearer ${userAToken}` },
          body: JSON.stringify({ status: "SHIPPED" }),
        });
        expect(shippedRes.status).toBe(200);

        // Reverse transition SHIPPED -> PAID -> 409
        const revRes = await h.app.request(`/v1/orders/${created.id}/status`, {
          method: "PATCH",
          headers: { "Content-Type": "application/json", Authorization: `Bearer ${userAToken}` },
          body: JSON.stringify({ status: "PAID" }),
        });
        expect(revRes.status).toBe(409);
      } finally {
        h.close();
      }
    });

    test("Filters with composite criteria + decimal min_amount + cursor pagination and enforces soft delete visibility", async () => {
      const h = await target.createHarness();
      try {
        h.seedOrder({
          id: "11111111-1111-4111-8111-111111111111",
          customer_id: USER_A,
          status: "PAID",
          total_amount: "90.00",
          deleted_at: null,
          created_at: "2026-12-01T00:00:00.000Z",
        });
        h.seedOrder({
          id: "22222222-2222-4222-8222-222222222222",
          customer_id: USER_A,
          status: "PAID",
          total_amount: "150.00",
          deleted_at: null,
          created_at: "2026-12-02T00:00:00.000Z",
        });
        h.seedOrder({
          id: "33333333-3333-4333-8333-333333333333",
          customer_id: USER_A,
          status: "PAID",
          total_amount: "250.00",
          deleted_at: null,
          created_at: "2026-12-03T00:00:00.000Z",
        });
        h.seedOrder({
          id: "44444444-4444-4444-8444-444444444444",
          customer_id: USER_B,
          status: "PAID",
          total_amount: "300.00",
          deleted_at: null,
          created_at: "2026-12-04T00:00:00.000Z",
        });
        h.seedOrder({
          id: "55555555-5555-4555-8555-555555555555",
          customer_id: USER_A,
          status: "PAID",
          total_amount: "500.00",
          deleted_at: "2026-12-05T00:00:00.000Z",
          created_at: "2026-12-05T00:00:00.000Z",
        });

        const userAToken = await h.mintToken(USER_A, "user");
        const adminToken = await h.mintToken(ADMIN_1, "admin");

        // min_amount=100.00 must exclude 90.00 ("90.00" > "100.00" lexicographically!), limit=1 returns 150.00 first
        const p1 = await h.app.request(
          "/v1/orders?status=PAID&min_amount=100.00&from=2026-12-01T00:00:00.000Z&to=2026-12-10T00:00:00.000Z&limit=1",
          { headers: { Authorization: `Bearer ${userAToken}` } },
        );
        expect(p1.status).toBe(200);
        const body1 = (await p1.json()) as {
          items: { id: string; total_amount: string }[];
          next_cursor: string | null;
        };
        expect(body1.items).toHaveLength(1);
        expect(body1.items[0]?.id).toBe("22222222-2222-4222-8222-222222222222");
        expect(body1.next_cursor).toBe("2026-12-02T00:00:00.000Z");

        // Page 2 using cursor returns 250.00 only (excludes USER_B and soft-deleted 500.00)
        const p2 = await h.app.request(
          `/v1/orders?status=PAID&min_amount=100.00&cursor=${encodeURIComponent(body1.next_cursor ?? "")}&limit=10`,
          { headers: { Authorization: `Bearer ${userAToken}` } },
        );
        expect(p2.status).toBe(200);
        const body2 = (await p2.json()) as { items: { id: string }[] };
        expect(body2.items.map((x) => x.id)).toEqual(["33333333-3333-4333-8333-333333333333"]);

        // Soft delete order 2222...
        const delRes = await h.app.request("/v1/orders/22222222-2222-4222-8222-222222222222", {
          method: "DELETE",
          headers: { Authorization: `Bearer ${userAToken}` },
        });
        expect(delRes.status).toBe(200);
        expect(await delRes.json()).toEqual({
          id: "22222222-2222-4222-8222-222222222222",
          deleted: true,
        });

        // Deleted item is hidden from regular user even with include_deleted=true
        const userGetDeleted = await h.app.request(
          "/v1/orders/55555555-5555-4555-8555-555555555555?include_deleted=true",
          { headers: { Authorization: `Bearer ${userAToken}` } },
        );
        expect(userGetDeleted.status).toBe(404);

        // Deleted item is visible to admin when include_deleted=true
        const adminGetDeleted = await h.app.request(
          "/v1/orders/55555555-5555-4555-8555-555555555555?include_deleted=true",
          { headers: { Authorization: `Bearer ${adminToken}` } },
        );
        expect(adminGetDeleted.status).toBe(200);

        // Admin listing with include_deleted=true sees all 5 orders across both customers
        const adminList = await h.app.request("/v1/orders?include_deleted=true", {
          headers: { Authorization: `Bearer ${adminToken}` },
        });
        expect(adminList.status).toBe(200);
        const adminBody = (await adminList.json()) as { items: { id: string }[] };
        expect(adminBody.items).toHaveLength(5);
      } finally {
        h.close();
      }
    });
  });
}

registerScenario5BlackboxSuite("A1: Raw TS (fetch + sqlite)", () => ({
  name: "A1",
  async createHarness() {
    const a1 = createA1OrdersApp();
    return {
      app: wrapFetchAsRequestApp(a1.fetch),
      seedOrder: (row) => a1.seedOrder(row),
      mintToken: (sub, role) => createA2Token({ sub, role }),
      close: () => a1.close(),
    };
  },
}));

registerScenario5BlackboxSuite("A2: Opinionated TS (Hono+Drizzle+Zod)", () => ({
  name: "A2",
  async createHarness() {
    const db = createA2SqliteDatabase(":memory:");
    const { app } = createA2Scenario5OrdersApp({ db });
    return {
      app,
      seedOrder: (row) => db.seed("orders", [row]),
      mintToken: (sub, role) => createA2Token({ sub, role }),
      close: () => db.close(),
    };
  },
}));

registerScenario5BlackboxSuite("B: Naive JSON Spec", () => ({
  name: "B",
  async createHarness() {
    const db = createA2SqliteDatabase(":memory:");
    const { app } = createBNaiveOrdersApp({ db });
    return {
      app,
      seedOrder: (row) => db.seed("orders", [row]),
      mintToken: (sub, role) => createA2Token({ sub, role }),
      close: () => db.close(),
    };
  },
}));

let cS5Factory: LoadedCAppFactory | undefined;

describe("Scenario 5 C (MMX-IR) setup", () => {
  beforeAll(async () => {
    cS5Factory = await buildAndLoadCApp("fixtures/scenario5_orders", "bench-c-s5");
  }, 20000);

  afterAll(() => {
    cS5Factory?.cleanup();
  });

  registerScenario5BlackboxSuite("C: MarmotLang (MMX-IR)", () => ({
    name: "C",
    async createHarness() {
      if (!cS5Factory) {
        throw new Error("C S5 factory not initialized");
      }
      const inst = cS5Factory.createInstance();
      return {
        app: inst.app,
        seedOrder: (row) => inst.seed("orders", [row]),
        mintToken: (sub, role) => cS5Factory?.mintToken({ sub, role }) ?? Promise.resolve(""),
        close: () => inst.close(),
      };
    },
  }));
});
