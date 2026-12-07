import { createHmac, timingSafeEqual } from "node:crypto";
import { readFileSync } from "node:fs";
import { createReadStream, createWriteStream } from "node:fs";
import { mkdir } from "node:fs/promises";
import { dirname, resolve } from "node:path";
import { createInterface } from "node:readline";
import Decimal from "decimal.js";
import { type SQL, and, asc, eq, gt, gte, isNull, lte } from "drizzle-orm";
import { Hono } from "hono";
import { z } from "zod";
import { a2AuthMiddleware, getA2Auth } from "../a2_framework/shared/auth.ts";
import { type A2Database, a2Schema, createA2SqliteDatabase } from "../a2_framework/shared/db.ts";
import { A2DomainError, A2UpstreamError } from "../a2_framework/shared/errors.ts";
import {
  type A2FetchLike,
  fetchWithRetryAndTimeout,
  runWithConcurrencyLimit,
} from "../a2_framework/shared/http.ts";
import { withA2Idempotency } from "../a2_framework/shared/idempotency.ts";

const SPEC_DIR = resolve(process.cwd(), "benchmarks/baselines/b_naive_json/specs");

function loadJsonSpec<T>(filename: string, schema: z.ZodType<T>): T {
  const raw: unknown = JSON.parse(readFileSync(resolve(SPEC_DIR, filename), "utf8"));
  return schema.parse(raw);
}

// --- Scenario 1: Naive Transfer Interpreter ---

const transferSpecSchema = z.object({
  name: z.string(),
  route: z.object({
    method: z.literal("POST"),
    path: z.string(),
    roles: z.array(z.string()),
  }),
  idempotencyHeader: z.string(),
  rules: z.object({
    disallowSameAccount: z.boolean(),
    requireSameCurrency: z.boolean(),
    maxAmount: z.string().nullable(),
  }),
});

const transferBodySchema = z.object({
  from_account_id: z.string().uuid(),
  to_account_id: z.string().uuid(),
  amount: z
    .string()
    .regex(/^-?\d+(\.\d+)?$/)
    .refine((v) => new Decimal(v).gt(new Decimal("0")), "Amount must be > 0"),
});

function createNaiveAppShell(): Hono {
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
  return app;
}

export function createBNaiveTransferApp(
  step: 0 | 1,
  db?: A2Database,
): { app: Hono; db: A2Database } {
  const spec = loadJsonSpec(
    step === 0 ? "scenario1_step0.json" : "scenario1_step1.json",
    transferSpecSchema,
  );
  const database = db ?? createA2SqliteDatabase(":memory:");
  const app = createNaiveAppShell();

  app.post(spec.route.path, a2AuthMiddleware(spec.route.roles), async (c) => {
    let rawBody: unknown;
    try {
      rawBody = await c.req.json();
    } catch {
      return c.json({ error: { code: "INVALID_JSON", message: "Invalid JSON" } }, 400);
    }
    const parsed = transferBodySchema.safeParse(rawBody);
    if (!parsed.success) {
      return c.json({ error: { code: "VALIDATION_ERROR", issues: parsed.error.issues } }, 400);
    }
    const body = parsed.data;
    const idemKey =
      c.req.header(spec.idempotencyHeader) ?? c.req.header(spec.idempotencyHeader.toLowerCase());

    const cached = await withA2Idempotency(database, spec.name, idemKey, 86400, async () => {
      if (spec.rules.disallowSameAccount && body.from_account_id === body.to_account_id) {
        throw new A2DomainError("SAME_ACCOUNT_TRANSFER", 400, "Accounts must differ");
      }
      if (
        spec.rules.maxAmount !== null &&
        new Decimal(body.amount).gt(new Decimal(spec.rules.maxAmount))
      ) {
        throw new A2DomainError("LIMIT_EXCEEDED", 400, "Amount exceeds max limit");
      }

      let transferId = "";
      let fromBal = "";
      let toBal = "";

      await database.runInTransaction(async (tx) => {
        const order = [
          { slot: "from" as const, id: body.from_account_id },
          { slot: "to" as const, id: body.to_account_id },
        ].sort((a, b) => a.id.localeCompare(b.id));

        let fromAcc: typeof a2Schema.accounts.$inferSelect | undefined;
        let toAcc: typeof a2Schema.accounts.$inferSelect | undefined;

        for (const item of order) {
          const rows = await tx
            .select()
            .from(a2Schema.accounts)
            .where(eq(a2Schema.accounts.id, item.id));
          if (!rows[0]) {
            throw new A2DomainError("ACCOUNT_NOT_FOUND", 404, "Account not found");
          }
          if (item.slot === "from") {
            fromAcc = rows[0];
          } else {
            toAcc = rows[0];
          }
        }
        if (!fromAcc || !toAcc) {
          throw new A2DomainError("ACCOUNT_NOT_FOUND", 404, "Account not found");
        }
        if (spec.rules.requireSameCurrency && fromAcc.currency !== toAcc.currency) {
          throw new A2DomainError("CURRENCY_MISMATCH", 400, "Currency mismatch");
        }

        const amountDec = new Decimal(body.amount);
        const curFrom = new Decimal(fromAcc.balance);
        if (curFrom.lt(amountDec)) {
          throw new A2DomainError("INSUFFICIENT_FUNDS", 409, "Insufficient funds");
        }
        fromBal = curFrom.minus(amountDec).toFixed(2);
        toBal = new Decimal(toAcc.balance).plus(amountDec).toFixed(2);

        await tx
          .update(a2Schema.accounts)
          .set({ balance: fromBal, updated_at: new Date().toISOString() })
          .where(eq(a2Schema.accounts.id, body.from_account_id));
        await tx
          .update(a2Schema.accounts)
          .set({ balance: toBal, updated_at: new Date().toISOString() })
          .where(eq(a2Schema.accounts.id, body.to_account_id));
        const inserted = await tx
          .insert(a2Schema.transfers)
          .values({
            from_account_id: body.from_account_id,
            to_account_id: body.to_account_id,
            amount: body.amount,
          })
          .returning();
        transferId = inserted[0]?.id ?? crypto.randomUUID();
      });

      return {
        status: 200,
        body: { transfer_id: transferId, from_balance: fromBal, to_balance: toBal },
      };
    });

    return Response.json(cached.body, { status: cached.status });
  });

  return { app, db: database };
}

