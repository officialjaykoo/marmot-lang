import { Hono } from "hono";
import { z } from "zod";
import { a2AuthMiddleware } from "../shared/auth.ts";
import { A2DomainError, A2UpstreamError } from "../shared/errors.ts";
import {
  type A2FetchLike,
  fetchWithRetryAndTimeout,
  runWithConcurrencyLimit,
} from "../shared/http.ts";

const paramsSchema = z.object({ user_id: z.string().uuid() });
const profileSchema = z.object({ name: z.string(), tier: z.string() });
const creditSchema = z.object({ score: z.number().int() });

export function createA2Scenario3Step0App(opts: {
  profileServiceUrl: string;
  creditServiceUrl: string;
  fetchImpl?: A2FetchLike;
}): { app: Hono } {
  const fetchImpl = opts.fetchImpl ?? fetch;
  const app = new Hono();

  app.onError((err) => {
    if (err instanceof A2DomainError) {
      return Response.json(
        { error: { code: err.code, message: err.message } },
        { status: err.httpStatus },
      );
    }
    if (err instanceof A2UpstreamError) {
      return Response.json({ error: { code: err.code, message: err.message } }, { status: 502 });
    }
    const msg = err instanceof Error ? err.message : String(err);
    return Response.json({ error: { code: "INTERNAL_ERROR", message: msg } }, { status: 500 });
  });

  app.get("/v1/dashboard/:user_id", a2AuthMiddleware(["user", "admin"]), async (c) => {
    const parsedParams = paramsSchema.safeParse(c.req.param());
    if (!parsedParams.success) {
      return c.json(
        { error: { code: "VALIDATION_ERROR", issues: parsedParams.error.issues } },
        400,
      );
    }
    const userId = parsedParams.data.user_id;

    let profileResult: { data: z.infer<typeof profileSchema>; usedFallback: boolean } | undefined;
    let profileErr: unknown;
    let creditResult:
      | { data: z.infer<typeof creditSchema> | { score: null }; usedFallback: boolean }
      | undefined;
    let creditErr: unknown;

    await runWithConcurrencyLimit(3, [
      async () => {
        try {
          profileResult = await fetchWithRetryAndTimeout({
            fetchImpl,
            url: `${opts.profileServiceUrl.replace(/\/+$/, "")}/users/${encodeURIComponent(userId)}`,
            timeoutMs: 1500,
            maxAttempts: 2,
            baseMs: 100,
            schema: profileSchema,
          });
        } catch (err) {
          profileErr = err;
        }
      },
      async () => {
        try {
          creditResult = await fetchWithRetryAndTimeout({
            fetchImpl,
            url: `${opts.creditServiceUrl.replace(/\/+$/, "")}/score/${encodeURIComponent(userId)}`,
            timeoutMs: 800,
            schema: creditSchema,
            fallback: { score: null },
          });
        } catch (err) {
          creditErr = err;
        }
      },
    ]);

    if (profileErr !== undefined) {
      throw profileErr;
    }
    if (creditErr !== undefined) {
      throw creditErr;
    }
    if (!profileResult || !creditResult) {
      throw new A2UpstreamError("Upstream dashboard calls did not complete");
    }

    return c.json(
      {
        profile: profileResult.data,
        credit_score: creditResult.data.score,
        partial_degraded: creditResult.usedFallback,
      },
      200,
    );
  });

  return { app };
}
