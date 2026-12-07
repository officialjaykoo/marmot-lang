import Decimal from "decimal.js";
import { type SQL, and, asc, eq, gt, gte, isNull, lte } from "drizzle-orm";
import { Hono } from "hono";
import { z } from "zod";
import { a2AuthMiddleware, getA2Auth } from "../shared/auth.ts";
import { type A2Database, a2Schema, createA2SqliteDatabase } from "../shared/db.ts";
import { A2DomainError } from "../shared/errors.ts";

const ORDER_STATUSES = ["PENDING", "PAID", "SHIPPED", "CANCELLED"] as const;

const createOrderSchema = z.object({
  total_amount: z
    .string()
    .regex(/^-?\d+(\.\d+)?$/)
    .refine((v) => new Decimal(v).gt(new Decimal("0")), "Amount must be > 0"),
});

const listOrdersQuerySchema = z.object({
  status: z.enum(ORDER_STATUSES).optional(),
  from: z.string().optional(),
  to: z.string().optional(),
  min_amount: z
    .string()
    .regex(/^-?\d+(\.\d+)?$/)
    .optional(),
  cursor: z.string().optional(),
  limit: z.coerce.number().int().min(1).max(100).optional(),
  include_deleted: z.enum(["true", "false"]).optional(),
});

const idParamSchema = z.object({ id: z.string().uuid() });

const updateStatusSchema = z.object({
  status: z.enum(ORDER_STATUSES),
});

function canTransitionOrder(currentStatus: string, nextStatus: string): boolean {
  if (currentStatus === "PENDING") {
    return nextStatus === "PAID" || nextStatus === "CANCELLED";
  }
  if (currentStatus === "PAID") {
    return nextStatus === "SHIPPED" || nextStatus === "CANCELLED";
  }
  return false;
}