// --- Scenario 2: Naive Webhook Interpreter ---

const webhookSpecSchema = z.object({
  name: z.string(),
  routes: z.array(
    z.object({
      id: z.enum(["receive", "replay"]),
      path: z.string(),
      hmacMaxAgeSec: z.number().int().optional(),
      idempotencyHeader: z.string().optional(),
      retryAttempts: z.number().int().optional(),
      retryBaseMs: z.number().int().optional(),
      dlqStatus: z.number().int().optional(),
      roles: z.array(z.string()).optional(),
    }),
  ),
});

const webhookBodySchema = z.object({
  event_id: z.string().min(1),
  order_id: z.string().min(1),
  action: z.string().min(1),
});

export function createBNaiveWebhookApp(opts?: {
  db?: A2Database;
  webhookSecret?: string;
  authSecret?: string;
}): { app: Hono; db: A2Database } {
  const spec = loadJsonSpec("scenario2_webhook.json", webhookSpecSchema);
  const receiveCfg = spec.routes.find((r) => r.id === "receive");
  const replayCfg = spec.routes.find((r) => r.id === "replay");
  if (!receiveCfg || !replayCfg) {
    throw new Error("Invalid scenario2_webhook naive spec");
  }
  const database = opts?.db ?? createA2SqliteDatabase(":memory:");
  const webhookSecret = opts?.webhookSecret ?? "whsec_dev_secret";
  const authSecret = opts?.authSecret ?? "mmx-dev-secret";
  const app = createNaiveAppShell();

  app.post(receiveCfg.path, async (c) => {
    const sig = c.req.header("x-webhook-signature") ?? "";
    const ts = c.req.header("x-webhook-timestamp") ?? "";
    const evtHdr = c.req.header(receiveCfg.idempotencyHeader ?? "x-webhook-event-id") ?? "";
    if (!sig || !ts || !evtHdr) {
      return c.json({ error: { code: "VALIDATION_ERROR", message: "Missing headers" } }, 400);
    }

    let rawBody: unknown;
    try {
      rawBody = await c.req.json();
    } catch {
      return c.json({ error: { code: "INVALID_JSON", message: "Invalid JSON" } }, 400);
    }
    const parsed = webhookBodySchema.safeParse(rawBody);
    if (!parsed.success) {
      return c.json({ error: { code: "VALIDATION_ERROR", issues: parsed.error.issues } }, 400);
    }
    const body = parsed.data;

    const maxAge = receiveCfg.hmacMaxAgeSec ?? 300;
    const tsNum = Number.parseInt(ts, 10);
    if (Number.isNaN(tsNum) || Math.abs(Math.floor(Date.now() / 1000) - tsNum) > maxAge) {
      throw new A2DomainError("EXPIRED_SIGNATURE", 401, "Webhook timestamp expired");
    }

    const expected = createHmac("sha256", webhookSecret)
      .update(`${ts}:${body.event_id}:${body.order_id}:${body.action}`)
      .digest("hex");
    const bufA = Buffer.from(sig, "utf8");
    const bufB = Buffer.from(expected, "utf8");
    if (bufA.length !== bufB.length || !timingSafeEqual(bufA, bufB)) {
      throw new A2DomainError("INVALID_SIGNATURE", 401, "Invalid HMAC signature");
    }

    const cached = await withA2Idempotency(database, spec.name, evtHdr, 86400, async () => {
      const maxAttempts = receiveCfg.retryAttempts ?? 3;
      const baseMs = receiveCfg.retryBaseMs ?? 10;
      let lastErr: unknown;

      for (let attempt = 1; attempt <= maxAttempts; attempt += 1) {
        try {
          if (body.action === "force_fail") {
            throw new Error("Simulated transient webhook processing failure");
          }
          const nextStatus: "PAID" | "FAILED" =
            body.action === "payment.failed" ? "FAILED" : "PAID";
          const found = await database.orm
            .select()
            .from(a2Schema.payments)
            .where(eq(a2Schema.payments.order_id, body.order_id));
          if (!found[0]) {
            throw new A2DomainError("PAYMENT_NOT_FOUND", 404, "Payment not found");
          }
          await database.orm
            .update(a2Schema.payments)
            .set({ status: nextStatus, updated_at: new Date().toISOString() })
            .where(eq(a2Schema.payments.order_id, body.order_id));
          return {
            status: 200,
            body: { status: "processed", order_id: body.order_id, payment_status: nextStatus },
          };
        } catch (err) {
          if (err instanceof A2DomainError) {
            throw err;
          }
          lastErr = err;
          if (attempt < maxAttempts) {
            await new Promise((r) => setTimeout(r, baseMs * 2 ** (attempt - 1)));
          }
        }
      }

      const inserted = await database.orm
        .insert(a2Schema.webhook_dlq)
        .values({
          event_id: body.event_id,
          order_id: body.order_id,
          action: body.action,
          error_message: lastErr instanceof Error ? lastErr.message : String(lastErr),
          replayed: false,
        })
        .returning();
      return {
        status: receiveCfg.dlqStatus ?? 202,
        body: {
          status: "dlq",
          event_id: body.event_id,
          dlq_id: inserted[0]?.id ?? "",
        },
      };
    });

    return Response.json(cached.body, { status: cached.status });
  });

  app.post(
    replayCfg.path,
    a2AuthMiddleware(replayCfg.roles ?? ["admin"], authSecret),
    async (c) => {
      const parsedId = z.string().uuid().safeParse(c.req.param("id"));
      if (!parsedId.success) {
        return c.json({ error: { code: "VALIDATION_ERROR" } }, 400);
      }
      const id = parsedId.data;
      const rows = await database.orm
        .select()
        .from(a2Schema.webhook_dlq)
        .where(eq(a2Schema.webhook_dlq.id, id));
      const dlqRow = rows[0];
      if (!dlqRow) {
        throw new A2DomainError("DLQ_ITEM_NOT_FOUND", 404, "DLQ record not found");
      }

      await database.runInTransaction(async (tx) => {
        await tx
          .update(a2Schema.payments)
          .set({ status: "PAID", updated_at: new Date().toISOString() })
          .where(eq(a2Schema.payments.order_id, dlqRow.order_id));
        await tx
          .update(a2Schema.webhook_dlq)
          .set({ replayed: true })
          .where(eq(a2Schema.webhook_dlq.id, id));
      });

      return c.json({ dlq_id: id, order_id: dlqRow.order_id, replayed: true }, 200);
    },
  );

  return { app, db: database };
}

