import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { createA1DashboardApp } from "../baselines/a1_raw/scenario3_dashboard.ts";
import { createA2Scenario3Step0App } from "../baselines/a2_framework/scenario3/step0_app.ts";
import { createA2Scenario3Step2App } from "../baselines/a2_framework/scenario3/step2_app.ts";
import { createA2Token } from "../baselines/a2_framework/shared/auth.ts";
import { createBNaiveDashboardApp } from "../baselines/b_naive_json/naive_runtime.ts";
import {
  type FetchLike,
  type LoadedCAppFactory,
  type RequestApp,
  buildAndLoadCApp,
  wrapFetchAsRequestApp,
} from "./c_runner.ts";

interface MockUpstreamBehavior {
  profileStatus?: number;
  profileFailOnce?: boolean;
  profileDelayMs?: number;
  creditDelayMs?: number;
  creditStatus?: number;
  notifDelayMs?: number;
  recoDelayMs?: number;
}

function abortableDelay(ms: number, signal?: AbortSignal | null): Promise<void> {
  if (signal?.aborted) {
    return Promise.reject(signal.reason ?? new Error("Aborted"));
  }
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => {
      signal?.removeEventListener("abort", onAbort);
      resolve();
    }, ms);
    const onAbort = (): void => {
      clearTimeout(timer);
      reject(signal?.reason ?? new Error("Aborted"));
    };
    signal?.addEventListener("abort", onAbort, { once: true });
  });
}

function createMockUpstreamClient() {
  let behavior: MockUpstreamBehavior = {};
  let profileCalls = 0;
  let creditCalls = 0;
  let notifCalls = 0;
  let recoCalls = 0;
  let inFlight = 0;
  let maxInFlight = 0;

  const fetchImpl: FetchLike = async (input, init) => {
    const rawUrl =
      typeof input === "string" ? input : input instanceof URL ? input.href : input.url;
    const url = new URL(rawUrl);
    inFlight += 1;
    if (inFlight > maxInFlight) {
      maxInFlight = inFlight;
    }

    try {
      if (url.pathname.startsWith("/users/")) {
        profileCalls += 1;
        if (behavior.profileDelayMs) {
          await abortableDelay(behavior.profileDelayMs, init?.signal);
        }
        if (behavior.profileFailOnce && profileCalls === 1) {
          return Response.json({ error: "transient" }, { status: 500 });
        }
        if (behavior.profileStatus && behavior.profileStatus !== 200) {
          return Response.json({ error: "upstream error" }, { status: behavior.profileStatus });
        }
        return Response.json({ name: "Alice", tier: "GOLD" }, { status: 200 });
      }
      if (url.pathname.startsWith("/score/")) {
        creditCalls += 1;
        if (behavior.creditDelayMs) {
          await abortableDelay(behavior.creditDelayMs, init?.signal);
        }
        if (behavior.creditStatus && behavior.creditStatus !== 200) {
          return Response.json({ error: "credit error" }, { status: behavior.creditStatus });
        }
        return Response.json({ score: 780 }, { status: 200 });
      }
      if (url.pathname.startsWith("/notifications/")) {
        notifCalls += 1;
        if (behavior.notifDelayMs) {
          await abortableDelay(behavior.notifDelayMs, init?.signal);
        }
        return Response.json({ unread: 5 }, { status: 200 });
      }
      if (url.pathname.startsWith("/recommendations/")) {
        recoCalls += 1;
        if (behavior.recoDelayMs) {
          await abortableDelay(behavior.recoDelayMs, init?.signal);
        }
        return Response.json({ items: ["fund_a", "fund_b"] }, { status: 200 });
      }
      return Response.json({ error: "not found" }, { status: 404 });
    } finally {
      inFlight -= 1;
    }
  };

  return {
    baseUrl: "http://mock-upstream.local",
    fetchImpl,
    setBehavior(b: MockUpstreamBehavior) {
      behavior = b;
    },
    getCounts: () => ({ profileCalls, creditCalls, notifCalls, recoCalls, maxInFlight }),
    resetCounts() {
      profileCalls = 0;
      creditCalls = 0;
      notifCalls = 0;
      recoCalls = 0;
      maxInFlight = 0;
    },
  };
}

interface Scenario3Target {
  createStep0App(
    baseUrl: string,
    fetchImpl: FetchLike,
  ): Promise<{
    app: RequestApp;
    mintToken(role: string): Promise<string>;
    close?: () => void;
  }>;
  createStep2App(
    baseUrl: string,
    fetchImpl: FetchLike,
  ): Promise<{
    app: RequestApp;
    mintToken(role: string): Promise<string>;
    close?: () => void;
  }>;
}

const VALID_USER_ID = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";