export function createA2Scenario5OrdersApp(opts?: {
  db?: A2Database;
  authSecret?: string;
}): { app: Hono; db: A2Database } {
  const database = opts?.db ?? createA2SqliteDatabase(":memory:");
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

  app.post("/v1/orders", a2AuthMiddleware(["user", "admin"], authSecret), async (c) => {
    const auth = getA2Auth(c);
    let rawBody: unknown;
    try {
      rawBody = await c.req.json();
    } catch {
      return c.json({ error: { code: "INVALID_JSON", message: "Invalid JSON" } }, 400);
    }
    const parsed = createOrderSchema.safeParse(rawBody);
    if (!parsed.success) {
      return c.json({ error: { code: "VALIDATION_ERROR", issues: parsed.error.issues } }, 400);
    }
    const inserted = await database.orm
      .insert(a2Schema.orders)
      .values({
        customer_id: auth.sub,
        status: "PENDING",
        total_amount: parsed.data.total_amount,
      })
      .returning();
    const row = inserted[0];
    if (!row) {
      throw new Error("Failed to insert order");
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

  app.get("/v1/orders", a2AuthMiddleware(["user", "admin"], authSecret), async (c) => {
    const auth = getA2Auth(c);
    const parsed = listOrdersQuerySchema.safeParse(c.req.query());
    if (!parsed.success) {
      return c.json({ error: { code: "VALIDATION_ERROR", issues: parsed.error.issues } }, 400);
    }
    const q = parsed.data;
    const includeDeleted = q.include_deleted === "true";

    const conditions: SQL[] = [];
    if (auth.role !== "admin") {
      conditions.push(eq(a2Schema.orders.customer_id, auth.sub));
    }
    if (q.status !== undefined) {
      conditions.push(eq(a2Schema.orders.status, q.status));
    }
    if (q.from !== undefined) {
      conditions.push(gte(a2Schema.orders.created_at, q.from));
    }
    if (q.to !== undefined) {
      conditions.push(lte(a2Schema.orders.created_at, q.to));
    }
    if (!(auth.role === "admin" && includeDeleted)) {
      conditions.push(isNull(a2Schema.orders.deleted_at));
    }
    if (q.cursor !== undefined) {
      conditions.push(gt(a2Schema.orders.created_at, q.cursor));
    }

    const baseQuery =
      conditions.length > 0
        ? database.orm
            .select()
            .from(a2Schema.orders)
            .where(and(...conditions))
            .orderBy(asc(a2Schema.orders.created_at))
        : database.orm.select().from(a2Schema.orders).orderBy(asc(a2Schema.orders.created_at));

    let rows = await baseQuery;
    if (q.min_amount !== undefined) {
      const minDec = new Decimal(q.min_amount);
      rows = rows.filter((r) => new Decimal(r.total_amount).gte(minDec));
    }

    const limit = q.limit ?? 20;
    const items = rows.slice(0, limit);
    const nextCursor = items[items.length - 1]?.created_at ?? null;
    return c.json({ items, next_cursor: nextCursor }, 200);
  });

  app.get("/v1/orders/:id", a2AuthMiddleware(["user", "admin"], authSecret), async (c) => {
    const auth = getA2Auth(c);
    const parsedParams = idParamSchema.safeParse(c.req.param());
    if (!parsedParams.success) {
      return c.json(
        { error: { code: "VALIDATION_ERROR", issues: parsedParams.error.issues } },
        400,
      );
    }
    const includeDeleted = c.req.query("include_deleted") === "true";

    const rows = await database.orm
      .select()
      .from(a2Schema.orders)
      .where(eq(a2Schema.orders.id, parsedParams.data.id));
    const order = rows[0];
    if (!order) {
      throw new A2DomainError("ORDER_NOT_FOUND", 404, "Order not found");
    }
    if (auth.role !== "admin" && order.customer_id !== auth.sub) {
      throw new A2DomainError("FORBIDDEN_ORDER_ACCESS", 403, "Access denied to order");
    }
    if (order.deleted_at !== null && !(auth.role === "admin" && includeDeleted)) {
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

  app.patch("/v1/orders/:id/status", a2AuthMiddleware(["user", "admin"], authSecret), async (c) => {
    const auth = getA2Auth(c);
    const parsedParams = idParamSchema.safeParse(c.req.param());
    if (!parsedParams.success) {
      return c.json(
        { error: { code: "VALIDATION_ERROR", issues: parsedParams.error.issues } },
        400,
      );
    }
    let rawBody: unknown;
    try {
      rawBody = await c.req.json();
    } catch {
      return c.json({ error: { code: "INVALID_JSON", message: "Invalid JSON" } }, 400);
    }
    const parsedBody = updateStatusSchema.safeParse(rawBody);
    if (!parsedBody.success) {
      return c.json({ error: { code: "VALIDATION_ERROR", issues: parsedBody.error.issues } }, 400);
    }

    const rows = await database.orm
      .select()
      .from(a2Schema.orders)
      .where(eq(a2Schema.orders.id, parsedParams.data.id));
    const order = rows[0];
    if (!order) {
      throw new A2DomainError("ORDER_NOT_FOUND", 404, "Order not found");
    }
    if (auth.role !== "admin" && order.customer_id !== auth.sub) {
      throw new A2DomainError("FORBIDDEN_ORDER_ACCESS", 403, "Access denied to order");
    }
    if (order.deleted_at !== null) {
      throw new A2DomainError("ORDER_NOT_FOUND", 404, "Order not found");
    }
    if (!canTransitionOrder(order.status, parsedBody.data.status)) {
      throw new A2DomainError("INVALID_STATE_TRANSITION", 409, "Invalid order state transition");
    }

    const updated = await database.orm
      .update(a2Schema.orders)
      .set({ status: parsedBody.data.status })
      .where(eq(a2Schema.orders.id, order.id))
      .returning();

    return c.json(
      {
        id: updated[0]?.id ?? order.id,
        status: updated[0]?.status ?? parsedBody.data.status,
      },
      200,
    );
  });

  app.delete("/v1/orders/:id", a2AuthMiddleware(["user", "admin"], authSecret), async (c) => {
    const auth = getA2Auth(c);
    const parsedParams = idParamSchema.safeParse(c.req.param());
    if (!parsedParams.success) {
      return c.json(
        { error: { code: "VALIDATION_ERROR", issues: parsedParams.error.issues } },
        400,
      );
    }
    const rows = await database.orm
      .select()
      .from(a2Schema.orders)
      .where(eq(a2Schema.orders.id, parsedParams.data.id));
    const order = rows[0];
    if (!order) {
      throw new A2DomainError("ORDER_NOT_FOUND", 404, "Order not found");
    }
    if (auth.role !== "admin" && order.customer_id !== auth.sub) {
      throw new A2DomainError("FORBIDDEN_ORDER_ACCESS", 403, "Access denied to order");
    }

    const updated = await database.orm
      .update(a2Schema.orders)
      .set({ deleted_at: new Date().toISOString() })
      .where(eq(a2Schema.orders.id, order.id))
      .returning();

    return c.json({ id: updated[0]?.id ?? order.id, deleted: true }, 200);
  });

  return { app, db: database };
}