// --- Scenario 3: Naive Dashboard Aggregator Interpreter ---

const dashboardSpecSchema = z.object({
  name: z.string(),
  route: z.object({ method: z.literal("GET"), path: z.string(), roles: z.array(z.string()) }),
  concurrency: z.number().int(),
  calls: z.array(
    z.object({
      key: z.enum(["profile", "credit", "notifications", "recommendations"]),
      pathTemplate: z.string(),
      timeoutMs: z.number().int(),
      retries: z.number().int(),
      required: z.boolean(),
      fallbackField: z.string().optional(),
    }),
  ),
});

const dashboardSchemaMap = {
  profile: z.object({ name: z.string(), tier: z.string() }),
  credit: z.object({ score: z.number().int() }),
  notifications: z.object({ unread: z.number().int() }),
  recommendations: z.object({ items: z.array(z.string()) }),
};

export function createBNaiveDashboardApp(opts: {
  baseUrl: string;
  fetchImpl?: A2FetchLike;
  mode: "step0" | "step2";
}): { app: Hono } {
  const spec = loadJsonSpec(
    opts.mode === "step0" ? "scenario3_step0.json" : "scenario3_step2.json",
    dashboardSpecSchema,
  );
  const fetchImpl = opts.fetchImpl ?? fetch;
  const app = createNaiveAppShell();

  app.get(spec.route.path, a2AuthMiddleware(spec.route.roles), async (c) => {
    const parsedUserId = z.string().uuid().safeParse(c.req.param("user_id"));
    if (!parsedUserId.success) {
      return c.json({ error: { code: "VALIDATION_ERROR" } }, 400);
    }
    const userId = parsedUserId.data;

    let profile: { name: string; tier: string } | undefined;
    let profileFailed = false;
    let creditScore: number | null = null;
    let unreadNotifs: number | null = null;
    let recommendations: string[] | null = null;
    let partialDegraded = false;

    const tasks = spec.calls.map((callCfg) => async () => {
      const targetUrl = `${opts.baseUrl.replace(/\/+$/, "")}${callCfg.pathTemplate.replace(":user_id", encodeURIComponent(userId))}`;
      if (callCfg.key === "profile") {
        try {
          const res = await fetchWithRetryAndTimeout({
            fetchImpl,
            url: targetUrl,
            timeoutMs: callCfg.timeoutMs,
            maxAttempts: callCfg.retries,
            baseMs: 100,
            schema: dashboardSchemaMap.profile,
          });
          profile = res.data;
        } catch {
          profileFailed = true;
        }
        return;
      }
      if (callCfg.key === "credit") {
        const res = await fetchWithRetryAndTimeout({
          fetchImpl,
          url: targetUrl,
          timeoutMs: callCfg.timeoutMs,
          maxAttempts: callCfg.retries,
          schema: dashboardSchemaMap.credit,
          fallback: { score: null },
        });
        creditScore = res.data.score;
        if (res.usedFallback) {
          partialDegraded = true;
        }
        return;
      }
      if (callCfg.key === "notifications") {
        const res = await fetchWithRetryAndTimeout({
          fetchImpl,
          url: targetUrl,
          timeoutMs: callCfg.timeoutMs,
          maxAttempts: callCfg.retries,
          schema: dashboardSchemaMap.notifications,
          fallback: { unread: null },
        });
        unreadNotifs = res.data.unread;
        if (res.usedFallback) {
          partialDegraded = true;
        }
        return;
      }
      const res = await fetchWithRetryAndTimeout({
        fetchImpl,
        url: targetUrl,
        timeoutMs: callCfg.timeoutMs,
        maxAttempts: callCfg.retries,
        schema: dashboardSchemaMap.recommendations,
        fallback: { items: null },
      });
      recommendations = res.data.items;
      if (res.usedFallback) {
        partialDegraded = true;
      }
    });

    await runWithConcurrencyLimit(spec.concurrency, tasks);
    if (profileFailed || !profile) {
      throw new A2UpstreamError("Profile service unavailable");
    }

    if (opts.mode === "step2") {
      return c.json(
        {
          profile,
          credit_score: creditScore,
          unread_notifications: unreadNotifs,
          recommendations,
          partial_degraded: partialDegraded,
        },
        200,
      );
    }

    return c.json(
      {
        profile,
        credit_score: creditScore,
        partial_degraded: partialDegraded,
      },
      200,
    );
  });

  return { app };
}

