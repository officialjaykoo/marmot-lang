import { describe, expect, test } from "bun:test";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { verifyProject } from "../../src/verifier/index.ts";

function makeTempProject(files: Record<string, unknown | string>): string {
  const dir = mkdtempSync(join(tmpdir(), "mmx-verify-"));
  for (const [relPath, content] of Object.entries(files)) {
    const absPath = join(dir, relPath);
    mkdirSync(join(absPath, ".."), { recursive: true });
    writeFileSync(
      absPath,
      typeof content === "string" ? content : JSON.stringify(content, null, 2),
      "utf8",
    );
  }
  return dir;
}

const VALID_BANKING_MODEL = {
  schema_version: "0.1",
  kind: "model",
  domain: "banking",
  env: [{ name: "DATABASE_URL", type: "string", required: true }],
  capabilities: [{ id: "main_db", type: "postgres", url: { $env: "DATABASE_URL" } }],
  errors: [
    { code: "ACCOUNT_NOT_FOUND", http_status: 404, message: "Account not found" },
    { code: "INSUFFICIENT_FUNDS", http_status: 409, message: "Insufficient funds" },
    { code: "BAD_INPUT", http_status: 400, message: "Bad input" },
  ],
  tables: [
    {
      id: "accounts",
      columns: {
        id: { type: "uuid", pk: true },
        balance: { type: "decimal", precision: 18, scale: 2, nullable: false },
        retries: { type: "int", nullable: false },
      },
    },
  ],
};

