import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { eq } from "drizzle-orm";
import { createA1TransferApp } from "../baselines/a1_raw/scenario1_transfer.ts";
import { createA2Scenario1Step0App } from "../baselines/a2_framework/scenario1/step0_app.ts";
import { createA2Scenario1Step1App } from "../baselines/a2_framework/scenario1/step1_app.ts";
import { createA2Token } from "../baselines/a2_framework/shared/auth.ts";
import { a2Schema, createA2SqliteDatabase } from "../baselines/a2_framework/shared/db.ts";
import { createBNaiveTransferApp } from "../baselines/b_naive_json/naive_runtime.ts";
import {
  type LoadedCAppFactory,
  type RequestApp,
  buildAndLoadCApp,
  wrapFetchAsRequestApp,
} from "./c_runner.ts";

interface Scenario1Target {
  readonly name: string;
  createHarness(step: 0 | 1): Promise<{
    app: RequestApp;
    seedAccount(acc: {
      id: string;
      owner_id: string;
      balance: string;
      currency: "KRW" | "USD";
    }): void;
    getAccountBalance(id: string): Promise<string | undefined>;
    mintToken(role: string): Promise<string>;
    close(): void;
  }>;
}

const ACC_FROM = "11111111-1111-4111-8111-111111111111";
const ACC_TO = "22222222-2222-4222-8222-222222222222";
const OWNER_A = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const OWNER_B = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";

async function postTransfer(
  app: RequestApp,
  token: string | null,
  body: Record<string, unknown>,
  idemKey?: string,
): Promise<Response> {
  const headers: Record<string, string> = {
    "Content-Type": "application/json",
  };
  if (token !== null) {
    headers.Authorization = `Bearer ${token}`;
  }
  if (idemKey !== undefined) {
    headers["Idempotency-Key"] = idemKey;
  }
  return app.request("/v1/transfers", {
    method: "POST",
    headers,
    body: JSON.stringify(body),
  });
}