// --- Scenario 4: Naive ETL Batch Interpreter ---

const etlSpecSchema = z.object({
  name: z.string(),
  concurrency: z.number().int(),
  retryAttempts: z.number().int(),
  retryBaseMs: z.number().int(),
  updateStrategy: z.literal("higher_amount_only"),
  currencies: z.array(z.enum(["KRW", "USD"])),
});

const etlRowSchema = z.object({
  order_id: z.string().uuid(),
  customer_id: z.string().uuid(),
  amount: z.string().regex(/^-?\d+(\.\d+)?$/),
  currency: z.enum(["KRW", "USD"]),
  ordered_at: z.string().refine((v) => !Number.isNaN(Date.parse(v))),
});

export async function runBNaiveEtlJob(opts: {
  sourcePath: string;
  dlqPath: string;
  usdKrwRate: string;
  db?: A2Database;
}): Promise<{
  total_rows: number;
  succeeded: number;
  skipped: number;
  failed: number;
  duration_ms: number;
  db: A2Database;
}> {
  const start = performance.now();
  const spec = loadJsonSpec("scenario4_etl.json", etlSpecSchema);
  const database = opts.db ?? createA2SqliteDatabase(":memory:");
  await mkdir(dirname(opts.dlqPath), { recursive: true });
  const dlqStream = createWriteStream(opts.dlqPath, { encoding: "utf8" });

  let headers: string[] = [];
  let rowIndex = 0;
  let totalRows = 0;
  let succeeded = 0;
  let skipped = 0;
  let failed = 0;
  const rateDec = new Decimal(opts.usdKrwRate);
  const pendingRows: { rowNumber: number; rawLine: string; record: Record<string, string> }[] = [];

  const rl = createInterface({
    input: createReadStream(opts.sourcePath, { encoding: "utf8" }),
    crlfDelay: Number.POSITIVE_INFINITY,
  });

  for await (const rawLine of rl) {
    if (rawLine.trim().length === 0) {
      continue;
    }
    const cols = rawLine.split(",").map((c) => c.trim());
    if (rowIndex === 0) {
      headers = cols;
      rowIndex += 1;
      continue;
    }
    const record: Record<string, string> = {};
    for (let i = 0; i < headers.length; i += 1) {
      const h = headers[i];
      if (h !== undefined) {
        record[h] = cols[i] ?? "";
      }
    }
    pendingRows.push({ rowNumber: rowIndex, rawLine, record });
    rowIndex += 1;
  }

  await runWithConcurrencyLimit(
    spec.concurrency,
    pendingRows.map((item) => async () => {
      totalRows += 1;
      const parsed = etlRowSchema.safeParse(item.record);
      if (!parsed.success || !spec.currencies.includes(parsed.data.currency)) {
        failed += 1;
        dlqStream.write(
          `${JSON.stringify({ row_number: item.rowNumber, raw: item.rawLine, reason: "Invalid row" })}\n`,
        );
        return;
      }
      const row = parsed.data;
      const krw =
        row.currency === "USD"
          ? new Decimal(row.amount).times(rateDec).toFixed(2)
          : new Decimal(row.amount).toFixed(2);
      const orderedIso = new Date(row.ordered_at).toISOString();

      for (let attempt = 1; attempt <= spec.retryAttempts; attempt += 1) {
        try {
          const outcome = await database.runInTransaction(async (tx) => {
            const existingRows = await tx
              .select()
              .from(a2Schema.orders_etl)
              .where(eq(a2Schema.orders_etl.order_id, row.order_id));
            const existing = existingRows[0];
            if (!existing) {
              await tx.insert(a2Schema.orders_etl).values({
                order_id: row.order_id,
                customer_id: row.customer_id,
                amount: row.amount,
                krw_amount: krw,
                currency: row.currency,
                ordered_at: orderedIso,
              });
              return "succeeded" as const;
            }
            if (new Decimal(row.amount).gt(new Decimal(existing.amount))) {
              await tx
                .update(a2Schema.orders_etl)
                .set({ amount: row.amount, krw_amount: krw, ordered_at: orderedIso })
                .where(eq(a2Schema.orders_etl.order_id, row.order_id));
              return "succeeded" as const;
            }
            return "skipped" as const;
          });
          if (outcome === "succeeded") {
            succeeded += 1;
          } else {
            skipped += 1;
          }
          return;
        } catch {
          if (attempt >= spec.retryAttempts) {
            failed += 1;
            dlqStream.write(
              `${JSON.stringify({ row_number: item.rowNumber, raw: item.rawLine, reason: "DB failure" })}\n`,
            );
            return;
          }
          await new Promise((r) => setTimeout(r, spec.retryBaseMs * 2 ** (attempt - 1)));
        }
      }
    }),
  );

  await new Promise<void>((resolve) => {
    dlqStream.end(() => resolve());
  });
  const durationMs = Math.round(performance.now() - start);
  await database.orm.insert(a2Schema.etl_runs).values({
    total_rows: totalRows,
    succeeded,
    skipped,
    failed,
    duration_ms: durationMs,
  });

  return {
    total_rows: totalRows,
    succeeded,
    skipped,
    failed,
    duration_ms: durationMs,
    db: database,
  };
}

