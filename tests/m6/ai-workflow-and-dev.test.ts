import { describe, expect, test } from "bun:test";
import {
  cpSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { recordBenchmarkTrial, summarizeAiTrials } from "../../benchmarks/record-trial.ts";
import { runInitCommand } from "../../src/cli/commands/init.ts";
import { buildPromptBundle } from "../../src/cli/commands/prompt.ts";
import { buildProject } from "../../src/transpiler/index.ts";
import { verifyProject } from "../../src/verifier/index.ts";

describe("AI Workflow & Backend Expansion (Zero-API)", () => {
  test("mmx init generates AGENTS.md and .agents/skills/marmot-author/SKILL.md guardrails", async () => {
    const dir = mkdtempSync(join(tmpdir(), "mmx-init-ai-"));
    try {
      const code = await runInitCommand(dir, { name: "ai-service" });
      expect(code).toBe(0);
      expect(existsSync(resolve(dir, "AGENTS.md"))).toBe(true);
      expect(existsSync(resolve(dir, ".agents/skills/marmot-author/SKILL.md"))).toBe(true);

      const agentsMd = readFileSync(resolve(dir, "AGENTS.md"), "utf8");
      const skillMd = readFileSync(resolve(dir, ".agents/skills/marmot-author/SKILL.md"), "utf8");
      expect(agentsMd).toContain("mmx verify");
      expect(agentsMd).toContain("custom/");
      expect(skillMd).toContain("dec.add");
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test("mmx prompt supports --task and --with-examples for copy-paste AI authoring", async () => {
    const bundle = await buildPromptBundle({
      projectDir: "fixtures/scenario1_transfer",
      scope: "ir/endpoints/transfer_funds.mmx.json",
      task: "Add daily limit guard check",
      withExamples: true,
    });
    expect(bundle.text).toContain("## Authoring Task");
    expect(bundle.text).toContain("Add daily limit guard check");
    expect(bundle.text).toContain("## Authoring Rules & Examples");
    expect(bundle.text).toContain("dec.sub");
  });

  test("MMX-E005 allows Bearer ${env.KEY} templates while still rejecting hardcoded Bearer literals", async () => {
    const dir = resolve(process.cwd(), ".mmx-tmp/m6-bearer-check");
    rmSync(dir, { recursive: true, force: true });
    mkdirSync(resolve(dir, "ir/models"), { recursive: true });
    mkdirSync(resolve(dir, "ir/endpoints"), { recursive: true });

    try {
      writeFileSync(
        resolve(dir, "ir/models/m.mmx.json"),
        JSON.stringify({
          schema_version: "0.1",
          kind: "model",
          domain: "ai_proxy",
          env: [
            { name: "LLM_URL", type: "string", required: true },
            { name: "LLM_KEY", type: "string", required: true },
          ],
          capabilities: [{ id: "llm_api", type: "http", url: { $env: "LLM_URL" } }],
        }),
      );

      // Safe Bearer ${env.LLM_KEY} passes verify
      writeFileSync(
        resolve(dir, "ir/endpoints/call_ai.mmx.json"),
        JSON.stringify({
          schema_version: "0.1",
          kind: "endpoint",
          id: "call_ai",
          uses: ["ir/models/m.mmx.json"],
          route: { method: "POST", path: "/v1/ai" },
          input: { body: { prompt: { type: "string", min: 1 } } },
          output: { "200": { reply: { type: "string" } } },
          steps: [
            {
              id: "ask_llm",
              op: "http_call",
              capability: "llm_api",
              method: "POST",
              path: "/v1/chat",
              timeout_ms: 1500,
              headers: { authorization: "`Bearer ${env.LLM_KEY}`" },
              query: { mode: "'fast'" },
              body: { prompt: "input.body.prompt" },
              response_schema: { reply: { type: "string" } },
            },
            { id: "done", op: "return", status: 200, body: { reply: "steps.ask_llm.reply" } },
          ],
        }),
      );

      const safeRes = await verifyProject(dir);
      expect(safeRes.ok).toBe(true);

      // Hardcoded Bearer sk-literal STILL fails with MMX-E005
      writeFileSync(
        resolve(dir, "ir/endpoints/call_ai.mmx.json"),
        JSON.stringify({
          schema_version: "0.1",
          kind: "endpoint",
          id: "call_ai",
          uses: ["ir/models/m.mmx.json"],
          route: { method: "POST", path: "/v1/ai" },
          input: { body: { prompt: { type: "string", min: 1 } } },
          output: { "200": { reply: { type: "string" } } },
          steps: [
            {
              id: "ask_llm",
              op: "http_call",
              capability: "llm_api",
              method: "POST",
              path: "/v1/chat",
              timeout_ms: 1500,
              headers: { authorization: "'Bearer sk-hardcoded-123456'" },
              response_schema: { reply: { type: "string" } },
            },
            { id: "done", op: "return", status: 200, body: { reply: "steps.ask_llm.reply" } },
          ],
        }),
      );
      const badRes = await verifyProject(dir);
      expect(badRes.ok).toBe(false);
      expect(badRes.diagnostics.some((d) => d.code === "MMX-E005")).toBe(true);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test("emits deterministic OpenAPI 3.1 spec, server entrypoint, and scenario6_ai_gateway end-to-end", async () => {
    const tmpDir = resolve(process.cwd(), ".mmx-tmp/m6-s6-gateway");
    rmSync(tmpDir, { recursive: true, force: true });
    mkdirSync(tmpDir, { recursive: true });
    cpSync(resolve(process.cwd(), "fixtures/scenario6_ai_gateway"), tmpDir, { recursive: true });

    try {
      const verifyRes = await verifyProject(tmpDir);
      expect(verifyRes.ok).toBe(true);

      const buildRes = await buildProject(tmpDir);
      expect(buildRes.exitCode).toBe(0);
      expect(existsSync(resolve(tmpDir, "generated/openapi.json"))).toBe(true);
      expect(existsSync(resolve(tmpDir, "generated/server.ts"))).toBe(true);

      const openapiText1 = readFileSync(resolve(tmpDir, "generated/openapi.json"), "utf8");
      const openapi = JSON.parse(openapiText1) as {
        openapi: string;
        paths: Record<string, unknown>;
      };
      expect(openapi.openapi).toBe("3.1.0");
      expect(openapi.paths["/v1/chat/messages"]).toBeDefined();

      // Rebuild determinism check
      const buildRes2 = await buildProject(tmpDir);
      expect(buildRes2.exitCode).toBe(0);
      expect(readFileSync(resolve(tmpDir, "generated/openapi.json"), "utf8")).toBe(openapiText1);

      // Run mmx test on fixture contract tests
      const testProc = Bun.spawn(["bun", "run", "src/cli/index.ts", "test", tmpDir], {
        stdout: "pipe",
        stderr: "pipe",
      });
      expect(await testProc.exited).toBe(0);

      // End-to-end mocked upstream LLM chat message + decimal credit deduction + /openapi.json route
      const appMod = (await import(pathToFileURL(resolve(tmpDir, "generated/app.ts")).href)) as {
        createApp: (opts: {
          db: unknown;
          env: Record<string, unknown>;
          fetchImpl?: (input: string | URL | Request, init?: RequestInit) => Promise<Response>;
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

      const env = envMod.loadEnv({
        DATABASE_URL: "sqlite://:memory:",
        LLM_API_URL: "https://llm.mock.local",
        LLM_API_KEY: "secret-key-999",
        AUTH_SECRET: "mmx-dev-secret",
      });
      const db = clientMod.createSqliteDatabase(":memory:");
      const userId = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
      const convId = "11111111-1111-4111-8111-111111111111";
      db.seed("credit_wallets", [{ user_id: userId, balance: "10.0000" }]);
      db.seed("conversations", [{ id: convId, user_id: userId, title: "Demo Chat" }]);

      let capturedAuthHeader = "";
      let capturedBodyText = "";
      try {
        const { app } = appMod.createApp({
          db,
          env,
          fetchImpl: async (_input, init) => {
            const headers = new Headers(init?.headers);
            capturedAuthHeader = headers.get("authorization") ?? "";
            capturedBodyText = typeof init?.body === "string" ? init.body : "";
            return Response.json(
              { reply: "Hello from Marmot AI backend!", total_tokens: 150 },
              { status: 200 },
            );
          },
        });

        const oaRes = await app.request("/openapi.json");
        expect(oaRes.status).toBe(200);

        const token = await authMod.createAuthToken(
          { sub: userId, role: "user" },
          "mmx-dev-secret",
        );
        const chatRes = await app.request("/v1/chat/messages", {
          method: "POST",
          headers: { "Content-Type": "application/json", Authorization: `Bearer ${token}` },
          body: JSON.stringify({ conversation_id: convId, prompt: "Explain MarmotLang" }),
        });
        expect(chatRes.status).toBe(200);
        expect(capturedAuthHeader).toBe("Bearer secret-key-999");
        expect(capturedBodyText).toContain("Explain MarmotLang");

        const chatBody = (await chatRes.json()) as {
          reply: string;
          total_tokens: number;
          remaining_credits: string;
        };
        expect(chatBody.reply).toBe("Hello from Marmot AI backend!");
        expect(chatBody.total_tokens).toBe(150);
        // 150 tokens * 0.0001 = 0.0150 deducted from 10.0000 -> 9.9850
        expect(chatBody.remaining_credits).toBe("9.9850");
        // Verify persisted conversation history via list_conversation_messages endpoint
        const histRes = await app.request(`/v1/chat/conversations/${convId}/messages`, {
          headers: { Authorization: `Bearer ${token}` },
        });
        expect(histRes.status).toBe(200);
        const histBody = (await histRes.json()) as {
          conversation_id: string;
          items: { role: string; content: string; tokens_used: number }[];
        };
        expect(histBody.conversation_id).toBe(convId);
        expect(histBody.items).toHaveLength(2);
        expect(histBody.items[0]?.role).toBe("user");
        expect(histBody.items[0]?.content).toBe("Explain MarmotLang");
        expect(histBody.items[1]?.role).toBe("assistant");
        expect(histBody.items[1]?.content).toBe("Hello from Marmot AI backend!");
        expect(histBody.items[1]?.tokens_used).toBe(150);
      } finally {
        db.close();
      }
    } finally {
      rmSync(tmpDir, { recursive: true, force: true });
    }
  }, 30000);

  test("benchmarks/record-trial.ts logs offline AI trials and aggregates M1-M4 metrics cleanly", () => {
    const dir = mkdtempSync(join(tmpdir(), "mmx-trials-"));
    try {
      const jsonlPath = join(dir, "ai_trials.jsonl");
      const mdPath = join(dir, "ai_trials_summary.md");

      recordBenchmarkTrial(jsonlPath, {
        group: "C",
        scenario: 1,
        pass_at_1: true,
        repair_rounds: 0,
        human_interventions: 0,
        regressed: false,
        notes: "Clean pass with mmx prompt",
      });
      recordBenchmarkTrial(jsonlPath, {
        group: "A2",
        scenario: 1,
        pass_at_1: false,
        repair_rounds: 2,
        human_interventions: 1,
        regressed: false,
      });

      const summary = summarizeAiTrials(jsonlPath, mdPath);
      expect(summary.totalTrials).toBe(2);
      expect(summary.byGroup.C?.m1PassAt1Pct).toBe(100);
      expect(summary.byGroup.A2?.m1PassAt1Pct).toBe(0);
      expect(summary.byGroup.A2?.m2AvgRepairRounds).toBe(2);
      expect(existsSync(mdPath)).toBe(true);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});