function registerScenario3BlackboxSuite(
  label: string,
  getMock: () => ReturnType<typeof createMockUpstreamClient>,
  createTarget: () => Scenario3Target,
): void {
  describe(`Scenario 3 Blackbox Suite [${label}]`, () => {
    const target = createTarget();

    test("Step 0: happy path aggregates parallel profile and credit APIs", async () => {
      const mock = getMock();
      mock.setBehavior({});
      mock.resetCounts();

      const h = await target.createStep0App(mock.baseUrl, mock.fetchImpl);
      try {
        const token = await h.mintToken("user");
        const res = await h.app.request(`/v1/dashboard/${VALID_USER_ID}`, {
          headers: { Authorization: `Bearer ${token}` },
        });
        expect(res.status).toBe(200);
        const body = (await res.json()) as {
          profile: { name: string; tier: string };
          credit_score: number | null;
          partial_degraded: boolean;
        };
        expect(body.profile).toEqual({ name: "Alice", tier: "GOLD" });
        expect(body.credit_score).toBe(780);
        expect(body.partial_degraded).toBe(false);
      } finally {
        h.close?.();
      }
    });

    test("Step 0: degrades gracefully on credit timeout (>800ms) with null fallback and partial_degraded: true", async () => {
      const mock = getMock();
      mock.setBehavior({ creditDelayMs: 1100 });
      mock.resetCounts();

      const h = await target.createStep0App(mock.baseUrl, mock.fetchImpl);
      try {
        const token = await h.mintToken("user");
        const start = performance.now();
        const res = await h.app.request(`/v1/dashboard/${VALID_USER_ID}`, {
          headers: { Authorization: `Bearer ${token}` },
        });
        const elapsed = performance.now() - start;

        expect(res.status).toBe(200);
        expect(elapsed).toBeLessThan(1200);
        const body = (await res.json()) as {
          credit_score: number | null;
          partial_degraded: boolean;
        };
        expect(body.credit_score).toBeNull();
        expect(body.partial_degraded).toBe(true);
      } finally {
        h.close?.();
      }
    });

    test("Step 0/1: retries transient 500 on profile API (max 2) and succeeds; fails with 502 on persistent 500", async () => {
      const mock = getMock();
      mock.setBehavior({ profileFailOnce: true });
      mock.resetCounts();

      const h = await target.createStep0App(mock.baseUrl, mock.fetchImpl);
      try {
        const token = await h.mintToken("user");
        const okRes = await h.app.request(`/v1/dashboard/${VALID_USER_ID}`, {
          headers: { Authorization: `Bearer ${token}` },
        });
        expect(okRes.status).toBe(200);
        expect(mock.getCounts().profileCalls).toBe(2);

        mock.setBehavior({ profileStatus: 500 });
        mock.resetCounts();
        const failRes = await h.app.request(`/v1/dashboard/${VALID_USER_ID}`, {
          headers: { Authorization: `Bearer ${token}` },
        });
        expect(failRes.status).toBe(502);
        expect(mock.getCounts().profileCalls).toBe(2);
      } finally {
        h.close?.();
      }
    });

    test("Step 1: does NOT retry HTTP 4xx errors on profile API", async () => {
      const mock = getMock();
      mock.setBehavior({ profileStatus: 400 });
      mock.resetCounts();

      const h = await target.createStep0App(mock.baseUrl, mock.fetchImpl);
      try {
        const token = await h.mintToken("user");
        const res = await h.app.request(`/v1/dashboard/${VALID_USER_ID}`, {
          headers: { Authorization: `Bearer ${token}` },
        });
        expect(res.status).toBe(502);
        expect(mock.getCounts().profileCalls).toBe(1);
      } finally {
        h.close?.();
      }
    });

    test("Step 2: enforces max_concurrency: 2 across 4 upstream APIs", async () => {
      const mock = getMock();
      mock.setBehavior({
        profileDelayMs: 60,
        creditDelayMs: 60,
        notifDelayMs: 60,
        recoDelayMs: 60,
      });
      mock.resetCounts();

      const h = await target.createStep2App(mock.baseUrl, mock.fetchImpl);
      try {
        const token = await h.mintToken("user");
        const res = await h.app.request(`/v1/dashboard/${VALID_USER_ID}`, {
          headers: { Authorization: `Bearer ${token}` },
        });
        expect(res.status).toBe(200);
        const body = (await res.json()) as {
          recommendations: string[] | null;
          unread_notifications: number | null;
          partial_degraded: boolean;
        };
        expect(body.recommendations).toEqual(["fund_a", "fund_b"]);
        expect(body.unread_notifications).toBe(5);
        expect(body.partial_degraded).toBe(false);
        expect(mock.getCounts().maxInFlight).toBeLessThanOrEqual(2);
      } finally {
        h.close?.();
      }
    });

    test("Auth & validation: rejects missing auth (401), wrong role (403), and non-UUID user_id (400)", async () => {
      const mock = getMock();
      mock.setBehavior({});
      const h = await target.createStep0App(mock.baseUrl, mock.fetchImpl);
      try {
        const noAuth = await h.app.request(`/v1/dashboard/${VALID_USER_ID}`);
        expect(noAuth.status).toBe(401);

        const guestToken = await h.mintToken("guest");
        const forbidden = await h.app.request(`/v1/dashboard/${VALID_USER_ID}`, {
          headers: { Authorization: `Bearer ${guestToken}` },
        });
        expect(forbidden.status).toBe(403);

        const userToken = await h.mintToken("user");
        const badUuid = await h.app.request("/v1/dashboard/not-a-uuid", {
          headers: { Authorization: `Bearer ${userToken}` },
        });
        expect(badUuid.status).toBe(400);
      } finally {
        h.close?.();
      }
    });
  });
}

