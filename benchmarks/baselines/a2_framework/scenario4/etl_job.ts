import { createReadStream, createWriteStream } from "node:fs";
import { mkdir } from "node:fs/promises";
import { dirname } from "node:path";
import { createInterface } from "node:readline";
import Decimal from "decimal.js";
import { eq } from "drizzle-orm";
import { z } from "zod";
import { type A2Database, a2Schema, createA2SqliteDatabase } from "../shared/db.ts";
import { runWithConcurrencyLimit } from "../shared/http.ts";

const etlRowSchema = z.object({
  order_id: z.string().uuid(),
  customer_id: z.string().uuid(),
  amount: z.string().regex(/^-?\d+(\.\d+)?$/),
  currency: z.enum(["KRW", "USD"]),
  ordered_at: z.string().refine((v) => !Number.isNaN(Date.parse(v)), "Invalid timestamp"),
});

function parseCsvLine(line: string): string[] {
  const fields: string[] = [];
  let current = "";
  let inQuotes = false;
  for (let i = 0; i < line.length; i += 1) {
    const ch = line[i];
    if (ch === '"') {
      if (inQuotes && line[i + 1] === '"') {
        current += '"';
        i += 1;
      } else {
        inQuotes = !inQuotes;
      }
    } else if (ch === "," && !inQuotes) {
      fields.push(current.trim());
      current = "";
    } else if (ch !== undefined) {
      current += ch;
    }
  }
  fields.push(current.trim());
  return fields;
}

export async function runA2Scenario4EtlJob(opts: {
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
    if (rowIndex === 0) {
      headers = parseCsvLine(rawLine);
      rowIndex += 1;
      continue;
    }
    const cols = parseCsvLine(rawLine);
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

  async function processOne(item: {
    rowNumber: number;
    rawLine: string;
    record: Record<string, string>;
  }): Promise<void> {
    totalRows += 1;
    const parsed = etlRowSchema.safeParse(item.record);
    if (!parsed.success) {
      failed += 1;
      dlqStream.write(
        `${JSON.stringify({ row_number: item.rowNumber, raw: item.rawLine, reason: parsed.error.issues })}\n`,
      );
      return;
    }

    const row = parsed.data;
    const krwAmount =
      row.currency === "USD"
        ? new Decimal(row.amount).times(rateDec).toFixed(2)
        : new Decimal(row.amount).toFixed(2);
    const orderedAtIso = new Date(row.ordered_at).toISOString();

    for (let attempt = 1; attempt <= 3; attempt += 1) {
      try {
        const outcome = await database.runInTransaction(async (tx) => {
          const found = await tx
            .select()
            .from(a2Schema.orders_etl)
            .where(eq(a2Schema.orders_etl.order_id, row.order_id));
          const existing = found[0];
          if (!existing) {
            await tx.insert(a2Schema.orders_etl).values({
              order_id: row.order_id,
              customer_id: row.customer_id,
              amount: row.amount,
              krw_amount: krwAmount,
              currency: row.currency,
              ordered_at: orderedAtIso,
            });
            return "succeeded" as const;
          }
          if (new Decimal(row.amount).gt(new Decimal(existing.amount))) {
            await tx
              .update(a2Schema.orders_etl)
              .set({
                amount: row.amount,
                krw_amount: krwAmount,
                ordered_at: orderedAtIso,
              })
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
      } catch (err) {
        if (attempt >= 3) {
          failed += 1;
          dlqStream.write(
            `${JSON.stringify({
              row_number: item.rowNumber,
              raw: item.rawLine,
              reason: err instanceof Error ? err.message : String(err),
            })}\n`,
          );
          return;
        }
        await new Promise((resolve) => setTimeout(resolve, 20 * 2 ** (attempt - 1)));
      }
    }
  }

  await runWithConcurrencyLimit(
    4,
    pendingRows.map((item) => () => processOne(item)),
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
