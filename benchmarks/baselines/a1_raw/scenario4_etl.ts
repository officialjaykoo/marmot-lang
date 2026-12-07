import { Database } from "bun:sqlite";
import { createWriteStream } from "node:fs";
import { mkdir } from "node:fs/promises";
import { dirname } from "node:path";
import Decimal from "decimal.js";

const UUID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[1-5][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i;
const DEC_RE = /^-?\d+(\.\d+)?$/;

export async function runA1EtlJob(opts: {
  sourcePath: string;
  dlqPath: string;
  usdKrwRate: string;
}): Promise<{
  total_rows: number;
  succeeded: number;
  skipped: number;
  failed: number;
  duration_ms: number;
  getOrderRow(orderId: string): { amount: string; krw_amount: string } | undefined;
  getLatestRun():
    | { total_rows: number; succeeded: number; skipped: number; failed: number }
    | undefined;
  close(): void;
}> {
  const start = performance.now();
  const sqlite = new Database(":memory:");
  sqlite.exec(`
    CREATE TABLE orders_etl (order_id TEXT PRIMARY KEY, customer_id TEXT NOT NULL, amount TEXT NOT NULL, krw_amount TEXT NOT NULL, currency TEXT NOT NULL, ordered_at TEXT NOT NULL);
    CREATE TABLE etl_runs (id TEXT PRIMARY KEY, total_rows INTEGER NOT NULL, succeeded INTEGER NOT NULL, skipped INTEGER NOT NULL, failed INTEGER NOT NULL, duration_ms INTEGER NOT NULL, created_at TEXT NOT NULL);
  `);

  await mkdir(dirname(opts.dlqPath), { recursive: true });
  const dlq = createWriteStream(opts.dlqPath, { encoding: "utf8" });

  const text = await Bun.file(opts.sourcePath).text();
  const lines = text.split(/\r?\n/).filter((l) => l.length > 0);
  let totalRows = 0;
  let succeeded = 0;
  let skipped = 0;
  let failed = 0;

  const selStmt = sqlite.query("SELECT amount FROM orders_etl WHERE order_id = ?");
  const insStmt = sqlite.query(
    "INSERT INTO orders_etl (order_id, customer_id, amount, krw_amount, currency, ordered_at) VALUES (?, ?, ?, ?, ?, ?)",
  );
  const updStmt = sqlite.query(
    "UPDATE orders_etl SET amount = ?, krw_amount = ?, ordered_at = ? WHERE order_id = ?",
  );

  for (let i = 1; i < lines.length; i += 1) {
    const line = lines[i] ?? "";
    totalRows += 1;
    const cols = line.split(",");
    const [orderId = "", customerId = "", amount = "", currency = "", orderedAt = ""] = cols;
    if (
      !UUID_RE.test(orderId) ||
      !UUID_RE.test(customerId) ||
      !DEC_RE.test(amount) ||
      (currency !== "KRW" && currency !== "USD") ||
      Number.isNaN(Date.parse(orderedAt))
    ) {
      failed += 1;
      dlq.write(`${JSON.stringify({ row_number: i, raw: line, reason: "Invalid row" })}\n`);
      continue;
    }

    const krw =
      currency === "USD"
        ? new Decimal(amount).times(new Decimal(opts.usdKrwRate)).toFixed(2)
        : new Decimal(amount).toFixed(2);
    const existing = selStmt.get(orderId) as { amount: string } | null;
    if (!existing) {
      insStmt.run(orderId, customerId, amount, krw, currency, new Date(orderedAt).toISOString());
      succeeded += 1;
    } else if (new Decimal(amount).gt(new Decimal(existing.amount))) {
      updStmt.run(amount, krw, new Date(orderedAt).toISOString(), orderId);
      succeeded += 1;
    } else {
      skipped += 1;
    }
  }

  await new Promise<void>((resolve) => dlq.end(() => resolve()));
  const durationMs = Math.round(performance.now() - start);
  sqlite
    .query(
      "INSERT INTO etl_runs (id, total_rows, succeeded, skipped, failed, duration_ms, created_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .run(
      crypto.randomUUID(),
      totalRows,
      succeeded,
      skipped,
      failed,
      durationMs,
      new Date().toISOString(),
    );

  return {
    total_rows: totalRows,
    succeeded,
    skipped,
    failed,
    duration_ms: durationMs,
    getOrderRow(orderId: string) {
      const row = sqlite
        .query("SELECT amount, krw_amount FROM orders_etl WHERE order_id = ?")
        .get(orderId) as { amount: string; krw_amount: string } | null;
      return row ?? undefined;
    },
    getLatestRun() {
      const row = sqlite
        .query(
          "SELECT total_rows, succeeded, skipped, failed FROM etl_runs ORDER BY created_at DESC LIMIT 1",
        )
        .get() as { total_rows: number; succeeded: number; skipped: number; failed: number } | null;
      return row ?? undefined;
    },
    close: () => sqlite.close(),
  };
}
