import { describe, expect, test } from "bun:test";
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { buildProject } from "../../src/transpiler/index.ts";
import { verifyProject } from "../../src/verifier/index.ts";

describe("CoinMaster-Class Financial Ledger & Pipeline Capabilities", () => {
  test("verifies, builds, and executes exact 64-bit+ bigint arithmetic (bint.*), multiline quoted CSV streaming, duplicate/conflict isolation, SHA-256 manifest, and PIT bar query", async () => {
    const tmpDir = resolve(process.cwd(), ".mmx-tmp/m7-quant-ledger");
    rmSync(tmpDir, { recursive: true, force: true });
    mkdirSync(tmpDir, { recursive: true });
    cpSync(resolve(process.cwd(), "fixtures/scenario7_quant_ledger"), tmpDir, { recursive: true });

    try {
      const verifyRes = await verifyProject(tmpDir);
      if (!verifyRes.ok) {
        console.error("Verify diagnostics:", verifyRes.diagnostics);
      }
      expect(verifyRes.ok).toBe(true);

      const buildRes = await buildProject(tmpDir);
      expect(buildRes.exitCode).toBe(0);

      // Run declarative contract endpoint tests via mmx test
      const testProc = Bun.spawn(["bun", "run", "src/cli/index.ts", "test", tmpDir], {
        stdout: "pipe",
        stderr: "pipe",
      });
      const testExit = await testProc.exited;
      expect(testExit).toBe(0);

      // Prepare CSV with:
      // 1) > Number.MAX_SAFE_INTEGER integer quantity ("9007199254740993")
      // 2) Multiline quoted note containing embedded newline
      // 3) Exact duplicate execid (skipped)
      // 4) Conflicting duplicate execid (failed -> isolated to DLQ)
      // 5) Malformed empty / float quantity row (failed -> isolated to DLQ, NEVER coerced to 0)
      const csvPath = resolve(tmpDir, "execs.csv");
      const dlqPath = resolve(tmpDir, "rejected_rows.jsonl");
      const manifestPath = resolve(tmpDir, "manifest.json");
      const dbFile = resolve(tmpDir, "ledger.sqlite");

      const csvContent = [
        "execid,account,symbol,side,quantity,price,cost_raw,fee_raw,event_time,note",
        'exec-1,aoa,XBTUSD,BUY,9007199254740993,50000.00,-18014398509,135107,2026-12-07T00:00:00.000Z,"first',
        'multiline note"',
        'exec-2,aoa,XBTUSD,BUY,1000,50000.00,-2000000,1500,2026-12-07T00:01:00.000Z,"normal"',
        // Exact duplicate of exec-2 -> skipped
        'exec-2,aoa,XBTUSD,BUY,1000,50000.00,-2000000,1500,2026-12-07T00:01:00.000Z,"normal"',
        // Conflicting exec-2 (different quantity!) -> DLQ failure
        'exec-2,aoa,XBTUSD,BUY,9999,50000.00,-2000000,1500,2026-12-07T00:01:00.000Z,"conflict"',
        // Float / empty quantity -> Zod rejects cleanly (never coerced to 0)
        'exec-bad-1,aoa,XBTUSD,BUY,,50000.00,0,0,2026-12-07T00:02:00.000Z,"empty"',
        'exec-bad-2,aoa,XBTUSD,BUY,12.5,50000.00,0,0,2026-12-07T00:02:00.000Z,"float"',
      ].join("\n");
      writeFileSync(csvPath, `${csvContent}\n`, "utf8");

      // Execute via new CLI command `mmx run ingest_executions` persisting to SQLite file
      const runProc = Bun.spawn(
        [
          "bun",
          "run",
          "src/cli/index.ts",
          "run",
          "ingest_executions",
          tmpDir,
          "--source",
          csvPath,
          "--dlq",
          dlqPath,
          "--manifest",
          manifestPath,
          "--db",
          `sqlite://${dbFile}`,
          "--no-build",
        ],
        {
          env: {
            ...process.env,
            DATABASE_URL: `sqlite://${dbFile}`,
            AUTH_SECRET: "mmx-dev-secret",
          },
          stdout: "pipe",
          stderr: "pipe",
        },
      );
      const runExit = await runProc.exited;
      const runOut = await new Response(runProc.stdout).text();
      if (runExit !== 0) {
        console.error("mmx run err:", await new Response(runProc.stderr).text());
      }
      expect(runExit).toBe(0);
      expect(existsSync(manifestPath)).toBe(true);

      const manifest = JSON.parse(readFileSync(manifestPath, "utf8")) as {
        job_id: string;
        input_sha256: string;
        total_rows: number;
        succeeded: number;
        skipped: number;
        failed: number;
      };
      expect(manifest.job_id).toBe("ingest_executions");
      expect(manifest.input_sha256).toMatch(/^[a-f0-9]{64}$/);
      expect(manifest.total_rows).toBe(6);
      expect(manifest.succeeded).toBe(2);
      expect(manifest.skipped).toBe(1);
      expect(manifest.failed).toBe(3);

      const summaryOut = JSON.parse(runOut) as { input_sha256: string };
      expect(summaryOut.input_sha256).toBe(manifest.input_sha256);

      const dlqLines = readFileSync(dlqPath, "utf8").trim().split(/\r?\n/);
      expect(dlqLines).toHaveLength(3);

      // Query persisted app: check exact > MAX_SAFE_INTEGER sum ("9007199254740993" + "1000" = "9007199254741993")
      // AND verify bigint range filtering ("min_qty=9007199254740000" must NOT compare lexicographically!)
      const appMod = (await import(pathToFileURL(resolve(tmpDir, "generated/app.ts")).href)) as {
        createApp: (opts: { db: unknown; env: Record<string, unknown> }) => {
          app: { request: (p: string, init?: RequestInit) => Promise<Response> };
        };
      };
      const clientMod = (await import(
        pathToFileURL(resolve(tmpDir, "generated/db/client.ts")).href
      )) as {
        createSqliteDatabase: (f?: string) => {
          seed: (t: string, r: Record<string, unknown>[]) => void;
          close: () => void;
        };
      };
      const envMod = (await import(pathToFileURL(resolve(tmpDir, "generated/env.ts")).href)) as {
        loadEnv: (src: Record<string, string>) => Record<string, unknown>;
      };
      const authMod = (await import(
        pathToFileURL(resolve(tmpDir, "generated/middleware/auth.ts")).href
      )) as {
        createAuthToken: (c: { sub: string; role: string }, s?: string) => Promise<string>;
      };

      const db = clientMod.createSqliteDatabase(dbFile);
      db.seed("market_bars_1m", [
        {
          id: "11111111-1111-4111-8111-111111111111",
          symbol: "XBTUSD",
          minute_start: "2026-12-07T00:00:00.000Z",
          minute_end: "2026-12-07T00:01:00.000Z",
          available_at: "2026-12-07T00:01:01.000Z",
          open: "50000.00",
          high: "50100.00",
          low: "49950.00",
          close: "50050.00",
          volume_qty: "9007199254740993",
        },
        {
          id: "22222222-2222-4222-8222-222222222222",
          symbol: "XBTUSD",
          minute_start: "2026-12-07T00:01:00.000Z",
          minute_end: "2026-12-07T00:02:00.000Z",
          available_at: "2026-12-07T00:02:01.000Z",
          open: "50050.00",
          high: "50200.00",
          low: "50000.00",
          close: "50150.00",
          volume_qty: "500",
        },
      ]);

      try {
        const env = envMod.loadEnv({
          DATABASE_URL: `sqlite://${dbFile}`,
          AUTH_SECRET: "mmx-dev-secret",
        });
        const { app } = appMod.createApp({ db, env });
        const token = await authMod.createAuthToken({ sub: "aoa", role: "user" }, "mmx-dev-secret");

        // PIT bar query at forecast_time=00:01:30 must include ONLY bar 1 (available_at=00:01:01), NOT bar 2 (available_at=00:02:01)!
        const pitRes = await app.request(
          "/v1/ledger/bars?symbol=XBTUSD&forecast_time=2026-12-07T00:01:30.000Z&min_volume=9007199254740000",
          { headers: { Authorization: `Bearer ${token}` } },
        );
        expect(pitRes.status).toBe(200);
        const pitBody = (await pitRes.json()) as {
          items: { id: string; volume_qty: string }[];
        };
        expect(pitBody.items).toHaveLength(1);
        expect(pitBody.items[0]?.id).toBe("11111111-1111-4111-8111-111111111111");
        expect(pitBody.items[0]?.volume_qty).toBe("9007199254740993");

        // Record new execution on exact 64-bit+ quantity via API endpoint (returns string bigint safely!)
        const postRes = await app.request("/v1/ledger/executions", {
          method: "POST",
          headers: { "Content-Type": "application/json", Authorization: `Bearer ${token}` },
          body: JSON.stringify({
            execid: "exec-3",
            symbol: "XBTUSD",
            side: "BUY",
            quantity: "9007199254740995",
            price: "50200.00",
          }),
        });
        expect(postRes.status).toBe(201);
        const postBody = (await postRes.json()) as {
          q_before: string;
          q_after: string;
        };
        // Previous cumulative from CSV (9007199254740993 + 1000 = 9007199254741993) + 9007199254740995 = 18014398509482988
        expect(postBody.q_before).toBe("9007199254741993");
        expect(postBody.q_after).toBe("18014398509482988");
      } finally {
        db.close();
      }
    } finally {
      try {
        rmSync(tmpDir, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
      } catch {
        // Ignore transient Windows handle release timing on .mmx-tmp cleanup
      }
    }
  }, 30000);

  test("executes db_cursor job cleanly across existing database table rows", async () => {
    const tmpDir = resolve(process.cwd(), ".mmx-tmp/m7-db-cursor");
    rmSync(tmpDir, { recursive: true, force: true });
    mkdirSync(resolve(tmpDir, "ir/models"), { recursive: true });
    mkdirSync(resolve(tmpDir, "ir/jobs"), { recursive: true });

    try {
      writeFileSync(
        resolve(tmpDir, "ir/models/m.mmx.json"),
        JSON.stringify({
          schema_version: "0.1",
          kind: "model",
          domain: "cursor_dom",
          env: [{ name: "DATABASE_URL", type: "string", required: true }],
          capabilities: [{ id: "main_db", type: "postgres", url: { $env: "DATABASE_URL" } }],
          tables: [
            {
              id: "raw_events",
              columns: {
                id: { type: "uuid", pk: true },
                val: { type: "bigint", nullable: false },
              },
            },
            {
              id: "processed_events",
              columns: {
                id: { type: "uuid", pk: true },
                doubled: { type: "bigint", nullable: false },
              },
            },
          ],
        }),
      );
      writeFileSync(
        resolve(tmpDir, "ir/jobs/copy_events.mmx.json"),
        JSON.stringify({
          schema_version: "0.1",
          kind: "job",
          id: "copy_events",
          uses: ["ir/models/m.mmx.json"],
          trigger: "cli_batch",
          source: {
            type: "db_cursor",
            table: "raw_events",
            batch_size: 2,
            schema: {
              id: { type: "uuid" },
              val: { type: "bigint" },
            },
          },
          concurrency: 2,
          retry: { max_attempts: 1, backoff: "exponential", base_ms: 10 },
          dlq: { file_path: "dlq.jsonl" },
          steps: [
            {
              id: "ins",
              op: "db_insert",
              capability: "main_db",
              table: "processed_events",
              values: {
                id: "input.id",
                doubled: "bint.mul(input.val, '2')",
              },
            },
          ],
        }),
      );

      expect((await verifyProject(tmpDir)).ok).toBe(true);
      expect((await buildProject(tmpDir)).exitCode).toBe(0);

      const clientMod = (await import(
        pathToFileURL(resolve(tmpDir, "generated/db/client.ts")).href
      )) as {
        createSqliteDatabase: (f?: string) => {
          seed: (t: string, r: Record<string, unknown>[]) => void;
          close: () => void;
        };
      };
      const jobMod = (await import(
        pathToFileURL(resolve(tmpDir, "generated/jobs/copy_events.ts")).href
      )) as {
        run_copy_events: (opts: {
          db: unknown;
          dlqPath: string;
          env: Record<string, string>;
        }) => Promise<{ total_rows: number; succeeded: number; failed: number }>;
      };

      const db = clientMod.createSqliteDatabase(":memory:");
      db.seed("raw_events", [
        { id: "11111111-1111-4111-8111-111111111111", val: "9007199254740993" },
        { id: "22222222-2222-4222-8222-222222222222", val: "10" },
        { id: "33333333-3333-4333-8333-333333333333", val: "-5" },
      ]);

      try {
        const res = await jobMod.run_copy_events({
          db,
          dlqPath: resolve(tmpDir, "dlq.jsonl"),
          env: { DATABASE_URL: "sqlite://:memory:", AUTH_SECRET: "mmx-test" },
        });
        expect(res.total_rows).toBe(3);
        expect(res.succeeded).toBe(3);
        expect(res.failed).toBe(0);
      } finally {
        db.close();
      }
    } finally {
      try {
        rmSync(tmpDir, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
      } catch {
        // Ignore transient Windows handle release timing on .mmx-tmp cleanup
      }
    }
  }, 25000);
});
