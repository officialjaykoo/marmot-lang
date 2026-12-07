import { Database, type SQLQueryBindings } from "bun:sqlite";
import { type BunSQLiteDatabase, drizzle } from "drizzle-orm/bun-sqlite";
import { integer, sqliteTable, text } from "drizzle-orm/sqlite-core";

export const accountsTable = sqliteTable("accounts", {
  id: text("id")
    .primaryKey()
    .$defaultFn(() => crypto.randomUUID()),
  owner_id: text("owner_id").notNull(),
  balance: text("balance").notNull(),
  currency: text("currency", { enum: ["KRW", "USD"] }).notNull(),
  updated_at: text("updated_at")
    .notNull()
    .$defaultFn(() => new Date().toISOString()),
});

export const transfersTable = sqliteTable("transfers", {
  id: text("id")
    .primaryKey()
    .$defaultFn(() => crypto.randomUUID()),
  from_account_id: text("from_account_id").notNull(),
  to_account_id: text("to_account_id").notNull(),
  amount: text("amount").notNull(),
  created_at: text("created_at")
    .notNull()
    .$defaultFn(() => new Date().toISOString()),
});

export const idempotencyKeysTable = sqliteTable("idempotency_keys", {
  key: text("key").primaryKey(),
  endpoint_id: text("endpoint_id").notNull(),
  response_status: integer("response_status").notNull(),
  response_body: text("response_body", { mode: "json" }).$type<Record<string, unknown>>().notNull(),
  expires_at: text("expires_at").notNull(),
  created_at: text("created_at")
    .notNull()
    .$defaultFn(() => new Date().toISOString()),
});

export const paymentsTable = sqliteTable("payments", {
  id: text("id")
    .primaryKey()
    .$defaultFn(() => crypto.randomUUID()),
  order_id: text("order_id").notNull().unique(),
  status: text("status", { enum: ["PENDING", "PAID", "FAILED"] }).notNull(),
  updated_at: text("updated_at")
    .notNull()
    .$defaultFn(() => new Date().toISOString()),
});

export const webhookDlqTable = sqliteTable("webhook_dlq", {
  id: text("id")
    .primaryKey()
    .$defaultFn(() => crypto.randomUUID()),
  event_id: text("event_id").notNull(),
  order_id: text("order_id").notNull(),
  action: text("action").notNull(),
  error_message: text("error_message").notNull(),
  replayed: integer("replayed", { mode: "boolean" }).notNull().default(false),
  created_at: text("created_at")
    .notNull()
    .$defaultFn(() => new Date().toISOString()),
});

export const ordersEtlTable = sqliteTable("orders_etl", {
  order_id: text("order_id").primaryKey(),
  customer_id: text("customer_id").notNull(),
  amount: text("amount").notNull(),
  krw_amount: text("krw_amount").notNull(),
  currency: text("currency", { enum: ["KRW", "USD"] }).notNull(),
  ordered_at: text("ordered_at").notNull(),
});

export const etlRunsTable = sqliteTable("etl_runs", {
  id: text("id")
    .primaryKey()
    .$defaultFn(() => crypto.randomUUID()),
  total_rows: integer("total_rows").notNull(),
  succeeded: integer("succeeded").notNull(),
  skipped: integer("skipped").notNull(),
  failed: integer("failed").notNull(),
  duration_ms: integer("duration_ms").notNull(),
  created_at: text("created_at")
    .notNull()
    .$defaultFn(() => new Date().toISOString()),
});

export const ordersTable = sqliteTable("orders", {
  id: text("id")
    .primaryKey()
    .$defaultFn(() => crypto.randomUUID()),
  customer_id: text("customer_id").notNull(),
  status: text("status", { enum: ["PENDING", "PAID", "SHIPPED", "CANCELLED"] }).notNull(),
  total_amount: text("total_amount").notNull(),
  deleted_at: text("deleted_at"),
  created_at: text("created_at")
    .notNull()
    .$defaultFn(() => new Date().toISOString()),
});

export const a2Schema = {
  accounts: accountsTable,
  transfers: transfersTable,
  idempotency_keys: idempotencyKeysTable,
  payments: paymentsTable,
  webhook_dlq: webhookDlqTable,
  orders_etl: ordersEtlTable,
  etl_runs: etlRunsTable,
  orders: ordersTable,
};

export type A2OrmDb = BunSQLiteDatabase<typeof a2Schema>;

export interface A2Database {
  readonly orm: A2OrmDb;
  runInTransaction<T>(fn: (tx: A2OrmDb) => Promise<T>): Promise<T>;
  seed(tableName: string, rows: Record<string, unknown>[]): void;
  close(): void;
}

