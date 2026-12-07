import { describe, expect, test } from "bun:test";
import { constants as cryptoConstants, generateKeyPairSync, sign, verify } from "node:crypto";
import { cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { EndpointSchema } from "../../src/ir/schema.ts";
import { buildProject } from "../../src/transpiler/index.ts";
import { verifyProject } from "../../src/verifier/index.ts";

describe("TetherForge-Class Distribution, Signing, Compatibility & Telemetry Capabilities", () => {
  test("schema supports non-object json_equals, text_equals, text_contains, and headers in EndpointTest expect", () => {
    const parsed = EndpointSchema.safeParse({
      schema_version: "0.1",
      kind: "endpoint",
      id: "test_feed",
      route: { method: "GET", path: "/feeds/approved.json" },
      output: { "200": {} },
      steps: [
        {
          id: "ret_feed",
          op: "return",
          status: 200,
          raw_body: "'[]'",
          content_type: "application/json",
          headers: {
            "X-Catalog-Sha256": "sec.sha256Hex('[]')",
          },
        },
      ],
      tests: [
        {
          id: "returns_array_and_header",
          request: {},
          expect: {
            status: 200,
            headers: {
              "X-Catalog-Sha256":
                "4f53cda18c2baa0c0354bb5f9a3ecbe5ed12ab4d8e11ba873c2f11161202b945",
            },
            json_equals: [],
            text_equals: "[]",
            text_contains: "[",
          },
        },
      ],
    });
    expect(parsed.success).toBe(true);
  });

  test("verifies, builds, and executes sec/ver helpers, RSA-PSS approved feeds, compatibility checks, static artifacts, and scenario10_tetherforge_control end-to-end", async () => {
    const tmpDir = resolve(process.cwd(), ".mmx-tmp/m10-tetherforge");
    try {
      rmSync(tmpDir, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
    } catch {
      // Ignore pre-cleanup lock on Windows
    }
    mkdirSync(tmpDir, { recursive: true });
    cpSync(resolve(process.cwd(), "fixtures/scenario10_tetherforge_control"), tmpDir, {
      recursive: true,
    });

    const { publicKey, privateKey } = generateKeyPairSync("rsa", {
      modulusLength: 2048,
      publicKeyEncoding: { type: "spki", format: "pem" },
      privateKeyEncoding: { type: "pkcs8", format: "pem" },
    });

    try {
      const verifyRes = await verifyProject(tmpDir);
      if (!verifyRes.ok) {
        console.error("Verify diagnostics:", verifyRes.diagnostics);
      }
      expect(verifyRes.ok).toBe(true);

      const buildRes = await buildProject(tmpDir);
      expect(buildRes.exitCode).toBe(0);

      // Run declarative endpoint contract tests (validates headers, text_equals, text_contains, json_equals)
      const testProc = Bun.spawn(["bun", "run", "src/cli/index.ts", "test", tmpDir], {
        stdout: "pipe",
        stderr: "pipe",
      });
      const testExit = await testProc.exited;
      if (testExit !== 0) {
        console.error("mmx test out:", await new Response(testProc.stdout).text());
        console.error("mmx test err:", await new Response(testProc.stderr).text());
      }
      expect(testExit).toBe(0);

      // Verify OpenAPI emits JSON array/object schema for raw_body JSON feeds
      const openapi = JSON.parse(
        readFileSync(resolve(tmpDir, "generated/openapi.json"), "utf8"),
      ) as {
        paths: Record<
          string,
          {
            get?: {
              responses?: {
                "200"?: { content?: Record<string, { schema?: Record<string, unknown> }> };
              };
            };
          }
        >;
      };
      const feedSchema =
        openapi.paths["/feeds/approved.json"]?.get?.responses?.["200"]?.content?.[
          "application/json; charset=utf-8"
        ]?.schema;
      expect(feedSchema).toEqual({ type: ["array", "object"] });

      // Import built runtime & app
      const runtimeMod = (await import(
        pathToFileURL(resolve(tmpDir, "generated/runtime.ts")).href
      )) as {
        sec: {
          sha256Hex: (data: string) => string;
          sha256Base64Hex: (b64: string) => string;
          hmacSha256Hex: (secret: string, data: string) => string;
          timingSafeEqual: (a: string, b: string) => boolean;
          rsaPssVerify: (data: string, sigB64: string, pubPem: string) => boolean;
          rsaPssSign: (data: string, privPem: string) => string;
        };
        ver: {
          isValid: (v: string) => boolean;
          compare: (a: string, b: string) => number;
          gte: (a: string, b: string) => boolean;
          gt: (a: string, b: string) => boolean;
          lte: (a: string, b: string) => boolean;
          lt: (a: string, b: string) => boolean;
          eq: (a: string, b: string) => boolean;
        };
      };

      expect(runtimeMod.ver.isValid("0.6.4")).toBe(true);
      expect(runtimeMod.ver.isValid("v0.6.4")).toBe(false);
      expect(runtimeMod.ver.gte("0.3.6", "0.3.0")).toBe(true);
      expect(runtimeMod.ver.lt("0.2.9", "0.3.0")).toBe(true);
      expect(runtimeMod.ver.eq("2.7.0", "2.7.0")).toBe(true);
      expect(runtimeMod.sec.timingSafeEqual("abc123", "abc123")).toBe(true);
      expect(runtimeMod.sec.timingSafeEqual("abc123", "abc124")).toBe(false);
      expect(runtimeMod.sec.timingSafeEqual("short", "longer-token")).toBe(false);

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
        createSqliteDatabase: (f?: string) => { close: () => void };
      };
      const envMod = (await import(pathToFileURL(resolve(tmpDir, "generated/env.ts")).href)) as {
        loadEnv: (src: Record<string, string>) => Record<string, unknown>;
      };

      // Write static release files to public/ to check release MIME types
      const pkgDir = resolve(tmpDir, "public/packages");
      mkdirSync(pkgDir, { recursive: true });
      const fakeZipBytes = Buffer.from("PK\x03\x04tetherforge-tun2socks-2.7.0-x64", "utf8");
      writeFileSync(resolve(pkgDir, "tun2socks-2.7.0-x64.zip"), fakeZipBytes);
      writeFileSync(resolve(pkgDir, "engine-public.pem"), publicKey);

      const db = clientMod.createSqliteDatabase(":memory:");
      try {
        const env = envMod.loadEnv({
          DATABASE_URL: "sqlite://:memory:",
          AUTH_SECRET: "mmx-dev",
          ENGINE_PUBLIC_PEM: publicKey,
          ENGINE_SIGNING_KEY_PEM: privateKey,
          COMPAT_ADMIN_TOKEN: "maintainer-secret-2026",
        });
        const { app } = appMod.createApp({
          db,
          env,
          publicDir: resolve(tmpDir, "public"),
        });

        const zipBase64 = fakeZipBytes.toString("base64");
        const zipSha = runtimeMod.sec.sha256Base64Hex(zipBase64);
        const manifestJson = JSON.stringify({
          Engine: "tun2socks",
          Version: "2.7.0",
          Architecture: "x64",
          MinAppVersion: "0.3.0",
          ConfigSchema: 1,
          Files: [{ Name: "tun2socks.exe", Sha256: zipSha }],
        });
        const manifestSig = sign("sha256", Buffer.from(manifestJson, "utf8"), {
          key: privateKey,
          padding: cryptoConstants.RSA_PKCS1_PSS_PADDING,
          saltLength: cryptoConstants.RSA_PSS_SALTLEN_DIGEST,
        }).toString("base64");

        // 1. Wrong admin token -> 401 UNAUTHORIZED_ADMIN
        const unauthRes = await app.request("/api/packages/publish", {
          method: "POST",
          headers: {
            "Content-Type": "application/json",
            "x-admin-token": "wrong-token",
          },
          body: JSON.stringify({
            engine: "tun2socks",
            architecture: "x64",
            version: "2.7.0",
            min_app_version: "0.3.0",
            config_schema: 1,
            url: "https://releases.tetherforge.example/packages/tun2socks-2.7.0-x64.zip",
            archive_base64: zipBase64,
            sha256: zipSha,
            manifest_json: manifestJson,
            manifest_sig: manifestSig,
          }),
        });
        expect(unauthRes.status).toBe(401);

        // 2. Forged RSA-PSS signature -> 403 SIGNATURE_INVALID
        const badSigRes = await app.request("/api/packages/publish", {
          method: "POST",
          headers: {
            "Content-Type": "application/json",
            "x-admin-token": "maintainer-secret-2026",
          },
          body: JSON.stringify({
            engine: "tun2socks",
            architecture: "x64",
            version: "2.7.0",
            min_app_version: "0.3.0",
            config_schema: 1,
            url: "https://releases.tetherforge.example/packages/tun2socks-2.7.0-x64.zip",
            archive_base64: zipBase64,
            sha256: zipSha,
            manifest_json: manifestJson,
            manifest_sig: Buffer.from("forged-signature").toString("base64"),
          }),
        });
        expect(badSigRes.status).toBe(403);

        // 3. Valid signed release publish -> 201 Created
        const pubRes = await app.request("/api/packages/publish", {
          method: "POST",
          headers: {
            "Content-Type": "application/json",
            "x-admin-token": "maintainer-secret-2026",
          },
          body: JSON.stringify({
            engine: "tun2socks",
            architecture: "x64",
            version: "2.7.0",
            min_app_version: "0.3.0",
            config_schema: 1,
            url: "https://releases.tetherforge.example/packages/tun2socks-2.7.0-x64.zip",
            archive_base64: zipBase64,
            sha256: zipSha,
            manifest_json: manifestJson,
            manifest_sig: manifestSig,
          }),
        });
        expect(pubRes.status).toBe(201);

        // 4. ApprovedFeed.cs contract: top-level JSON array + detached RSA-PSS .sig over exact bytes
        const feedRes = await app.request("/feeds/approved.json");
        expect(feedRes.status).toBe(200);
        expect(feedRes.headers.get("content-type")).toContain("application/json");
        const feedRaw = await feedRes.text();
        expect(feedRes.headers.get("x-catalog-sha256")).toBe(runtimeMod.sec.sha256Hex(feedRaw));
        const feedArr = JSON.parse(feedRaw) as {
          Engine: string;
          Architecture: string;
          Version: string;
          Url: string;
          Sha256: string;
        }[];
        expect(Array.isArray(feedArr)).toBe(true);
        expect(feedArr).toHaveLength(1);
        expect(feedArr[0]?.Engine).toBe("tun2socks");
        expect(feedArr[0]?.Sha256).toBe(zipSha);

        const sigRes = await app.request("/feeds/approved.json.sig");
        expect(sigRes.status).toBe(200);
        expect(sigRes.headers.get("content-type")).toContain("text/plain");
        const sigText = (await sigRes.text()).trim();
        const verified = verify(
          "sha256",
          Buffer.from(feedRaw, "utf8"),
          {
            key: publicKey,
            padding: cryptoConstants.RSA_PKCS1_PSS_PADDING,
            saltLength: cryptoConstants.RSA_PSS_SALTLEN_DIGEST,
          },
          Buffer.from(sigText, "base64"),
        );
        expect(verified).toBe(true);

        // 5. Compatibility check API using ver.gte
        const compatOkRes = await app.request("/api/compatibility/check", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({
            client_type: "pc",
            client_version: "0.3.6",
            server_version: "0.6.4",
          }),
        });
        expect(compatOkRes.status).toBe(200);
        const compatOk = (await compatOkRes.json()) as {
          compatible: boolean;
          min_client_version: string;
          required_server_version: string;
        };
        expect(compatOk.compatible).toBe(true);
        expect(compatOk.required_server_version).toBe("0.6.4");

        const compatOldRes = await app.request("/api/compatibility/check", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({
            client_type: "pc",
            client_version: "0.2.9",
            server_version: "0.6.4",
          }),
        });
        expect(compatOldRes.status).toBe(200);
        const compatOld = (await compatOldRes.json()) as { compatible: boolean };
        expect(compatOld.compatible).toBe(false);

        // 6. Static release asset MIME types
        const zipDownloadRes = await app.request("/packages/tun2socks-2.7.0-x64.zip");
        expect(zipDownloadRes.status).toBe(200);
        expect(zipDownloadRes.headers.get("content-type")).toBe("application/zip");

        const pemDownloadRes = await app.request("/packages/engine-public.pem");
        expect(pemDownloadRes.status).toBe(200);
        expect(pemDownloadRes.headers.get("content-type")).toBe("application/x-pem-file");

        // 7. Diagnostic bundle upload computes & stores verified SHA-256
        const diagRes = await app.request("/api/diagnostics", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({
            client_type: "pc",
            app_version: "0.3.6",
            engine: "tun2socks",
            zip_base64: Buffer.from("diagnostic-zip-payload", "utf8").toString("base64"),
            summary: { route_cleanup_ok: true, mtu: 1400 },
          }),
        });
        expect(diagRes.status).toBe(201);
        const diagBody = (await diagRes.json()) as { bundle_sha256: string; status: string };
        expect(diagBody.status).toBe("recorded");
        expect(diagBody.bundle_sha256.length).toBe(64);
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
