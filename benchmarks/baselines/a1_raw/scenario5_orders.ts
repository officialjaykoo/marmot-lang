import { Database } from "bun:sqlite";
import Decimal from "decimal.js";
import { verifyA2Token } from "../a2_framework/shared/auth.ts";

function canTransition(cur: string, next: string): boolean {
  if (cur === "PENDING") {
    return next === "PAID" || next === "CANCELLED";
  }
  if (cur === "PAID") {
    return next === "SHIPPED" || next === "CANCELLED";
  }
  return false;
}

export function createA1OrdersApp(): {
  fetch(req: Request): Promise<Response>;
  seedOrder(row: {
    id: string;
    customer_id: string;
    status: string;
    total_amount: string;
    deleted_at: string | null;
    created_at?: string;
  }): void;
  close(): void;
} {
  const sqlite = new Database(":memory:");
  sqlite.exec(`
    CREATE TABLE orders (id TEXT PRIMARY KEY, customer_id TEXT NOT NULL, status TEXT NOT NULL, total_amount TEXT NOT NULL, deleted_at TEXT, created_at TEXT NOT NULL);
  `);

  async function handle(req: Request): Promise<Response> {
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

    const url = new URL(req.url);
    if (req.method === "POST" && url.pathname === "/v1/orders") {
      const body = (await req.json()) as { total_amount?: string };
      if (!body.total_amount || new Decimal(body.total_amount).lte(0)) {
        return Response.json({ error: { code: "VALIDATION_ERROR" } }, { status: 400 });
      }
      const id = crypto.randomUUID();
      sqlite
        .query(
          "INSERT INTO orders (id, customer_id, status, total_amount, deleted_at, created_at) VALUES (?, ?, 'PENDING', ?, NULL, ?)",
        )
        .run(id, claims.sub, body.total_amount, new Date().toISOString());
      return Response.json(
        { id, customer_id: claims.sub, status: "PENDING", total_amount: body.total_amount },
        { status: 201 },
      );
    }

    if (req.method === "GET" && url.pathname === "/v1/orders") {
      const status = url.searchParams.get("status");
      const from = url.searchParams.get("from");
      const to = url.searchParams.get("to");
      const minAmount = url.searchParams.get("min_amount");
      const cursor = url.searchParams.get("cursor");
      const rawLimit = url.searchParams.get("limit");
      const limit = rawLimit !== null ? Number.parseInt(rawLimit, 10) : 20;
      if (Number.isNaN(limit) || limit < 1 || limit > 100) {
        return Response.json({ error: { code: "VALIDATION_ERROR" } }, { status: 400 });
      }
      const includeDeleted = url.searchParams.get("include_deleted") === "true";

      let rows = sqlite
        .query(
          "SELECT id, customer_id, status, total_amount, deleted_at, created_at FROM orders ORDER BY created_at ASC",
        )
        .all() as {
        id: string;
        customer_id: string;
        status: string;
        total_amount: string;
        deleted_at: string | null;
        created_at: string;
      }[];

      rows = rows.filter((r) => {
        if (claims.role !== "admin" && r.customer_id !== claims.sub) {
          return false;
        }
        if (status && r.status !== status) {
          return false;
        }
        if (from && r.created_at < from) {
          return false;
        }
        if (to && r.created_at > to) {
          return false;
        }
        if (minAmount && new Decimal(r.total_amount).lt(new Decimal(minAmount))) {
          return false;
        }
        if (!(claims.role === "admin" && includeDeleted) && r.deleted_at !== null) {
          return false;
        }
        if (cursor && r.created_at <= cursor) {
          return false;
        }
        return true;
      });

      const items = rows.slice(0, limit);
      const nextCursor = items[items.length - 1]?.created_at ?? null;
      return Response.json({ items, next_cursor: nextCursor }, { status: 200 });
    }

    const patchMatch = /^\/v1\/orders\/([^/]+)\/status$/.exec(url.pathname);
    if (req.method === "PATCH" && patchMatch?.[1]) {
      const id = patchMatch[1];
      const row = sqlite.query("SELECT * FROM orders WHERE id = ?").get(id) as {
        id: string;
        customer_id: string;
        status: string;
        deleted_at: string | null;
      } | null;
      if (!row || row.deleted_at !== null) {
        return Response.json({ error: { code: "ORDER_NOT_FOUND" } }, { status: 404 });
      }
      if (claims.role !== "admin" && row.customer_id !== claims.sub) {
        return Response.json({ error: { code: "FORBIDDEN_ORDER_ACCESS" } }, { status: 403 });
      }
      const body = (await req.json()) as { status?: string };
      const nextStatus = body.status ?? "";
      if (!canTransition(row.status, nextStatus)) {
        return Response.json({ error: { code: "INVALID_STATE_TRANSITION" } }, { status: 409 });
      }
      sqlite.query("UPDATE orders SET status = ? WHERE id = ?").run(nextStatus, id);
      return Response.json({ id, status: nextStatus }, { status: 200 });
    }

    const itemMatch = /^\/v1\/orders\/([^/]+)$/.exec(url.pathname);
    if (itemMatch?.[1]) {
      const id = itemMatch[1];
      const row = sqlite.query("SELECT * FROM orders WHERE id = ?").get(id) as {
        id: string;
        customer_id: string;
        status: string;
        total_amount: string;
        deleted_at: string | null;
      } | null;
      if (!row) {
        return Response.json({ error: { code: "ORDER_NOT_FOUND" } }, { status: 404 });
      }
      if (claims.role !== "admin" && row.customer_id !== claims.sub) {
        return Response.json({ error: { code: "FORBIDDEN_ORDER_ACCESS" } }, { status: 403 });
      }
      if (req.method === "GET") {
        const incDel = url.searchParams.get("include_deleted") === "true";
        if (row.deleted_at !== null && !(claims.role === "admin" && incDel)) {
          return Response.json({ error: { code: "ORDER_NOT_FOUND" } }, { status: 404 });
        }
        return Response.json(
          {
            id: row.id,
            customer_id: row.customer_id,
            status: row.status,
            total_amount: row.total_amount,
          },
          { status: 200 },
        );
      }
      if (req.method === "DELETE") {
        sqlite
          .query("UPDATE orders SET deleted_at = ? WHERE id = ?")
          .run(new Date().toISOString(), id);
        return Response.json({ id: row.id, deleted: true }, { status: 200 });
      }
    }

    return Response.json({ error: { code: "NOT_FOUND" } }, { status: 404 });
  }

  return {
    fetch: handle,
    seedOrder(row) {
      sqlite
        .query(
          "INSERT INTO orders (id, customer_id, status, total_amount, deleted_at, created_at) VALUES (?, ?, ?, ?, ?, ?)",
        )
        .run(
          row.id,
          row.customer_id,
          row.status,
          row.total_amount,
          row.deleted_at,
          row.created_at ?? new Date().toISOString(),
        );
    },
    close: () => sqlite.close(),
  };
}
