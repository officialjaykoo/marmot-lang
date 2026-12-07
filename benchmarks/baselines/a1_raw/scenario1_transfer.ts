import { Database, type SQLQueryBindings } from "bun:sqlite";
import Decimal from "decimal.js";
import { verifyA2Token } from "../a2_framework/shared/auth.ts";

const UUID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[1-5][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i;
const DEC_RE = /^-?\d+(\.\d+)?$/;

export interface A1DbHandle {
  readonly sqlite: Database;
  seedAccount(acc: {
    id: string;
    owner_id: string;
    balance: string;
    currency: "KRW" | "USD";
  }): void;
  getAccountBalance(id: string): string | undefined;
  close(): void;
}

export function createA1TransferApp(step: 0 | 1): {
  fetch(req: Request): Promise<Response>;
  db: A1DbHandle;
} {
  const sqlite = new Database(":memory:");
  sqlite.exec(`
    CREATE TABLE accounts (id TEXT PRIMARY KEY, owner_id TEXT NOT NULL, balance TEXT NOT NULL, currency TEXT NOT NULL, updated_at TEXT NOT NULL);
    CREATE TABLE transfers (id TEXT PRIMARY KEY, from_account_id TEXT NOT NULL, to_account_id TEXT NOT NULL, amount TEXT NOT NULL, created_at TEXT NOT NULL);
    CREATE TABLE idempotency_keys (key TEXT PRIMARY KEY, status INTEGER NOT NULL, body TEXT NOT NULL);
  `);

  let txQueue: Promise<void> = Promise.resolve();
  async function withTx<T>(fn: () => T): Promise<T> {
    const prev = txQueue;
    let release: (() => void) | undefined;
    txQueue = new Promise<void>((r) => {
      release = r;
    });
    await prev;
    sqlite.exec("BEGIN IMMEDIATE;");
    try {
      const res = fn();
      sqlite.exec("COMMIT;");
      return res;
    } catch (err) {
      sqlite.exec("ROLLBACK;");
      throw err;
    } finally {
      release?.();
    }
  }

  async function handle(req: Request): Promise<Response> {
    const url = new URL(req.url);
    if (req.method !== "POST" || url.pathname !== "/v1/transfers") {
      return Response.json({ error: { code: "NOT_FOUND", message: "Not found" } }, { status: 404 });
    }
    const authHdr = req.headers.get("authorization");
    if (!authHdr?.startsWith("Bearer ")) {
      return Response.json(
        { error: { code: "UNAUTHORIZED", message: "Missing auth" } },
        { status: 401 },
      );
    }
    const claims = await verifyA2Token(authHdr.slice(7).trim(), "mmx-dev-secret");
    if (!claims) {
      return Response.json(
        { error: { code: "UNAUTHORIZED", message: "Bad token" } },
        { status: 401 },
      );
    }
    if (claims.role !== "user" && claims.role !== "admin") {
      return Response.json({ error: { code: "FORBIDDEN", message: "Forbidden" } }, { status: 403 });
    }

    let raw: unknown;
    try {
      raw = await req.json();
    } catch {
      return Response.json(
        { error: { code: "INVALID_JSON", message: "Invalid JSON" } },
        { status: 400 },
      );
    }
    if (typeof raw !== "object" || raw === null) {
      return Response.json(
        { error: { code: "VALIDATION_ERROR", message: "Body must be object" } },
        { status: 400 },
      );
    }
    const rec = raw as Record<string, unknown>;
    const fromId = typeof rec.from_account_id === "string" ? rec.from_account_id : "";
    const toId = typeof rec.to_account_id === "string" ? rec.to_account_id : "";
    const amount = typeof rec.amount === "string" ? rec.amount : "";

    if (
      !UUID_RE.test(fromId) ||
      !UUID_RE.test(toId) ||
      fromId === toId ||
      !DEC_RE.test(amount) ||
      new Decimal(amount).lte(0)
    ) {
      return Response.json(
        { error: { code: "VALIDATION_ERROR", message: "Invalid input" } },
        { status: 400 },
      );
    }

    const idemKey = req.headers.get("Idempotency-Key");
    if (idemKey) {
      const hit = sqlite
        .query("SELECT status, body FROM idempotency_keys WHERE key = ?")
        .get(idemKey) as {
        status: number;
        body: string;
      } | null;
      if (hit) {
        return new Response(hit.body, {
          status: hit.status,
          headers: { "Content-Type": "application/json" },
        });
      }
    }

    if (fromId === toId) {
      return Response.json(
        { error: { code: "SAME_ACCOUNT_TRANSFER", message: "Same account" } },
        { status: 400 },
      );
    }
    if (step === 1 && new Decimal(amount).gt(new Decimal("1000000.00"))) {
      return Response.json(
        { error: { code: "LIMIT_EXCEEDED", message: "Limit exceeded" } },
        { status: 400 },
      );
    }

    try {
      const result = await withTx(() => {
        if (idemKey) {
          const hit = sqlite
            .query("SELECT status, body FROM idempotency_keys WHERE key = ?")
            .get(idemKey) as {
            status: number;
            body: string;
          } | null;
          if (hit) {
            return { status: hit.status, bodyObj: JSON.parse(hit.body) as Record<string, unknown> };
          }
        }
        const fromAcc = sqlite
          .query("SELECT id, balance, currency FROM accounts WHERE id = ?")
          .get(fromId) as {
          id: string;
          balance: string;
          currency: string;
        } | null;
        const toAcc = sqlite
          .query("SELECT id, balance, currency FROM accounts WHERE id = ?")
          .get(toId) as {
          id: string;
          balance: string;
          currency: string;
        } | null;
        if (!fromAcc || !toAcc) {
          return {
            status: 404,
            bodyObj: { error: { code: "ACCOUNT_NOT_FOUND", message: "Account not found" } },
          };
        }
        if (step === 1 && fromAcc.currency !== toAcc.currency) {
          return {
            status: 400,
            bodyObj: { error: { code: "CURRENCY_MISMATCH", message: "Currency mismatch" } },
          };
        }
        if (new Decimal(fromAcc.balance).lt(new Decimal(amount))) {
          return {
            status: 409,
            bodyObj: { error: { code: "INSUFFICIENT_FUNDS", message: "Insufficient funds" } },
          };
        }
        const nextFrom = new Decimal(fromAcc.balance).minus(new Decimal(amount)).toFixed(2);
        const nextTo = new Decimal(toAcc.balance).plus(new Decimal(amount)).toFixed(2);
        sqlite.query("UPDATE accounts SET balance = ? WHERE id = ?").run(nextFrom, fromId);
        sqlite.query("UPDATE accounts SET balance = ? WHERE id = ?").run(nextTo, toId);
        const transferId = crypto.randomUUID();
        sqlite
          .query(
            "INSERT INTO transfers (id, from_account_id, to_account_id, amount, created_at) VALUES (?, ?, ?, ?, ?)",
          )
          .run(transferId, fromId, toId, amount, new Date().toISOString());
        const bodyObj = { transfer_id: transferId, from_balance: nextFrom, to_balance: nextTo };
        if (idemKey) {
          sqlite
            .query("INSERT INTO idempotency_keys (key, status, body) VALUES (?, ?, ?)")
            .run(idemKey, 200, JSON.stringify(bodyObj));
        }
        return { status: 200, bodyObj };
      });
      return Response.json(result.bodyObj, { status: result.status });
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      return Response.json({ error: { code: "INTERNAL_ERROR", message: msg } }, { status: 500 });
    }
  }

  return {
    fetch: handle,
    db: {
      sqlite,
      seedAccount(acc) {
        const vals: SQLQueryBindings[] = [
          acc.id,
          acc.owner_id,
          acc.balance,
          acc.currency,
          new Date().toISOString(),
        ];
        sqlite
          .query(
            "INSERT INTO accounts (id, owner_id, balance, currency, updated_at) VALUES (?, ?, ?, ?, ?)",
          )
          .run(...vals);
      },
      getAccountBalance(id) {
        const row = sqlite.query("SELECT balance FROM accounts WHERE id = ?").get(id) as {
          balance: string;
        } | null;
        return row?.balance;
      },
      close: () => sqlite.close(),
    },
  };
}