// --- Scenario 5: Naive Orders CRUD Interpreter ---

const ordersSpecSchema = z.object({
  name: z.string(),
  basePath: z.string(),
  roles: z.array(z.string()),
  defaultLimit: z.number().int(),
  maxLimit: z.number().int(),
  softDelete: z.boolean(),
  transitions: z.record(z.string(), z.array(z.string())),
});

export function createBNaiveOrdersApp(opts?: {
  db?: A2Database;
  authSecret?: string;
}): { app: Hono; db: A2Database } {
  const spec = loadJsonSpec("scenario5_orders.json", ordersSpecSchema);
  const database = opts?.db ?? createA2SqliteDatabase(":memory:");
  const authSecret = opts?.authSecret ?? "mmx-dev-secret";
  const app = createNaiveAppShell();

  app.post(spec.basePath, a2AuthMiddleware(spec.roles, authSecret), async (c) => {
    const auth = getA2Auth(c);
    let raw: unknown;
    try {
      raw = await c.req.json();
    } catch {
      return c.json({ error: { code: "INVALID_JSON" } }, 400);
    }
    const parsed = z
      .object({
        total_amount: z
          .string()
          .regex(/^-?\d+(\.\d+)?$/)
          .refine((v) => new Decimal(v).gt(new Decimal("0"))),
      })
      .safeParse(raw);
    if (!parsed.success) {
      return c.json({ error: { code: "VALIDATION_ERROR" } }, 400);
    }
    const rows = await database.orm
      .insert(a2Schema.orders)
      .values({ customer_id: auth.sub, status: "PENDING", total_amount: parsed.data.total_amount })
      .returning();
    const row = rows[0];
    if (!row) {
      throw new Error("Insert failed");
    }
    return c.json(
      {
        id: row.id,
        customer_id: row.customer_id,
        status: row.status,
        total_amount: row.total_amount,
      },
      201,
    );
  });

  app.get(spec.basePath, a2AuthMiddleware(spec.roles, authSecret), async (c) => {
    const auth = getA2Auth(c);
    const parsed = z
      .object({
        status: z.enum(["PENDING", "PAID", "SHIPPED", "CANCELLED"]).optional(),
        from: z.string().optional(),
        to: z.string().optional(),
        min_amount: z
          .string()
          .regex(/^-?\d+(\.\d+)?$/)
          .optional(),
        cursor: z.string().optional(),
        limit: z.coerce.number().int().min(1).max(spec.maxLimit).optional(),
        include_deleted: z.enum(["true", "false"]).optional(),
      })
      .safeParse(c.req.query());
    if (!parsed.success) {
      return c.json({ error: { code: "VALIDATION_ERROR" } }, 400);
    }
    const q = parsed.data;
    const conds: SQL[] = [];
    if (auth.role !== "admin") {
      conds.push(eq(a2Schema.orders.customer_id, auth.sub));
    }
    if (q.status) {
      conds.push(eq(a2Schema.orders.status, q.status));
    }
    if (q.from) {
      conds.push(gte(a2Schema.orders.created_at, q.from));
    }
    if (q.to) {
      conds.push(lte(a2Schema.orders.created_at, q.to));
    }
    if (spec.softDelete && !(auth.role === "admin" && q.include_deleted === "true")) {
      conds.push(isNull(a2Schema.orders.deleted_at));
    }
    if (q.cursor) {
      conds.push(gt(a2Schema.orders.created_at, q.cursor));
    }

    const base =
      conds.length > 0
        ? database.orm
            .select()
            .from(a2Schema.orders)
            .where(and(...conds))
            .orderBy(asc(a2Schema.orders.created_at))
        : database.orm.select().from(a2Schema.orders).orderBy(asc(a2Schema.orders.created_at));
    let rows = await base;
    if (q.min_amount) {
      const minDec = new Decimal(q.min_amount);
      rows = rows.filter((r) => new Decimal(r.total_amount).gte(minDec));
    }
    const items = rows.slice(0, q.limit ?? spec.defaultLimit);
    return c.json({ items, next_cursor: items[items.length - 1]?.created_at ?? null }, 200);
  });

  app.get(`${spec.basePath}/:id`, a2AuthMiddleware(spec.roles, authSecret), async (c) => {
    const auth = getA2Auth(c);
    const parsedId = z.string().uuid().safeParse(c.req.param("id"));
    if (!parsedId.success) {
      return c.json({ error: { code: "VALIDATION_ERROR" } }, 400);
    }
    const id = parsedId.data;
    const incDel = c.req.query("include_deleted") === "true";
    const rows = await database.orm
      .select()
      .from(a2Schema.orders)
      .where(eq(a2Schema.orders.id, id));
    const order = rows[0];
    if (!order) {
      throw new A2DomainError("ORDER_NOT_FOUND", 404, "Order not found");
    }
    if (auth.role !== "admin" && order.customer_id !== auth.sub) {
      throw new A2DomainError("FORBIDDEN_ORDER_ACCESS", 403, "Forbidden");
    }
    if (spec.softDelete && order.deleted_at !== null && !(auth.role === "admin" && incDel)) {
      throw new A2DomainError("ORDER_NOT_FOUND", 404, "Order not found");
    }
    return c.json(
      {
        id: order.id,
        customer_id: order.customer_id,
        status: order.status,
        total_amount: order.total_amount,
      },
      200,
    );
  });

  app.patch(`${spec.basePath}/:id/status`, a2AuthMiddleware(spec.roles, authSecret), async (c) => {
    const auth = getA2Auth(c);
    const parsedId = z.string().uuid().safeParse(c.req.param("id"));
    if (!parsedId.success) {
      return c.json({ error: { code: "VALIDATION_ERROR" } }, 400);
    }
    const id = parsedId.data;
    let raw: unknown;
    try {
      raw = await c.req.json();
    } catch {
      return c.json({ error: { code: "INVALID_JSON" } }, 400);
    }
    const parsed = z
      .object({ status: z.enum(["PENDING", "PAID", "SHIPPED", "CANCELLED"]) })
      .safeParse(raw);
    if (!parsed.success) {
      return c.json({ error: { code: "VALIDATION_ERROR" } }, 400);
    }
    const rows = await database.orm
      .select()
      .from(a2Schema.orders)
      .where(eq(a2Schema.orders.id, id));
    const order = rows[0];
    if (!order || order.deleted_at !== null) {
      throw new A2DomainError("ORDER_NOT_FOUND", 404, "Order not found");
    }
    if (auth.role !== "admin" && order.customer_id !== auth.sub) {
      throw new A2DomainError("FORBIDDEN_ORDER_ACCESS", 403, "Forbidden");
    }
    const allowed = spec.transitions[order.status] ?? [];
    if (!allowed.includes(parsed.data.status)) {
      throw new A2DomainError("INVALID_STATE_TRANSITION", 409, "Invalid state transition");
    }
    await database.orm
      .update(a2Schema.orders)
      .set({ status: parsed.data.status })
      .where(eq(a2Schema.orders.id, id));
    return c.json({ id, status: parsed.data.status }, 200);
  });

  app.delete(`${spec.basePath}/:id`, a2AuthMiddleware(spec.roles, authSecret), async (c) => {
    const auth = getA2Auth(c);
    const parsedId = z.string().uuid().safeParse(c.req.param("id"));
    if (!parsedId.success) {
      return c.json({ error: { code: "VALIDATION_ERROR" } }, 400);
    }
    const id = parsedId.data;
    const rows = await database.orm
      .select()
      .from(a2Schema.orders)
      .where(eq(a2Schema.orders.id, id));
    const order = rows[0];
    if (!order) {
      throw new A2DomainError("ORDER_NOT_FOUND", 404, "Order not found");
    }
    if (auth.role !== "admin" && order.customer_id !== auth.sub) {
      throw new A2DomainError("FORBIDDEN_ORDER_ACCESS", 403, "Forbidden");
    }
    await database.orm
      .update(a2Schema.orders)
      .set({ deleted_at: new Date().toISOString() })
      .where(eq(a2Schema.orders.id, id));
    return c.json({ id, deleted: true }, 200);
  });

  return { app, db: database };
}