export function createA2SqliteDatabase(filename = ":memory:"): A2Database {
  const sqlite = new Database(filename);
  sqlite.exec(`
    CREATE TABLE IF NOT EXISTS accounts (
      id TEXT PRIMARY KEY NOT NULL,
      owner_id TEXT NOT NULL,
      balance TEXT NOT NULL,
      currency TEXT NOT NULL,
      updated_at TEXT NOT NULL
    );
    CREATE TABLE IF NOT EXISTS transfers (
      id TEXT PRIMARY KEY NOT NULL,
      from_account_id TEXT NOT NULL,
      to_account_id TEXT NOT NULL,
      amount TEXT NOT NULL,
      created_at TEXT NOT NULL
    );
    CREATE TABLE IF NOT EXISTS idempotency_keys (
      key TEXT PRIMARY KEY NOT NULL,
      endpoint_id TEXT NOT NULL,
      response_status INTEGER NOT NULL,
      response_body TEXT NOT NULL,
      expires_at TEXT NOT NULL,
      created_at TEXT NOT NULL
    );
    CREATE TABLE IF NOT EXISTS payments (
      id TEXT PRIMARY KEY NOT NULL,
      order_id TEXT NOT NULL UNIQUE,
      status TEXT NOT NULL,
      updated_at TEXT NOT NULL
    );
    CREATE TABLE IF NOT EXISTS webhook_dlq (
      id TEXT PRIMARY KEY NOT NULL,
      event_id TEXT NOT NULL,
      order_id TEXT NOT NULL,
      action TEXT NOT NULL,
      error_message TEXT NOT NULL,
      replayed INTEGER NOT NULL DEFAULT 0,
      created_at TEXT NOT NULL
    );
    CREATE TABLE IF NOT EXISTS orders_etl (
      order_id TEXT PRIMARY KEY NOT NULL,
      customer_id TEXT NOT NULL,
      amount TEXT NOT NULL,
      krw_amount TEXT NOT NULL,
      currency TEXT NOT NULL,
      ordered_at TEXT NOT NULL
    );
    CREATE TABLE IF NOT EXISTS etl_runs (
      id TEXT PRIMARY KEY NOT NULL,
      total_rows INTEGER NOT NULL,
      succeeded INTEGER NOT NULL,
      skipped INTEGER NOT NULL,
      failed INTEGER NOT NULL,
      duration_ms INTEGER NOT NULL,
      created_at TEXT NOT NULL
    );
    CREATE TABLE IF NOT EXISTS orders (
      id TEXT PRIMARY KEY NOT NULL,
      customer_id TEXT NOT NULL,
      status TEXT NOT NULL,
      total_amount TEXT NOT NULL,
      deleted_at TEXT,
      created_at TEXT NOT NULL
    );
  `);

  const orm = drizzle(sqlite, { schema: a2Schema });
  let txQueue: Promise<void> = Promise.resolve();

  async function runInTransaction<T>(fn: (tx: A2OrmDb) => Promise<T>): Promise<T> {
    const prev = txQueue;
    let release: (() => void) | undefined;
    txQueue = new Promise<void>((resolve) => {
      release = resolve;
    });
    await prev;
    sqlite.exec("BEGIN IMMEDIATE;");
    try {
      const res = await fn(orm);
      sqlite.exec("COMMIT;");
      return res;
    } catch (err) {
      sqlite.exec("ROLLBACK;");
      throw err;
    } finally {
      release?.();
    }
  }

  function toBinding(val: unknown): SQLQueryBindings {
    if (val === null || val === undefined) {
      return null;
    }
    if (typeof val === "string" || typeof val === "number" || typeof val === "bigint") {
      return val;
    }
    if (typeof val === "boolean") {
      return val ? 1 : 0;
    }
    return JSON.stringify(val);
  }

  function seed(tableName: string, rows: Record<string, unknown>[]): void {
    for (const row of rows) {
      const prepared: Record<string, unknown> = { ...row };
      if (
        (tableName === "accounts" || tableName === "payments") &&
        prepared.updated_at === undefined
      ) {
        prepared.updated_at = new Date().toISOString();
      }
      if (
        (tableName === "webhook_dlq" || tableName === "orders" || tableName === "etl_runs") &&
        prepared.created_at === undefined
      ) {
        prepared.created_at = new Date().toISOString();
      }
      const cols = Object.keys(prepared);
      const placeholders = cols.map(() => "?").join(", ");
      const values = cols.map((c) => toBinding(prepared[c]));
      sqlite
        .query(`INSERT INTO ${tableName} (${cols.join(", ")}) VALUES (${placeholders})`)
        .run(...values);
    }
  }

  return {
    orm,
    runInTransaction,
    seed,
    close: () => sqlite.close(),
  };
}