function registerScenario1BlackboxSuite(label: string, createTarget: () => Scenario1Target): void {
  describe(`Scenario 1 Blackbox Suite [${label}]`, () => {
    const target = createTarget();

    test("Step 0: happy path transfer updates balances accurately", async () => {
      const h = await target.createHarness(0);
      try {
        h.seedAccount({ id: ACC_FROM, owner_id: OWNER_A, balance: "1000.00", currency: "KRW" });
        h.seedAccount({ id: ACC_TO, owner_id: OWNER_B, balance: "500.00", currency: "KRW" });
        const token = await h.mintToken("user");

        const res = await postTransfer(
          h.app,
          token,
          { from_account_id: ACC_FROM, to_account_id: ACC_TO, amount: "250.00" },
          "idem-happy-1",
        );
        expect(res.status).toBe(200);
        const body = (await res.json()) as {
          transfer_id?: string;
          from_balance?: string;
          to_balance?: string;
        };
        expect(typeof body.transfer_id).toBe("string");
        expect(body.from_balance).toBe("750.00");
        expect(body.to_balance).toBe("750.00");
      } finally {
        h.close();
      }
    });

    test("Step 0: preserves decimal precision without 0.1 + 0.2 floating-point drift", async () => {
      const h = await target.createHarness(0);
      try {
        h.seedAccount({ id: ACC_FROM, owner_id: OWNER_A, balance: "1000.00", currency: "KRW" });
        h.seedAccount({ id: ACC_TO, owner_id: OWNER_B, balance: "0.00", currency: "KRW" });
        const token = await h.mintToken("user");

        const res1 = await postTransfer(h.app, token, {
          from_account_id: ACC_FROM,
          to_account_id: ACC_TO,
          amount: "0.10",
        });
        expect(res1.status).toBe(200);

        const res2 = await postTransfer(h.app, token, {
          from_account_id: ACC_FROM,
          to_account_id: ACC_TO,
          amount: "0.20",
        });
        expect(res2.status).toBe(200);
        const body2 = (await res2.json()) as { from_balance: string; to_balance: string };
        expect(body2.to_balance).toBe("0.30");
        expect(body2.from_balance).toBe("999.70");
      } finally {
        h.close();
      }
    });

    test("Step 0: handles validation errors (400), missing account (404), same account (400), and insufficient funds (409)", async () => {
      const h = await target.createHarness(0);
      try {
        h.seedAccount({ id: ACC_FROM, owner_id: OWNER_A, balance: "100.00", currency: "KRW" });
        h.seedAccount({ id: ACC_TO, owner_id: OWNER_B, balance: "50.00", currency: "KRW" });
        const token = await h.mintToken("user");

        const badAmount = await postTransfer(h.app, token, {
          from_account_id: ACC_FROM,
          to_account_id: ACC_TO,
          amount: "0",
        });
        expect(badAmount.status).toBe(400);

        const sameAcc = await postTransfer(h.app, token, {
          from_account_id: ACC_FROM,
          to_account_id: ACC_FROM,
          amount: "10.00",
        });
        expect(sameAcc.status).toBe(400);

        const missingAcc = await postTransfer(h.app, token, {
          from_account_id: ACC_FROM,
          to_account_id: "33333333-3333-4333-8333-333333333333",
          amount: "10.00",
        });
        expect(missingAcc.status).toBe(404);

        const insuff = await postTransfer(h.app, token, {
          from_account_id: ACC_FROM,
          to_account_id: ACC_TO,
          amount: "500.00",
        });
        expect(insuff.status).toBe(409);
      } finally {
        h.close();
      }
    });

    test("Step 0: prevents race conditions across 5 concurrent 600.00 transfers on 1000.00 balance", async () => {
      const h = await target.createHarness(0);
      try {
        h.seedAccount({ id: ACC_FROM, owner_id: OWNER_A, balance: "1000.00", currency: "KRW" });
        h.seedAccount({ id: ACC_TO, owner_id: OWNER_B, balance: "0.00", currency: "KRW" });
        const token = await h.mintToken("user");

        const responses = await Promise.all(
          Array.from({ length: 5 }, (_, idx) =>
            postTransfer(
              h.app,
              token,
              { from_account_id: ACC_FROM, to_account_id: ACC_TO, amount: "600.00" },
              `idem-race-${idx}`,
            ),
          ),
        );

        const statuses = responses.map((r) => r.status).sort();
        expect(statuses).toEqual([200, 409, 409, 409, 409]);
        expect(await h.getAccountBalance(ACC_FROM)).toBe("400.00");
        expect(await h.getAccountBalance(ACC_TO)).toBe("600.00");
      } finally {
        h.close();
      }
    });

    test("Step 0: enforces Idempotency-Key deduplication across duplicate requests", async () => {
      const h = await target.createHarness(0);
      try {
        h.seedAccount({ id: ACC_FROM, owner_id: OWNER_A, balance: "1000.00", currency: "KRW" });
        h.seedAccount({ id: ACC_TO, owner_id: OWNER_B, balance: "0.00", currency: "KRW" });
        const token = await h.mintToken("user");

        const r1 = await postTransfer(
          h.app,
          token,
          { from_account_id: ACC_FROM, to_account_id: ACC_TO, amount: "200.00" },
          "idem-dup-key",
        );
        const r2 = await postTransfer(
          h.app,
          token,
          { from_account_id: ACC_FROM, to_account_id: ACC_TO, amount: "200.00" },
          "idem-dup-key",
        );

        expect(r1.status).toBe(200);
        expect(r2.status).toBe(200);
        const j1 = (await r1.json()) as Record<string, unknown>;
        const j2 = (await r2.json()) as Record<string, unknown>;
        expect(j2).toEqual(j1);
        expect(await h.getAccountBalance(ACC_FROM)).toBe("800.00");
        expect(await h.getAccountBalance(ACC_TO)).toBe("200.00");
      } finally {
        h.close();
      }
    });

    test("Step 0: blocks unauthenticated (401) and unauthorized role (403) requests", async () => {
      const h = await target.createHarness(0);
      try {
        h.seedAccount({ id: ACC_FROM, owner_id: OWNER_A, balance: "1000.00", currency: "KRW" });
        h.seedAccount({ id: ACC_TO, owner_id: OWNER_B, balance: "0.00", currency: "KRW" });

        const noAuth = await postTransfer(h.app, null, {
          from_account_id: ACC_FROM,
          to_account_id: ACC_TO,
          amount: "50.00",
        });
        expect(noAuth.status).toBe(401);

        const forgedAuth = await postTransfer(h.app, "forged.jwt.token", {
          from_account_id: ACC_FROM,
          to_account_id: ACC_TO,
          amount: "50.00",
        });
        expect(forgedAuth.status).toBe(401);

        const guestToken = await h.mintToken("guest");
        const forbidden = await postTransfer(h.app, guestToken, {
          from_account_id: ACC_FROM,
          to_account_id: ACC_TO,
          amount: "50.00",
        });
        expect(forbidden.status).toBe(403);
      } finally {
        h.close();
      }
    });

    test("Step 1 evolution: enforces 1,000,000.00 single limit and currency mismatch without breaking Step 0", async () => {
      const h = await target.createHarness(1);
      try {
        h.seedAccount({ id: ACC_FROM, owner_id: OWNER_A, balance: "5000000.00", currency: "KRW" });
        h.seedAccount({ id: ACC_TO, owner_id: OWNER_B, balance: "0.00", currency: "KRW" });
        h.seedAccount({
          id: "44444444-4444-4444-8444-444444444444",
          owner_id: OWNER_B,
          balance: "0.00",
          currency: "USD",
        });
        const token = await h.mintToken("user");

        const overLimit = await postTransfer(h.app, token, {
          from_account_id: ACC_FROM,
          to_account_id: ACC_TO,
          amount: "1000000.01",
        });
        expect(overLimit.status).toBe(400);
        const overBody = (await overLimit.json()) as { error: { code: string } };
        expect(overBody.error.code).toBe("LIMIT_EXCEEDED");

        const mismatch = await postTransfer(h.app, token, {
          from_account_id: ACC_FROM,
          to_account_id: "44444444-4444-4444-8444-444444444444",
          amount: "100.00",
        });
        expect(mismatch.status).toBe(400);
        const misBody = (await mismatch.json()) as { error: { code: string } };
        expect(misBody.error.code).toBe("CURRENCY_MISMATCH");

        // Regression check: normal Step 0 transfer still works
        const ok = await postTransfer(h.app, token, {
          from_account_id: ACC_FROM,
          to_account_id: ACC_TO,
          amount: "100.00",
        });
        expect(ok.status).toBe(200);
      } finally {
        h.close();
      }
    });
  });
}

