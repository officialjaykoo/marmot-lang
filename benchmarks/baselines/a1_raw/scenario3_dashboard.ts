import type { FetchLike } from "../../suites/c_runner.ts";
import { verifyA2Token } from "../a2_framework/shared/auth.ts";

const UUID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[1-5][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i;

export function createA1DashboardApp(opts: {
  baseUrl: string;
  fetchImpl: FetchLike;
  mode: "step0" | "step2";
}): { fetch(req: Request): Promise<Response> } {
  async function callWithTimeout(
    path: string,
    timeoutMs: number,
    maxAttempts = 1,
  ): Promise<{ ok: boolean; data?: unknown; status?: number }> {
    for (let attempt = 1; attempt <= maxAttempts; attempt += 1) {
      try {
        const res = await opts.fetchImpl(`${opts.baseUrl}${path}`, {
          method: "GET",
          signal: AbortSignal.timeout(timeoutMs),
        });
        if (!res.ok) {
          if (res.status >= 400 && res.status < 500) {
            return { ok: false, status: res.status };
          }
          throw new Error(`HTTP ${res.status}`);
        }
        return { ok: true, data: await res.json() };
      } catch {
        if (attempt < maxAttempts) {
          await new Promise((r) => setTimeout(r, 100 * 2 ** (attempt - 1)));
        }
      }
    }
    return { ok: false };
  }

  async function runLimited(maxConcurrency: number, tasks: (() => Promise<void>)[]): Promise<void> {
    let idx = 0;
    const workers = Array.from({ length: maxConcurrency }, async () => {
      while (idx < tasks.length) {
        const current = idx;
        idx += 1;
        await tasks[current]?.();
      }
    });
    await Promise.all(workers);
  }

  return {
    async fetch(req: Request): Promise<Response> {
      const url = new URL(req.url);
      const match = /^\/v1\/dashboard\/([^/]+)$/.exec(url.pathname);
      if (req.method !== "GET" || !match?.[1]) {
        return Response.json({ error: { code: "NOT_FOUND" } }, { status: 404 });
      }
      const authHdr = req.headers.get("authorization");
      if (!authHdr?.startsWith("Bearer ")) {
        return Response.json({ error: { code: "UNAUTHORIZED" } }, { status: 401 });
      }
      const claims = await verifyA2Token(authHdr.slice(7).trim(), "mmx-dev-secret");
      if (!claims) {
        return Response.json({ error: { code: "UNAUTHORIZED" } }, { status: 401 });
      }
      if (claims.role !== "user" && claims.role !== "admin") {
        return Response.json({ error: { code: "FORBIDDEN" } }, { status: 403 });
      }
      const userId = match[1];
      if (!UUID_RE.test(userId)) {
        return Response.json({ error: { code: "VALIDATION_ERROR" } }, { status: 400 });
      }

      let profile: unknown;
      let creditScore: number | null = null;
      let creditFallback = false;
      let unreadNotif: number | null = null;
      let notifFallback = false;
      let recos: string[] | null = null;
      let recoFallback = false;
      let profileFailed = false;

      const tasks: (() => Promise<void>)[] = [
        async () => {
          const r = await callWithTimeout(`/users/${userId}`, 1500, 2);
          if (!r.ok) {
            profileFailed = true;
          } else {
            profile = r.data;
          }
        },
        async () => {
          const r = await callWithTimeout(`/score/${userId}`, 800, 1);
          if (r.ok && typeof r.data === "object" && r.data !== null && "score" in r.data) {
            creditScore = (r.data as { score: number }).score;
          } else {
            creditFallback = true;
          }
        },
      ];

      if (opts.mode === "step2") {
        tasks.push(
          async () => {
            const r = await callWithTimeout(`/notifications/${userId}`, 800, 1);
            if (r.ok && typeof r.data === "object" && r.data !== null && "unread" in r.data) {
              unreadNotif = (r.data as { unread: number }).unread;
            } else {
              notifFallback = true;
            }
          },
          async () => {
            const r = await callWithTimeout(`/recommendations/${userId}`, 800, 1);
            if (r.ok && typeof r.data === "object" && r.data !== null && "items" in r.data) {
              recos = (r.data as { items: string[] }).items;
            } else {
              recoFallback = true;
            }
          },
        );
      }

      await runLimited(opts.mode === "step2" ? 2 : 3, tasks);
      if (profileFailed) {
        return Response.json({ error: { code: "UPSTREAM_ERROR" } }, { status: 502 });
      }
      if (opts.mode === "step2") {
        return Response.json(
          {
            profile,
            credit_score: creditScore,
            unread_notifications: unreadNotif,
            recommendations: recos,
            partial_degraded: creditFallback || notifFallback || recoFallback,
          },
          { status: 200 },
        );
      }
      return Response.json(
        {
          profile,
          credit_score: creditScore,
          partial_degraded: creditFallback,
        },
        { status: 200 },
      );
    },
  };
}