describe("L3 Static Semantic Verifier (mmx verify)", () => {
  test("passes scenario1_transfer fixture (exit 0 equivalent, ok: true, MMX-E014 WARN only)", async () => {
    const report = await verifyProject("fixtures/scenario1_transfer");
    expect(report.ok).toBe(true);
    const errors = report.diagnostics.filter((d) => d.severity === "ERROR");
    expect(errors).toHaveLength(0);
    const warns = report.diagnostics.filter((d) => d.code === "MMX-E014");
    expect(warns.length).toBeGreaterThanOrEqual(1);
  });

  test("passes scenario3_dashboard fixture with zero diagnostics", async () => {
    const report = await verifyProject("fixtures/scenario3_dashboard");
    expect(report.ok).toBe(true);
    expect(report.diagnostics).toHaveLength(0);
  });

  test("MMX-E001: detects schema_version mismatch and invalid op", async () => {
    const dir = makeTempProject({
      "ir/models/m.mmx.json": {
        schema_version: "0.9",
        kind: "model",
        domain: "test_dom",
      },
    });
    try {
      const report = await verifyProject(dir);
      expect(report.ok).toBe(false);
      expect(report.diagnostics.some((d) => d.code === "MMX-E001")).toBe(true);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test("MMX-E002: detects duplicate node id in same file and invalid id naming", async () => {
    const dir = makeTempProject({
      "ir/models/banking.mmx.json": VALID_BANKING_MODEL,
      "ir/endpoints/ep.mmx.json": {
        schema_version: "0.1",
        kind: "endpoint",
        id: "ep_dup",
        uses: ["ir/models/banking.mmx.json"],
        route: { method: "GET", path: "/ep" },
        input: { query: { id: { type: "uuid" } } },
        output: { "200": { id: { type: "uuid" } } },
        steps: [
          {
            id: "step1",
            op: "db_get",
            capability: "main_db",
            table: "accounts",
            where: { id: "input.query.id" },
          },
          {
            id: "step1",
            op: "return",
            status: 200,
            body: { id: "steps.step1.id" },
          },
        ],
      },
    });
    try {
      const report = await verifyProject(dir);
      expect(report.ok).toBe(false);
      expect(report.diagnostics.some((d) => d.code === "MMX-E002")).toBe(true);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test("MMX-E003: detects undefined error code, table, column, and capability", async () => {
    const dir = makeTempProject({
      "ir/models/banking.mmx.json": VALID_BANKING_MODEL,
      "ir/endpoints/ep.mmx.json": {
        schema_version: "0.1",
        kind: "endpoint",
        id: "ep_undef",
        uses: ["ir/models/banking.mmx.json"],
        route: { method: "POST", path: "/ep" },
        input: { body: { id: { type: "uuid" } } },
        output: { "200": { ok: { type: "boolean" } } },
        steps: [
          {
            id: "check_low",
            op: "guard",
            condition: "input.body.id !== ''",
            error: "LOW_BALANCE",
          },
          {
            id: "get_missing",
            op: "db_get",
            capability: "missing_db",
            table: "missing_tbl",
            where: { id: "input.body.id" },
          },
          {
            id: "done",
            op: "return",
            status: 200,
            body: { ok: "true" },
          },
        ],
      },
    });
    try {
      const report = await verifyProject(dir);
      expect(report.ok).toBe(false);
      const e003 = report.diagnostics.filter((d) => d.code === "MMX-E003");
      expect(e003.length).toBeGreaterThanOrEqual(2);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test("MMX-E004: detects step dataflow type mismatch and unknown steps.<id> reference", async () => {
    const dir = makeTempProject({
      "ir/models/banking.mmx.json": VALID_BANKING_MODEL,
      "ir/endpoints/ep.mmx.json": {
        schema_version: "0.1",
        kind: "endpoint",
        id: "ep_flow",
        uses: ["ir/models/banking.mmx.json"],
        route: { method: "POST", path: "/ep" },
        input: { body: { id: { type: "uuid" }, label: { type: "string" } } },
        output: { "200": { balance: { type: "decimal", precision: 18, scale: 2 } } },
        steps: [
          {
            id: "bad_update",
            op: "db_update",
            capability: "main_db",
            table: "accounts",
            where: { id: "input.body.id" },
            set: { balance: "input.body.label" },
          },
          {
            id: "done",
            op: "return",
            status: 200,
            body: { balance: "steps.nonexistent.balance" },
          },
        ],
      },
    });
    try {
      const report = await verifyProject(dir);
      expect(report.ok).toBe(false);
      const e004 = report.diagnostics.filter((d) => d.code === "MMX-E004");
      expect(e004.length).toBeGreaterThanOrEqual(2);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test("MMX-E005: detects plaintext secret literals in capability url or api_key", async () => {
    const dir = makeTempProject({
      "ir/models/banking.mmx.json": {
        schema_version: "0.1",
        kind: "model",
        domain: "banking",
        capabilities: [
          {
            id: "main_db",
            type: "postgres",
            url: "postgres://admin:supersecret@db.internal:5432/prod",
          },
        ],
      },
    });
    try {
      const report = await verifyProject(dir);
      expect(report.ok).toBe(false);
      expect(report.diagnostics.some((d) => d.code === "MMX-E005")).toBe(true);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test("MMX-E006: detects undeclared $env variable reference", async () => {
    const dir = makeTempProject({
      "ir/models/banking.mmx.json": {
        schema_version: "0.1",
        kind: "model",
        domain: "banking",
        env: [],
        capabilities: [{ id: "main_db", type: "postgres", url: { $env: "UNDECLARED_DB_URL" } }],
      },
    });
    try {
      const report = await verifyProject(dir);
      expect(report.ok).toBe(false);
      expect(report.diagnostics.some((d) => d.code === "MMX-E006")).toBe(true);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test("MMX-E007: detects forbidden Expr syntax (;, =, await, fetch, process, eval)", async () => {
    const dir = makeTempProject({
      "ir/models/banking.mmx.json": VALID_BANKING_MODEL,
      "ir/endpoints/ep.mmx.json": {
        schema_version: "0.1",
        kind: "endpoint",
        id: "ep_expr",
        uses: ["ir/models/banking.mmx.json"],
        route: { method: "POST", path: "/ep" },
        input: { body: { id: { type: "uuid" } } },
        output: { "200": { ok: { type: "boolean" } } },
        steps: [
          {
            id: "bad_guard",
            op: "guard",
            condition: "process.exit(1); true",
            error: "BAD_INPUT",
          },
          {
            id: "done",
            op: "return",
            status: 200,
            body: { ok: "true" },
          },
        ],
      },
    });
    try {
      const report = await verifyProject(dir);
      expect(report.ok).toBe(false);
      expect(report.diagnostics.some((d) => d.code === "MMX-E007")).toBe(true);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test("MMX-E008: detects nested transaction or parallel containers", async () => {
    const dir = makeTempProject({
      "ir/models/banking.mmx.json": VALID_BANKING_MODEL,
      "ir/endpoints/ep.mmx.json": {
        schema_version: "0.1",
        kind: "endpoint",
        id: "ep_nested",
        uses: ["ir/models/banking.mmx.json"],
        route: { method: "POST", path: "/ep" },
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
          {
            id: "done",
            op: "return",
            status: 200,
            body: { ok: "true" },
          },
        ],
      },
    });
    try {
      const report = await verifyProject(dir);
      expect(report.ok).toBe(false);
      expect(report.diagnostics.some((d) => d.code === "MMX-E008")).toBe(true);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test("MMX-E009: detects http_call placed inside transaction block", async () => {
    const dir = makeTempProject({
      "ir/models/banking.mmx.json": {
        ...VALID_BANKING_MODEL,
        env: [
          { name: "DATABASE_URL", type: "string", required: true },
          { name: "EXT_URL", type: "string", required: true },
        ],
        capabilities: [
          { id: "main_db", type: "postgres", url: { $env: "DATABASE_URL" } },
          { id: "ext_api", type: "http", url: { $env: "EXT_URL" } },
        ],
      },
      "ir/endpoints/ep.mmx.json": {
        schema_version: "0.1",
        kind: "endpoint",
        id: "ep_tx_http",
        uses: ["ir/models/banking.mmx.json"],
        route: { method: "POST", path: "/ep" },
        output: { "200": { ok: { type: "boolean" } } },
        steps: [
          {
            id: "tx_block",
            op: "transaction",
            capability: "main_db",
            steps: [
              {
                id: "bad_http",
                op: "http_call",
                capability: "ext_api",
                method: "GET",
                path: "/ping",
                timeout_ms: 500,
                response_schema: { ok: { type: "boolean" } },
              },
            ],
          },
          {
            id: "done",
            op: "return",
            status: 200,
            body: { ok: "true" },
          },
        ],
      },
    });
    try {
      const report = await verifyProject(dir);
      expect(report.ok).toBe(false);
      expect(report.diagnostics.some((d) => d.code === "MMX-E009")).toBe(true);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test("MMX-E010: detects for_update lock used outside transaction", async () => {
    const dir = makeTempProject({
      "ir/models/banking.mmx.json": VALID_BANKING_MODEL,
      "ir/endpoints/ep.mmx.json": {
        schema_version: "0.1",
        kind: "endpoint",
        id: "ep_lock_out",
        uses: ["ir/models/banking.mmx.json"],
        route: { method: "GET", path: "/ep" },
        input: { query: { id: { type: "uuid" } } },
        output: { "200": { id: { type: "uuid" } } },
        steps: [
          {
            id: "bad_lock",
            op: "db_get",
            capability: "main_db",
            table: "accounts",
            where: { id: "input.query.id" },
            lock: "for_update",
          },
          {
            id: "done",
            op: "return",
            status: 200,
            body: { id: "steps.bad_lock.id" },
          },
        ],
      },
    });
    try {
      const report = await verifyProject(dir);
      expect(report.ok).toBe(false);
      expect(report.diagnostics.some((d) => d.code === "MMX-E010")).toBe(true);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test("MMX-E011: detects floating-point arithmetic directly on decimal fields", async () => {
    const dir = makeTempProject({
      "ir/models/banking.mmx.json": VALID_BANKING_MODEL,
      "ir/endpoints/ep.mmx.json": {
        schema_version: "0.1",
        kind: "endpoint",
        id: "ep_float",
        uses: ["ir/models/banking.mmx.json"],
        route: { method: "POST", path: "/ep" },
        input: {
          body: {
            id: { type: "uuid" },
            amount: { type: "decimal", precision: 18, scale: 2 },
          },
        },
        output: { "200": { balance: { type: "decimal", precision: 18, scale: 2 } } },
        steps: [
          {
            id: "get_acc",
            op: "db_get",
            capability: "main_db",
            table: "accounts",
            where: { id: "input.body.id" },
          },
          {
            id: "bad_math",
            op: "db_update",
            capability: "main_db",
            table: "accounts",
            where: { id: "input.body.id" },
            set: { balance: "steps.get_acc.balance - input.body.amount + 0.1" },
          },
          {
            id: "done",
            op: "return",
            status: 200,
            body: { balance: "steps.bad_math.balance" },
          },
        ],
      },
    });
    try {
      const report = await verifyProject(dir);
      expect(report.ok).toBe(false);
      expect(report.diagnostics.some((d) => d.code === "MMX-E011")).toBe(true);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test("MMX-E012: detects missing custom/ escape hatch module or exported function", async () => {
    const dir = makeTempProject({
      "ir/models/banking.mmx.json": VALID_BANKING_MODEL,
      "custom/fee_calc.ts": "export function otherHelper() { return '0.00'; }\n",
      "ir/endpoints/ep.mmx.json": {
        schema_version: "0.1",
        kind: "endpoint",
        id: "ep_custom",
        uses: ["ir/models/banking.mmx.json"],
        route: { method: "POST", path: "/ep" },
        input: { body: { amount: { type: "decimal", precision: 18, scale: 2 } } },
        output: { "200": { fee: { type: "decimal", precision: 18, scale: 2 } } },
        steps: [
          {
            id: "calc_fee",
            op: "custom_call",
            module: "fee_calc",
            fn: "calculateTransferFee",
            args: { amount: "input.body.amount" },
            returns: "decimal",
          },
          {
            id: "done",
            op: "return",
            status: 200,
            body: { fee: "steps.calc_fee" },
          },
        ],
      },
    });
    try {
      const report = await verifyProject(dir);
      expect(report.ok).toBe(false);
      expect(report.diagnostics.some((d) => d.code === "MMX-E012")).toBe(true);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test("MMX-E013: detects circular uses dependencies", async () => {
    const dir = makeTempProject({
      "ir/models/a.mmx.json": {
        schema_version: "0.1",
        kind: "model",
        domain: "alpha",
        uses: ["ir/models/b.mmx.json"],
      },
      "ir/models/b.mmx.json": {
        schema_version: "0.1",
        kind: "model",
        domain: "beta",
        uses: ["ir/models/a.mmx.json"],
      },
    });
    try {
      const report = await verifyProject(dir);
      expect(report.ok).toBe(false);
      expect(report.diagnostics.some((d) => d.code === "MMX-E013")).toBe(true);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test("MMX-E014: emits WARN when multiple for_update locks target same table", async () => {
    const dir = makeTempProject({
      "ir/models/banking.mmx.json": VALID_BANKING_MODEL,
      "ir/endpoints/ep.mmx.json": {
        schema_version: "0.1",
        kind: "endpoint",
        id: "ep_deadlock_warn",
        uses: ["ir/models/banking.mmx.json"],
        route: { method: "POST", path: "/ep" },
        input: { body: { from_id: { type: "uuid" }, to_id: { type: "uuid" } } },
        output: { "200": { ok: { type: "boolean" } } },
        steps: [
          {
            id: "tx_lock",
            op: "transaction",
            capability: "main_db",
            steps: [
              {
                id: "lock_a",
                op: "db_get",
                capability: "main_db",
                table: "accounts",
                where: { id: "input.body.from_id" },
                lock: "for_update",
              },
              {
                id: "lock_b",
                op: "db_get",
                capability: "main_db",
                table: "accounts",
                where: { id: "input.body.to_id" },
                lock: "for_update",
              },
            ],
          },
          { id: "done", op: "return", status: 200, body: { ok: "true" } },
        ],
      },
    });
    try {
      const report = await verifyProject(dir);
      expect(report.ok).toBe(true);
      const warn = report.diagnostics.find((d) => d.code === "MMX-E014");
      expect(warn).toBeDefined();
      expect(warn?.severity).toBe("WARN");
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test("MMX-E015: detects endpoint whose last step is not return", async () => {
    const dir = makeTempProject({
      "ir/models/banking.mmx.json": VALID_BANKING_MODEL,
      "ir/endpoints/ep.mmx.json": {
        schema_version: "0.1",
        kind: "endpoint",
        id: "ep_no_ret",
        uses: ["ir/models/banking.mmx.json"],
        route: { method: "GET", path: "/ep" },
        input: { query: { id: { type: "uuid" } } },
        output: { "200": { id: { type: "uuid" } } },
        steps: [
          {
            id: "only_get",
            op: "db_get",
            capability: "main_db",
            table: "accounts",
            where: { id: "input.query.id" },
          },
        ],
      },
    });
    try {
      const report = await verifyProject(dir);
      expect(report.ok).toBe(false);
      expect(report.diagnostics.some((d) => d.code === "MMX-E015")).toBe(true);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test("CLI mmx verify returns exit 0 on valid fixture and exit 2 on invalid IR", async () => {
    const okProc = Bun.spawn(
      [
        "bun",
        "run",
        "src/cli/index.ts",
        "verify",
        "fixtures/scenario1_transfer",
        "--format",
        "json",
      ],
      { stdout: "pipe", stderr: "pipe" },
    );
    const okExit = await okProc.exited;
    const okOut = await new Response(okProc.stdout).text();
    expect(okExit).toBe(0);
    const okParsed = JSON.parse(okOut) as { ok: boolean };
    expect(okParsed.ok).toBe(true);

    const dir = makeTempProject({
      "ir/models/banking.mmx.json": VALID_BANKING_MODEL,
      "ir/endpoints/ep.mmx.json": {
        schema_version: "0.1",
        kind: "endpoint",
        id: "ep_fail",
        uses: ["ir/models/banking.mmx.json"],
        route: { method: "GET", path: "/ep" },
        output: { "200": { ok: { type: "boolean" } } },
        steps: [{ id: "check_guard", op: "guard", condition: "true", error: "MISSING_ERR" }],
      },
    });
    try {
      const failProc = Bun.spawn(
        ["bun", "run", "src/cli/index.ts", "verify", dir, "--format", "json"],
        { stdout: "pipe", stderr: "pipe" },
      );
      const failExit = await failProc.exited;
      const failOut = await new Response(failProc.stdout).text();
      expect(failExit).toBe(2);
      const failParsed = JSON.parse(failOut) as {
        ok: boolean;
        diagnostics: { code: string }[];
      };
      expect(failParsed.ok).toBe(false);
      expect(failParsed.diagnostics.some((d) => d.code === "MMX-E003")).toBe(true);
      expect(failParsed.diagnostics.some((d) => d.code === "MMX-E015")).toBe(true);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test("dependency impact analysis resolves endpoints impacted by changed model", async () => {
    const report = await verifyProject("fixtures/scenario1_transfer", {
      changedFiles: ["ir/models/banking.mmx.json"],
    });
    expect(report.impacted_endpoints).toContain("transfer_funds");
  });
});
