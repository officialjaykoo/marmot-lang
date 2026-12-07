import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { buildMmxJsonSchema } from "../../scripts/export-schema.ts";
import { MmxDocumentSchema } from "../../src/ir/schema.ts";

function loadJson(relPath: string): unknown {
  const fullPath = resolve(process.cwd(), relPath);
  return JSON.parse(readFileSync(fullPath, "utf8")) as unknown;
}

describe("MMX-IR v0.1 Zod Schema", () => {
  test("accepts scenario 1 fixtures (banking model + transfer_funds endpoint)", () => {
    const model = loadJson("fixtures/scenario1_transfer/ir/models/banking.mmx.json");
    const endpoint = loadJson("fixtures/scenario1_transfer/ir/endpoints/transfer_funds.mmx.json");

    const parsedModel = MmxDocumentSchema.safeParse(model);
    expect(parsedModel.success).toBe(true);

    const parsedEndpoint = MmxDocumentSchema.safeParse(endpoint);
    expect(parsedEndpoint.success).toBe(true);
  });

  test("accepts scenario 3 fixtures (dashboard model + get_user_dashboard endpoint)", () => {
    const model = loadJson("fixtures/scenario3_dashboard/ir/models/dashboard.mmx.json");
    const endpoint = loadJson(
      "fixtures/scenario3_dashboard/ir/endpoints/get_user_dashboard.mmx.json",
    );

    expect(MmxDocumentSchema.safeParse(model).success).toBe(true);
    expect(MmxDocumentSchema.safeParse(endpoint).success).toBe(true);
  });

  test("accepts valid job document", () => {
    const job = {
      schema_version: "0.1",
      kind: "job",
      id: "import_orders_etl",
      uses: ["ir/models/orders.mmx.json"],
      trigger: "cli_batch",
      source: {
        type: "csv_stream",
        schema: {
          order_id: { type: "uuid" },
          amount: { type: "decimal", precision: 18, scale: 2 },
        },
      },
      concurrency: 10,
      retry: { max_attempts: 3, backoff: "exponential", base_ms: 200 },
      dlq: { file_path: "error_rows.jsonl" },
      steps: [
        {
          id: "upsert_order",
          op: "db_insert",
          capability: "main_db",
          table: "orders",
          values: { id: "input.order_id", amount: "input.amount" },
          on_conflict: "do_nothing",
        },
      ],
    };

    const parsed = MmxDocumentSchema.safeParse(job);
    expect(parsed.success).toBe(true);
  });

  test("rejects wrong schema_version", () => {
    const bad = {
      schema_version: "0.2",
      kind: "model",
      domain: "banking",
    };
    expect(MmxDocumentSchema.safeParse(bad).success).toBe(false);
  });

  test("rejects invalid node id pattern", () => {
    const bad = {
      schema_version: "0.1",
      kind: "model",
      domain: "BadDomain",
    };
    expect(MmxDocumentSchema.safeParse(bad).success).toBe(false);
  });

  test("rejects nested transaction or parallel containers (non-recursive invariant)", () => {
    const nestedTx = {
      schema_version: "0.1",
      kind: "endpoint",
      id: "bad_nested",
      route: { method: "POST", path: "/bad" },
      output: { "200": { ok: { type: "boolean" } } },
      steps: [
        {
          id: "outer_tx",
          op: "transaction",
          capability: "main_db",
          steps: [
            {
              id: "inner_tx",
              op: "transaction",
              capability: "main_db",
              steps: [],
            },
          ],
        },
      ],
    };
    expect(MmxDocumentSchema.safeParse(nestedTx).success).toBe(false);
  });

  test("rejects plaintext secret url in capability (requires $env object)", () => {
    const badModel = {
      schema_version: "0.1",
      kind: "model",
      domain: "banking",
      capabilities: [
        {
          id: "main_db",
          type: "postgres",
          url: "postgres://user:password@localhost:5432/db",
        },
      ],
    };
    expect(MmxDocumentSchema.safeParse(badModel).success).toBe(false);
  });

  test("exported schemas/mmx-ir-v0.1.schema.json stays synced with Zod SSOT", () => {
    const exported = loadJson("schemas/mmx-ir-v0.1.schema.json");
    expect(exported).toEqual(buildMmxJsonSchema());
  });
});
