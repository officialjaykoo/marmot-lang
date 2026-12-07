import { Database } from "bun:sqlite";
import { createHmac, timingSafeEqual } from "node:crypto";
import { verifyA2Token } from "../a2_framework/shared/auth.ts";

export function createA1WebhookApp(webhookSecret: string): {
  fetch(req: Request): Promise<Response>;
  seedPayment(row: { id: string; order_id: string; status: string }): void;
  close(): void;
} {
  const sqlite = new Database(":memory:");
  sqlite.exec(`
    CREATE TABLE payments (id TEXT PRIMARY KEY, order_id TEXT UNIQUE NOT NULL, status TEXT NOT NULL, updated_at TEXT NOT NULL);
    CREATE TABLE webhook_dlq (id TEXT PRIMARY KEY, event_id TEXT NOT NULL, order_id TEXT NOT NULL, action TEXT NOT NULL, error_message TEXT NOT NULL, replayed INTEGER NOT NULL, created_at TEXT NOT NULL);
    CREATE TABLE idempotency_keys (key TEXT PRIMARY KEY, status INTEGER NOT NULL, body TEXT NOT NULL);
  `);

  async function handle(req: Request): Promise<Response> {
    const url = new URL(req.url);
    if (req.method === "POST" && url.pathname === "/v1/webhooks/payment") {
      const sig = req.headers.get("x-webhook-signature") ?? "";
      const ts = req.headers.get("x-webhook-timestamp") ?? "";
      const evtHdr = req.headers.get("x-webhook-event-id") ?? "";
      if (!sig || !ts || !evtHdr) {
        return Response.json(
          { error: { code: "VALIDATION_ERROR", message: "Missing headers" } },
          { status: 400 },
        );
      }
      let raw: { event_id?: string; order_id?: string; action?: string };
      try {
        raw = (await req.json()) as { event_id?: string; order_id?: string; action?: string };
      } catch {
        return Response.json({ error: { code: "INVALID_JSON" } }, { status: 400 });
      }
      const eventId = raw.event_id ?? "";
      const orderId = raw.order_id ?? "";
      const action = raw.action ?? "";
      if (!eventId || !orderId || !action) {
        return Response.json({ error: { code: "VALIDATION_ERROR" } }, { status: 400 });
      }
      const tsNum = Number.parseInt(ts, 10);
      if (Number.isNaN(tsNum) || Math.abs(Math.floor(Date.now() / 1000) - tsNum) > 300) {
        return Response.json(
          { error: { code: "EXPIRED_SIGNATURE", message: "Expired" } },
          { status: 401 },
        );
      }
      const expected = createHmac("sha256", webhookSecret)
        .update(`${ts}:${eventId}:${orderId}:${action}`)
        .digest("hex");
      const a = Buffer.from(sig, "utf8");
      const b = Buffer.from(expected, "utf8");
      if (a.length !== b.length || !timingSafeEqual(a, b)) {
        return Response.json(
          { error: { code: "INVALID_SIGNATURE", message: "Invalid sig" } },
          { status: 401 },
        );
      }
      const hit = sqlite
        .query("SELECT status, body FROM idempotency_keys WHERE key = ?")
        .get(evtHdr) as {
        status: number;
        body: string;
      } | null;
      if (hit) {
        return new Response(hit.body, {
          status: hit.status,
          headers: { "Content-Type": "application/json" },
        });
      }

      let lastErr: unknown;
      for (let attempt = 1; attempt <= 3; attempt += 1) {
        try {
          if (action === "force_fail") {
            throw new Error("Simulated failure");
          }
          const nextStatus = action === "payment.failed" ? "FAILED" : "PAID";
          const existing = sqlite
            .query("SELECT id FROM payments WHERE order_id = ?")
            .get(orderId) as { id: string } | null;
          if (!existing) {
            return Response.json(
              { error: { code: "PAYMENT_NOT_FOUND", message: "Not found" } },
              { status: 404 },
            );
          }
          sqlite
            .query("UPDATE payments SET status = ?, updated_at = ? WHERE order_id = ?")
            .run(nextStatus, new Date().toISOString(), orderId);
          const bodyObj = { status: "processed", order_id: orderId, payment_status: nextStatus };
          sqlite
            .query("INSERT INTO idempotency_keys (key, status, body) VALUES (?, ?, ?)")
            .run(evtHdr, 200, JSON.stringify(bodyObj));
          return Response.json(bodyObj, { status: 200 });
        } catch (err) {
          lastErr = err;
          if (attempt < 3) {
            await new Promise((r) => setTimeout(r, 10 * 2 ** (attempt - 1)));
          }
        }
      }
      const dlqId = crypto.randomUUID();
      sqlite
        .query(
          "INSERT INTO webhook_dlq (id, event_id, order_id, action, error_message, replayed, created_at) VALUES (?, ?, ?, ?, ?, 0, ?)",
        )
        .run(
          dlqId,
          eventId,
          orderId,
          action,
          lastErr instanceof Error ? lastErr.message : "err",
          new Date().toISOString(),
        );
      return Response.json({ status: "dlq", event_id: eventId, dlq_id: dlqId }, { status: 202 });
    }

    const replayMatch = /^\/v1\/webhooks\/dlq\/([^/]+)\/replay$/.exec(url.pathname);
    if (req.method === "POST" && replayMatch?.[1]) {
      const authHdr = req.headers.get("authorization");
      if (!authHdr?.startsWith("Bearer ")) {
        return Response.json({ error: { code: "UNAUTHORIZED" } }, { status: 401 });
      }
      const claims = await verifyA2Token(authHdr.slice(7).trim(), "mmx-dev-secret");
      if (!claims) {
        return Response.json({ error: { code: "UNAUTHORIZED" } }, { status: 401 });
      }
      if (claims.role !== "admin") {
        return Response.json({ error: { code: "FORBIDDEN" } }, { status: 403 });
      }
      const dlqId = replayMatch[1];
      const dlqRow = sqlite
        .query("SELECT id, order_id FROM webhook_dlq WHERE id = ?")
        .get(dlqId) as { id: string; order_id: string } | null;
      if (!dlqRow) {
        return Response.json({ error: { code: "DLQ_ITEM_NOT_FOUND" } }, { status: 404 });
      }
      sqlite
        .query("UPDATE payments SET status = 'PAID', updated_at = ? WHERE order_id = ?")
        .run(new Date().toISOString(), dlqRow.order_id);
      sqlite.query("UPDATE webhook_dlq SET replayed = 1 WHERE id = ?").run(dlqId);
      return Response.json(
        { dlq_id: dlqId, order_id: dlqRow.order_id, replayed: true },
        { status: 200 },
      );
    }

    return Response.json({ error: { code: "NOT_FOUND" } }, { status: 404 });
  }

  return {
    fetch: handle,
    seedPayment(row) {
      sqlite
        .query("INSERT INTO payments (id, order_id, status, updated_at) VALUES (?, ?, ?, ?)")
        .run(row.id, row.order_id, row.status, new Date().toISOString());
    },
    close: () => sqlite.close(),
  };
}