let mockClient: ReturnType<typeof createMockUpstreamClient> | undefined;
let cS3Step0Factory: LoadedCAppFactory | undefined;
let cS3Step2Factory: LoadedCAppFactory | undefined;

describe("Scenario 3 benchmark execution", () => {
  beforeAll(async () => {
    mockClient = createMockUpstreamClient();
    cS3Step0Factory = await buildAndLoadCApp("fixtures/scenario3_dashboard", "bench-c-s3-step0");
    cS3Step2Factory = await buildAndLoadCApp(
      "benchmarks/candidates/c_mmx/scenario3_step2",
      "bench-c-s3-step2",
    );
  }, 20000);

  afterAll(() => {
    cS3Step0Factory?.cleanup();
    cS3Step2Factory?.cleanup();
  });

  const getMock = (): ReturnType<typeof createMockUpstreamClient> => {
    if (!mockClient) {
      throw new Error("Mock client not initialized");
    }
    return mockClient;
  };

  registerScenario3BlackboxSuite("A1: Raw TS (fetch)", getMock, () => ({
    async createStep0App(baseUrl, fetchImpl) {
      const a1 = createA1DashboardApp({ baseUrl, fetchImpl, mode: "step0" });
      return {
        app: wrapFetchAsRequestApp(a1.fetch),
        mintToken: (role) => createA2Token({ sub: VALID_USER_ID, role }),
      };
    },
    async createStep2App(baseUrl, fetchImpl) {
      const a1 = createA1DashboardApp({ baseUrl, fetchImpl, mode: "step2" });
      return {
        app: wrapFetchAsRequestApp(a1.fetch),
        mintToken: (role) => createA2Token({ sub: VALID_USER_ID, role }),
      };
    },
  }));

  registerScenario3BlackboxSuite("A2: Opinionated TS (Hono+Drizzle+Zod)", getMock, () => ({
    async createStep0App(baseUrl, fetchImpl) {
      const { app } = createA2Scenario3Step0App({
        profileServiceUrl: baseUrl,
        creditServiceUrl: baseUrl,
        fetchImpl,
      });
      return {
        app,
        mintToken: (role) => createA2Token({ sub: VALID_USER_ID, role }),
      };
    },
    async createStep2App(baseUrl, fetchImpl) {
      const { app } = createA2Scenario3Step2App({
        profileServiceUrl: baseUrl,
        creditServiceUrl: baseUrl,
        notificationServiceUrl: baseUrl,
        recommendationServiceUrl: baseUrl,
        fetchImpl,
      });
      return {
        app,
        mintToken: (role) => createA2Token({ sub: VALID_USER_ID, role }),
      };
    },
  }));

  registerScenario3BlackboxSuite("B: Naive JSON Spec", getMock, () => ({
    async createStep0App(baseUrl, fetchImpl) {
      const { app } = createBNaiveDashboardApp({ baseUrl, fetchImpl, mode: "step0" });
      return {
        app,
        mintToken: (role) => createA2Token({ sub: VALID_USER_ID, role }),
      };
    },
    async createStep2App(baseUrl, fetchImpl) {
      const { app } = createBNaiveDashboardApp({ baseUrl, fetchImpl, mode: "step2" });
      return {
        app,
        mintToken: (role) => createA2Token({ sub: VALID_USER_ID, role }),
      };
    },
  }));

  registerScenario3BlackboxSuite("C: MarmotLang (MMX-IR)", getMock, () => ({
    async createStep0App(baseUrl, fetchImpl) {
      if (!cS3Step0Factory) {
        throw new Error("C S3 Step 0 factory not initialized");
      }
      const instance = cS3Step0Factory.createInstance(
        {
          PROFILE_SERVICE_URL: baseUrl,
          CREDIT_SERVICE_URL: baseUrl,
        },
        fetchImpl,
      );
      return {
        app: instance.app,
        mintToken: (role) =>
          cS3Step0Factory?.mintToken({ sub: VALID_USER_ID, role }) ?? Promise.resolve(""),
        close: () => instance.close(),
      };
    },
    async createStep2App(baseUrl, fetchImpl) {
      if (!cS3Step2Factory) {
        throw new Error("C S3 Step 2 factory not initialized");
      }
      const instance = cS3Step2Factory.createInstance(
        {
          PROFILE_SERVICE_URL: baseUrl,
          CREDIT_SERVICE_URL: baseUrl,
          NOTIFICATION_SERVICE_URL: baseUrl,
          RECOMMENDATION_SERVICE_URL: baseUrl,
        },
        fetchImpl,
      );
      return {
        app: instance.app,
        mintToken: (role) =>
          cS3Step2Factory?.mintToken({ sub: VALID_USER_ID, role }) ?? Promise.resolve(""),
        close: () => instance.close(),
      };
    },
  }));
});
