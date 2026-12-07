import { describe, expect, test } from "bun:test";
import { cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { buildProject } from "../../src/transpiler/index.ts";
import { verifyProject } from "../../src/verifier/index.ts";

describe("k_flower_card-Class Game Engine, Search & Evaluation Capabilities", () => {
  test("supports nested typed custom_call JSON returns, CAS optimistic lock (409 VERSION_CONFLICT), array columns, and public/ WASM serving", async () => {
    const tmpDir = resolve(process.cwd(), ".mmx-tmp/m8-matgo-engine");
    rmSync(tmpDir, { recursive: true, force: true });
    mkdirSync(tmpDir, { recursive: true });
    cpSync(resolve(process.cwd(), "fixtures/scenario8_matgo_engine"), tmpDir, { recursive: true });

    try {
      // Static public/ UI + .wasm mock artifact
      mkdirSync(resolve(tmpDir, "public/wasm"), { recursive: true });
      writeFileSync(
        resolve(tmpDir, "public/index.html"),
        "<html><body>Matgo UI</body></html>",
        "utf8",
      );
      writeFileSync(
        resolve(tmpDir, "public/wasm/kflower.wasm"),
        new Uint8Array([0x00, 0x61, 0x73, 0x6d]),
      );

      const verifyRes = await verifyProject(tmpDir);
      if (!verifyRes.ok) {
        console.error("Verify diagnostics:", verifyRes.diagnostics);
      }
      expect(verifyRes.ok).toBe(true);

      const buildRes = await buildProject(tmpDir);
      expect(buildRes.exitCode).toBe(0);

      // Run declarative contract endpoint tests (with nested JSON seed & array columns)
      const testProc = Bun.spawn(["bun", "run", "src/cli/index.ts", "test", tmpDir], {
        stdout: "pipe",
        stderr: "pipe",
      });
      const testExit = await testProc.exited;
      if (testExit !== 0) {
        console.error("mmx test stdout:", await new Response(testProc.stdout).text());
        console.error("mmx test stderr:", await new Response(testProc.stderr).text());
      }
      expect(testExit).toBe(0);

      // Interactive turn replay + optimistic concurrency check + kibo JSONL ingest + static serving
      const appMod = (await import(pathToFileURL(resolve(tmpDir, "generated/app.ts")).href)) as {
        createApp: (opts: {
          db: unknown;
          env: Record<string, unknown>;
          publicDir?: string;
        }) => { app: { request: (p: string, init?: RequestInit) => Promise<Response> } };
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

      const db = clientMod.createSqliteDatabase(":memory:");
      const matchId = "11111111-1111-4111-8111-111111111111";
      db.seed("matches", [
        {
          id: matchId,
          seed: "sage-smoke-v1",
          status: "ACTIVE",
          version: 1,
          p1_score: 0,
          p2_score: 0,
          state: { turn: 1, player_hand: [1, 5, 9], bot_hand: [2, 6, 10], floor: [3, 7] },
        },
      ]);

      try {
        const env = envMod.loadEnv({ DATABASE_URL: "sqlite://:memory:", AUTH_SECRET: "mmx-dev" });
        const { app } = appMod.createApp({
          db,
          env,
          publicDir: resolve(tmpDir, "public"),
        });

        // 1. Static HTML & WASM MIME check + path traversal rejection
        const uiRes = await app.request("/");
        expect(uiRes.status).toBe(200);
        expect(await uiRes.text()).toContain("Matgo UI");

        const wasmRes = await app.request("/wasm/kflower.wasm");
        expect(wasmRes.status).toBe(200);
        expect(wasmRes.headers.get("content-type")).toContain("application/wasm");

        const traversalRes = await app.request("/../ir/models/matgo_arena.mmx.json");
        expect(traversalRes.status).toBe(404);

        // 2. Valid turn with CAS expected_version=1 succeeds -> version becomes 2
        const token = await authMod.createAuthToken({ sub: "player-1", role: "user" }, "mmx-dev");
        const moveRes = await app.request(`/v1/matches/${matchId}/moves`, {
          method: "POST",
          headers: { "Content-Type": "application/json", Authorization: `Bearer ${token}` },
          body: JSON.stringify({ expected_version: 1, card_id: 5 }),
        });
        expect(moveRes.status).toBe(200);
        const moveBody = (await moveRes.json()) as {
          version: number;
          reasoning_mode: string;
          next_state: { turn: number };
        };
        expect(moveBody.version).toBe(2);
        expect(["ANCHOR", "BELIEF_SEARCH"]).toContain(moveBody.reasoning_mode);
        expect(moveBody.next_state.turn).toBe(2);

        // 3. Stale expected_version=1 hits CAS conflict -> 409 VERSION_CONFLICT
        const staleRes = await app.request(`/v1/matches/${matchId}/moves`, {
          method: "POST",
          headers: { "Content-Type": "application/json", Authorization: `Bearer ${token}` },
          body: JSON.stringify({ expected_version: 1, card_id: 9 }),
        });
        expect(staleRes.status).toBe(409);
        const staleJson = (await staleRes.json()) as { error: { code: string } };
        expect(staleJson.error.code).toBe("VERSION_CONFLICT");

        // 4. Kibo JSONL batch ingest validates zero-sum invariant & nested array<json>
        const kiboPath = resolve(tmpDir, "kibo_matches.jsonl");
        const dlqPath = resolve(tmpDir, "kibo_dlq.jsonl");
        const jsonl = [
          JSON.stringify({
            game_id: "g-1",
            policy_a: "BOTSAGEBS8101",
            policy_b: "BOT8101",
            gold_delta_a: 25000,
            gold_delta_b: -25000,
            actions: [{ turn: 1, card: 5, mode: "BELIEF_SEARCH" }],
          }),
          // Zero-sum violated (+1000 vs +1000) -> isolated to DLQ!
          JSON.stringify({
            game_id: "g-bad",
            policy_a: "BOTSAGEBS8101",
            policy_b: "BOT8101",
            gold_delta_a: 1000,
            gold_delta_b: 1000,
            actions: [],
          }),
        ].join("\n");
        writeFileSync(kiboPath, `${jsonl}\n`, "utf8");

        const jobMod = (await import(
          pathToFileURL(resolve(tmpDir, "generated/jobs/ingest_kibo_eval.ts")).href
        )) as {
          run_ingest_kibo_eval: (opts: {
            db: unknown;
            env: Record<string, string>;
            sourcePath: string;
            dlqPath: string;
          }) => Promise<{ total_rows: number; succeeded: number; failed: number }>;
        };
        const kiboRes = await jobMod.run_ingest_kibo_eval({
          db,
          env: { DATABASE_URL: "sqlite://:memory:", AUTH_SECRET: "mmx-dev" },
          sourcePath: kiboPath,
          dlqPath,
        });
        expect(kiboRes.total_rows).toBe(2);
        expect(kiboRes.succeeded).toBe(1);
        expect(kiboRes.failed).toBe(1);
        expect(readFileSync(dlqPath, "utf8").trim().split(/\r?\n/)).toHaveLength(1);
      } finally {
        db.close();
      }
    } finally {
      try {
        rmSync(tmpDir, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
      } catch {
        // Ignore transient Windows lock timing
      }
    }
  }, 30000);
});
