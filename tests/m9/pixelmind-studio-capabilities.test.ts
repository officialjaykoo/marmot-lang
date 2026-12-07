import { describe, expect, test } from "bun:test";
import { cpSync, mkdirSync, rmSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { buildProject } from "../../src/transpiler/index.ts";
import { verifyProject } from "../../src/verifier/index.ts";

describe("PixelMind AI Studio & Binary Export Capabilities", () => {
  test("supports omitted optional input.body fields, CORS preflight, binary PNG export, raw text preview, and scenario9_pixelmind_studio end-to-end", async () => {
    const tmpDir = resolve(process.cwd(), ".mmx-tmp/m9-pixelmind");
    rmSync(tmpDir, { recursive: true, force: true });
    mkdirSync(tmpDir, { recursive: true });
    cpSync(resolve(process.cwd(), "fixtures/scenario9_pixelmind_studio"), tmpDir, {
      recursive: true,
    });

    try {
      const verifyRes = await verifyProject(tmpDir);
      if (!verifyRes.ok) {
        console.error("Verify diagnostics:", verifyRes.diagnostics);
      }
      expect(verifyRes.ok).toBe(true);

      const buildRes = await buildProject(tmpDir);
      expect(buildRes.exitCode).toBe(0);

      // Run declarative endpoint contract tests
      const testProc = Bun.spawn(["bun", "run", "src/cli/index.ts", "test", tmpDir], {
        stdout: "pipe",
        stderr: "pipe",
      });
      const testExit = await testProc.exited;
      if (testExit !== 0) {
        console.error("mmx test err:", await new Response(testProc.stderr).text());
      }
      expect(testExit).toBe(0);

      const appMod = (await import(pathToFileURL(resolve(tmpDir, "generated/app.ts")).href)) as {
        createApp: (opts: {
          db: unknown;
          env: Record<string, unknown>;
          corsOrigin?: string;
        }) => { app: { request: (p: string, init?: RequestInit) => Promise<Response> } };
      };
      const clientMod = (await import(
        pathToFileURL(resolve(tmpDir, "generated/db/client.ts")).href
      )) as {
        createSqliteDatabase: (f?: string) => { close: () => void };
      };
      const envMod = (await import(pathToFileURL(resolve(tmpDir, "generated/env.ts")).href)) as {
        loadEnv: (src: Record<string, string>) => Record<string, unknown>;
      };

      const db = clientMod.createSqliteDatabase(":memory:");
      try {
        const env = envMod.loadEnv({ DATABASE_URL: "sqlite://:memory:", AUTH_SECRET: "mmx-dev" });
        const { app } = appMod.createApp({
          db,
          env,
          corsOrigin: "http://localhost:5173",
        });

        // 1. CORS Preflight check (OPTIONS from Vite dev origin)
        const preflightRes = await app.request("/api/documents", {
          method: "OPTIONS",
          headers: {
            Origin: "http://localhost:5173",
            "Access-Control-Request-Method": "POST",
          },
        });
        expect(preflightRes.status).toBe(204);
        expect(preflightRes.headers.get("access-control-allow-origin")).toBe(
          "http://localhost:5173",
        );

        // 2. Omitted optional fields (`width`, `height`, `palette_name`) succeed cleanly!
        const createRes = await app.request("/api/documents", {
          method: "POST",
          headers: { "Content-Type": "application/json", Origin: "http://localhost:5173" },
          body: JSON.stringify({ prompt: "golden crown" }),
        });
        expect(createRes.status).toBe(201);
        expect(createRes.headers.get("access-control-allow-origin")).toBe("http://localhost:5173");

        const created = (await createRes.json()) as {
          id: string;
          width: number;
          height: number;
          pqs_overall: number;
          layers: unknown[];
          history: unknown[];
        };
        expect(typeof created.id).toBe("string");
        expect(created.width).toBe(16);
        expect(created.height).toBe(16);
        expect(created.pqs_overall).toBeGreaterThan(0);
        expect(created.layers.length).toBeGreaterThan(0);
        expect(created.history.length).toBeGreaterThan(0);

        // 3. Binary PNG export (`Content-Type: image/png` + valid PNG magic bytes 89 50 4E 47)
        const pngRes = await app.request(`/api/documents/${created.id}/export.png`);
        expect(pngRes.status).toBe(200);
        expect(pngRes.headers.get("content-type")).toBe("image/png");
        const bytes = new Uint8Array(await pngRes.arrayBuffer());
        expect(Array.from(bytes.slice(0, 4))).toEqual([0x89, 0x50, 0x4e, 0x47]);

        // 4. Raw ASCII grid preview (`Content-Type: text/plain; charset=utf-8`)
        const asciiRes = await app.request(`/api/documents/${created.id}/preview.txt`);
        expect(asciiRes.status).toBe(200);
        expect(asciiRes.headers.get("content-type")).toContain("text/plain");
        const ascii = await asciiRes.text();
        expect(ascii.split("\n").length).toBeGreaterThanOrEqual(16);
      } finally {
        db.close();
      }
    } finally {
      try {
        rmSync(tmpDir, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
      } catch {
        // Ignore transient Windows cleanup timing
      }
    }
  }, 30000);
});
