import Decimal from "decimal.js";
import { eq } from "drizzle-orm";
import { Hono } from "hono";
import { z } from "zod";
import { a2AuthMiddleware } from "../shared/auth.ts";
import { type A2Database, a2Schema, createA2SqliteDatabase } from "../shared/db.ts";
import { A2DomainError, A2UpstreamError } from "../shared/errors.ts";
import { withA2Idempotency } from "../shared/idempotency.ts";

const transferBodySchema = z.object({
  from_account_id: z.string().uuid(),
  to_account_id: z.string().uuid(),
  amount: z
    .string()
    .regex(/^-?\d+(\.\d+)?$/)
    .refine((v) => new Decimal(v).gt(new Decimal("0")), "Amount must be > 0"),
});

export function createA2Scenario1Step1App(db?: A2Database): { app: Hono; db: A2Database } {
  const database = db ?? createA2SqliteDatabase(":memory:");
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

  app.post("/v1/transfers", a2AuthMiddleware(["user", "admin"]), async (c) => {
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
    const idemKey = c.req.header("Idempotency-Key") ?? c.req.header("idempotency-key");

    const cached = await withA2Idempotency(database, "transfer_funds", idemKey, 86400, async () => {
      if (body.from_account_id === body.to_account_id) {
        throw new A2DomainError(
          "SAME_ACCOUNT_TRANSFER",
          400,
          "Source and destination accounts must differ",
        );
      }

      // Step 1 change: max single transfer limit 1,000,000.00
      if (new Decimal(body.amount).gt(new Decimal("1000000.00"))) {
        throw new A2DomainError(
          "LIMIT_EXCEEDED",
          400,
          "Single transfer exceeds 1,000,000.00 limit",
        );
      }

      let transferId = "";
      let fromBalance = "";
      let toBalance = "";

      await database.runInTransaction(async (tx) => {
        const lockOrder = [
          { slot: "from" as const, id: body.from_account_id },
          { slot: "to" as const, id: body.to_account_id },
        ].sort((a, b) => a.id.localeCompare(b.id));

        let fromAcc: typeof a2Schema.accounts.$inferSelect | undefined;
        let toAcc: typeof a2Schema.accounts.$inferSelect | undefined;

        for (const item of lockOrder) {
          const rows = await tx
            .select()
            .from(a2Schema.accounts)
            .where(eq(a2Schema.accounts.id, item.id));
          const row = rows[0];
          if (!row) {
            throw new A2DomainError("ACCOUNT_NOT_FOUND", 404, "Account does not exist");
          }
          if (item.slot === "from") {
            fromAcc = row;
          } else {
            toAcc = row;
          }
        }

        if (!fromAcc || !toAcc) {
          throw new A2DomainError("ACCOUNT_NOT_FOUND", 404, "Account does not exist");
        }

        // Step 1 change: currency mismatch check
        if (fromAcc.currency !== toAcc.currency) {
          throw new A2DomainError("CURRENCY_MISMATCH", 400, "Account currencies must match");
        }

        if (new Decimal(fromAcc.balance).lt(new Decimal(body.amount))) {
          throw new A2DomainError("INSUFFICIENT_FUNDS", 409, "Insufficient account balance");
        }

        const nextFrom = new Decimal(fromAcc.balance).minus(new Decimal(body.amount)).toFixed(2);
        const nextTo = new Decimal(toAcc.balance).plus(new Decimal(body.amount)).toFixed(2);

        const debited = await tx
          .update(a2Schema.accounts)
          .set({ balance: nextFrom })
          .where(eq(a2Schema.accounts.id, body.from_account_id))
          .returning();
        const credited = await tx
          .update(a2Schema.accounts)
          .set({ balance: nextTo })
          .where(eq(a2Schema.accounts.id, body.to_account_id))
          .returning();
        const inserted = await tx
          .insert(a2Schema.transfers)
          .values({
            from_account_id: body.from_account_id,
            to_account_id: body.to_account_id,
            amount: body.amount,
          })
          .returning();

        const dRow = debited[0];
        const cRow = credited[0];
        const tRow = inserted[0];
        if (!dRow || !cRow || !tRow) {
          throw new Error("Transaction persistence failed");
        }
        transferId = tRow.id;
        fromBalance = dRow.balance;
        toBalance = cRow.balance;
      });

      return {
        status: 200,
        body: {
          transfer_id: transferId,
          from_balance: fromBalance,
          to_balance: toBalance,
        },
      };
    });

    return Response.json(cached.body, { status: cached.status });
  });

  return { app, db: database };
}