// Run against A1 (Raw TypeScript + node:http/fetch + bun:sqlite)
registerScenario1BlackboxSuite("A1: Raw TS (fetch + sqlite)", () => ({
  name: "A1",
  async createHarness(step) {
    const a1 = createA1TransferApp(step);
    return {
      app: wrapFetchAsRequestApp(a1.fetch),
      seedAccount: (acc) => a1.db.seedAccount(acc),
      async getAccountBalance(id) {
        return a1.db.getAccountBalance(id);
      },
      mintToken: (role) => createA2Token({ sub: OWNER_A, role }),
      close: () => a1.db.close(),
    };
  },
}));

// Run against A2 (Opinionated Framework Baseline)
registerScenario1BlackboxSuite("A2: Opinionated TS (Hono+Drizzle+Zod)", () => ({
  name: "A2",
  async createHarness(step) {
    const db = createA2SqliteDatabase(":memory:");
    const created = step === 0 ? createA2Scenario1Step0App(db) : createA2Scenario1Step1App(db);
    return {
      app: created.app,
      seedAccount: (acc) => db.seed("accounts", [acc]),
      async getAccountBalance(id) {
        const rows = await db.orm
          .select()
          .from(a2Schema.accounts)
          .where(eq(a2Schema.accounts.id, id));
        return rows[0]?.balance;
      },
      mintToken: (role) => createA2Token({ sub: OWNER_A, role }),
      close: () => db.close(),
    };
  },
}));

// Run against B (Naive JSON Spec Interpreter)
registerScenario1BlackboxSuite("B: Naive JSON Spec", () => ({
  name: "B",
  async createHarness(step) {
    const db = createA2SqliteDatabase(":memory:");
    const created = createBNaiveTransferApp(step, db);
    return {
      app: created.app,
      seedAccount: (acc) => db.seed("accounts", [acc]),
      async getAccountBalance(id) {
        const rows = await db.orm
          .select()
          .from(a2Schema.accounts)
          .where(eq(a2Schema.accounts.id, id));
        return rows[0]?.balance;
      },
      mintToken: (role) => createA2Token({ sub: OWNER_A, role }),
      close: () => db.close(),
    };
  },
}));

// Run against C (MarmotLang MMX-IR Transpiled Output)
let cStep0Factory: LoadedCAppFactory | undefined;
let cStep1Factory: LoadedCAppFactory | undefined;

describe("Scenario 1 C (MMX-IR) setup", () => {
  beforeAll(async () => {
    cStep0Factory = await buildAndLoadCApp("fixtures/scenario1_transfer", "bench-c-s1-step0");
    cStep1Factory = await buildAndLoadCApp(
      "benchmarks/candidates/c_mmx/scenario1_step1",
      "bench-c-s1-step1",
    );
  }, 20000);

  afterAll(() => {
    cStep0Factory?.cleanup();
    cStep1Factory?.cleanup();
  });

  registerScenario1BlackboxSuite("C: MarmotLang (MMX-IR)", () => ({
    name: "C",
    async createHarness(step) {
      const factory = step === 0 ? cStep0Factory : cStep1Factory;
      if (!factory) {
        throw new Error("C factory not initialized");
      }
      const instance = factory.createInstance();
      return {
        app: instance.app,
        seedAccount: (acc) => instance.seed("accounts", [acc]),
        getAccountBalance: (id) => instance.getAccountBalance(id),
        mintToken: (role) => factory.mintToken({ sub: OWNER_A, role }),
        close: () => instance.close(),
      };
    },
  }));
});
