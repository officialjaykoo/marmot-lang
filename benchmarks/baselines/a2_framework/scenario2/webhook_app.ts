import { createHmac, timingSafeEqual } from "node:crypto";
import { eq } from "drizzle-orm";
import { Hono } from "hono";
import { z } from "zod";
import { a2AuthMiddleware } from "../shared/auth.ts";
import { type A2Database, a2Schema, createA2SqliteDatabase } from "../shared/db.ts";
import { A2DomainError } from "../shared/errors.ts";
import { withA2Idempotency } from "../shared/idempotency.ts";

const webhookBodySchema = z.object({
  event_id: z.string().min(1),
  order_id: z.string().min(1),
  action: z.string().min(1),
});

const replayParamSchema = z.object({
  id: z.string().uuid(),
});

function verifyHmac(opts: {
  timestamp: string;
  eventId: string;
  orderId: string;
  action: string;
  signature: string;
  secret: string;
}): boolean {
  const payload = `${opts.timestamp}:${opts.eventId}:${opts.orderId}:${opts.action}`;
  const expected = createHmac("sha256", opts.secret).update(payload).digest("hex");
  const a = Buffer.from(opts.signature, "utf8");
  const b = Buffer.from(expected, "utf8");
  if (a.length !== b.length) {
    return false;
  }
  return timingSafeEqual(a, b);
}

export function createA2Scenario2WebhookApp(opts?: {
  db?: A2Database;
  webhookSecret?: string;
  authSecret?: string;
}): { app: Hono; db: A2Database } {
  const database = opts?.db ?? createA2SqliteDatabase(":memory:");
  const webhookSecret = opts?.webhookSecret ?? "whsec_dev_secret";
  const authSecret = opts?.authSecret ?? "mmx-dev-secret";
  const app = new Hono();

  app.onError((err) => {
    if (err instanceof A2DomainError) {
      return Response.json(
        { error: { code: err.code, message: err.message } },
        { status: err.httpStatus },
      );
    }
    const msg = err instanceof Error ? err.message : String(err);
    return Response.json({ error: { code: "INTERNAL_ERROR", message: msg } }, { status: 500 });
  });

  app.post("/v1/webhooks/payment", async (c) => {
    const sig = c.req.header("x-webhook-signature") ?? "";
    const ts = c.req.header("x-webhook-timestamp") ?? "";
    const evtHdr = c.req.header("x-webhook-event-id") ?? "";
    if (!sig || !ts || !evtHdr) {
      return c.json(
        { error: { code: "VALIDATION_ERROR", message: "Missing webhook headers" } },
        400,
      );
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

    const parsedTs = Number.parseInt(ts, 10);
    const nowSec = Math.floor(Date.now() / 1000);
    if (Number.isNaN(parsedTs) || Math.abs(nowSec - parsedTs) > 300) {
      throw new A2DomainError("EXPIRED_SIGNATURE", 401, "Webhook timestamp expired");
    }

    if (
      !verifyHmac({
        timestamp: ts,
        eventId: body.event_id,
        orderId: body.order_id,
        action: body.action,
        signature: sig,
        secret: webhookSecret,
      })
    ) {
      throw new A2DomainError("INVALID_SIGNATURE", 401, "Invalid webhook HMAC signature");
    }

    const cached = await withA2Idempotency(
      database,
      "receive_payment_webhook",
      evtHdr,
      86400,
      async () => {
        let lastErr: unknown;
        for (let attempt = 1; attempt <= 3; attempt += 1) {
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
              throw new A2DomainError("PAYMENT_NOT_FOUND", 404, "Payment record not found");
            }
            const updatedRows = await database.orm
              .update(a2Schema.payments)
              .set({ status: nextStatus, updated_at: new Date().toISOString() })
              .where(eq(a2Schema.payments.order_id, body.order_id))
              .returning();
            const updated = updatedRows[0];
            if (!updated) {
              throw new A2DomainError("PAYMENT_NOT_FOUND", 404, "Payment record not found");
            }
            return {
              status: 200,
              body: {
                status: "processed",
                order_id: updated.order_id,
                payment_status: updated.status,
              },
            };
          } catch (err) {
            if (err instanceof A2DomainError) {
              throw err;
            }
            lastErr = err;
            if (attempt < 3) {
              await new Promise((resolve) => setTimeout(resolve, 10 * 2 ** (attempt - 1)));
            }
          }
        }

        const errMsg = lastErr instanceof Error ? lastErr.message : String(lastErr);
        const dlqRows = await database.orm
          .insert(a2Schema.webhook_dlq)
          .values({
            event_id: body.event_id,
            order_id: body.order_id,
            action: body.action,
            error_message: errMsg,
            replayed: false,
          })
          .returning();
        const dlqRow = dlqRows[0];
        if (!dlqRow) {
          throw new Error("Failed to insert webhook DLQ record");
        }
        return {
          status: 202,
          body: {
            status: "dlq",
            event_id: body.event_id,
            dlq_id: dlqRow.id,
          },
        };
      },
    );

    return Response.json(cached.body, { status: cached.status });
  });

  app.post("/v1/webhooks/dlq/:id/replay", a2AuthMiddleware(["admin"], authSecret), async (c) => {
    const parsedParams = replayParamSchema.safeParse(c.req.param());
    if (!parsedParams.success) {
      return c.json(
        { error: { code: "VALIDATION_ERROR", issues: parsedParams.error.issues } },
        400,
      );
    }
    const dlqId = parsedParams.data.id;

    const dlqRows = await database.orm
      .select()
      .from(a2Schema.webhook_dlq)
      .where(eq(a2Schema.webhook_dlq.id, dlqId));
    const dlqRow = dlqRows[0];
    if (!dlqRow) {
      throw new A2DomainError("DLQ_ITEM_NOT_FOUND", 404, "Webhook DLQ record not found");
    }

    const result = await database.runInTransaction(async (tx) => {
      const paymentRows = await tx
        .update(a2Schema.payments)
        .set({ status: "PAID", updated_at: new Date().toISOString() })
        .where(eq(a2Schema.payments.order_id, dlqRow.order_id))
        .returning();
      if (!paymentRows[0]) {
        throw new A2DomainError("PAYMENT_NOT_FOUND", 404, "Payment record not found");
      }
      const marked = await tx
        .update(a2Schema.webhook_dlq)
        .set({ replayed: true })
        .where(eq(a2Schema.webhook_dlq.id, dlqId))
        .returning();
      return {
        dlq_id: marked[0]?.id ?? dlqId,
        order_id: paymentRows[0].order_id,
        replayed: marked[0]?.replayed ?? true,
      };
    });

    return c.json(result, 200);
  });

  return { app, db: database };
}
