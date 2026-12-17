// marmot adapter: copies the solver's .marmot.ts files into a judge folder, runs
// `marmot check main.marmot.ts --format json` and `marmot build`, then drives the executable:
// functions by `exe <name> '<json>'`, CLI commands with the workspace as working folder,
// HTTP by starting `exe --port 0` per test (fresh in-memory database).
import { spawn } from "node:child_process";
import { cpSync, existsSync } from "node:fs";
import { join, resolve } from "node:path";
import { createInterface } from "node:readline";
import type { CliResult, FnOutcome, TaskInstance } from "./types.ts";
import { copySources, isRecord, resetDir, runProc } from "./util.ts";
import type { Prepared } from "./judge.ts";

export function marmotBin(): string {
  return process.env.MARMOT_BIN ?? "marmot";
}

interface Diag {
  code?: string;
  severity?: string;
  file?: string;
  line?: number;
  column?: number;
  message?: string;
}

async function checkErrors(dir: string): Promise<{ messages: string[]; codes: string[] }> {
  const res = await runProc(marmotBin(), ["check", "main.marmot.ts", "--format", "json"], {
    cwd: dir,
    timeoutMs: 120_000,
  });
  let parsed: unknown;
  try {
    parsed = JSON.parse(res.stdout);
  } catch {
    if (res.exitCode === 0) return { messages: [], codes: [] };
    return { messages: [`marmot check failed: ${(res.stdout + res.stderr).trim().slice(0, 600)}`], codes: ["check"] };
  }
  const diags = isRecord(parsed) && Array.isArray(parsed.diagnostics) ? (parsed.diagnostics as Diag[]) : [];
  const errors = diags.filter((d) => (d.severity ?? "").toUpperCase() !== "WARNING");
  const messages = errors.map(
    (d) => `${d.file ?? "?"}:${d.line ?? 0}:${d.column ?? 0}: error[${d.code ?? "?"}]: ${d.message ?? ""}`,
  );
  if (messages.length === 0 && res.exitCode !== 0) {
    return { messages: [`marmot check exit ${res.exitCode}: ${(res.stdout + res.stderr).trim().slice(0, 600)}`], codes: ["check"] };
  }
  return { messages, codes: errors.map((d) => d.code ?? "?") };
}

function runExe(exe: string, args: readonly string[], cwd: string): Promise<CliResult & { timedOut: boolean }> {
  return runProc(exe, args, { cwd, timeoutMs: 20_000 });
}

export async function prepareMarmot(workDir: string, judgeDir: string): Promise<Prepared> {
  const files = copySources(workDir, judgeDir, [".marmot.ts"]);
  // the project manifest and lock: official packages (sqlite, http-server) are dependencies since 2026-12-16
  for (const f of ["marmot.json", "marmot.lock"]) {
    if (existsSync(join(workDir, f))) cpSync(join(workDir, f), join(judgeDir, f));
  }
  if (!files.includes("main.marmot.ts")) {
    return { staticOk: false, staticMessages: ["main.marmot.ts is missing"], codes: [] };
  }
  const check = await checkErrors(judgeDir);
  if (check.messages.length > 0) {
    return { staticOk: false, staticMessages: check.messages, codes: check.codes };
  }
  const build = await runProc(marmotBin(), ["build", "main.marmot.ts", "--out", "out"], {
    cwd: judgeDir,
    timeoutMs: 180_000,
  });
  if (build.exitCode !== 0) {
    return {
      staticOk: false,
      staticMessages: [`marmot build failed: ${(build.stdout + build.stderr).trim().slice(0, 600)}`],
      codes: ["build"],
    };
  }
  const exe = resolve(judgeDir, build.stdout.trim().split(/\r?\n/).pop() ?? "");
  let counter = 0;
  return {
    staticOk: true,
    staticMessages: [],
    codes: [],
    async createInstance(): Promise<TaskInstance> {
      counter += 1;
      const workspaceDir = join(judgeDir, "ws", String(counter));
      resetDir(workspaceDir);
      let server: { kill(): void; port: number } | undefined;
      const startServer = (): Promise<{ kill(): void; port: number }> =>
        new Promise((ok, fail) => {
          const child = spawn(exe, ["--port", "0"], { cwd: workspaceDir, stdio: ["ignore", "pipe", "pipe"], windowsHide: true });
          let err = "";
          child.on("error", (e) => fail(e));
          child.stderr.setEncoding("utf8").on("data", (d: string) => {
            err += d;
          });
          const timer = setTimeout(() => {
            child.kill();
            fail(new Error(`server did not start: ${err.slice(0, 300)}`));
          }, 15_000);
          child.on("exit", (code) => {
            clearTimeout(timer);
            fail(new Error(`server exited with code ${code}: ${err.slice(0, 300)}`));
          });
          createInterface({ input: child.stdout }).once("line", (line: string) => {
            clearTimeout(timer);
            const port = Number(line.trim().split(":").pop());
            if (!Number.isInteger(port)) fail(new Error(`unexpected first server line: ${line}`));
            else ok({ kill: () => child.kill(), port });
          });
        });
      return {
        workspaceDir,
        async callFn(name, args): Promise<FnOutcome> {
          const res = await runExe(exe, [name, JSON.stringify(args)], workspaceDir);
          const line = res.stdout.trim().split(/\r?\n/).pop() ?? "";
          let parsed: unknown;
          try {
            parsed = JSON.parse(line);
          } catch {
            throw new Error(`exit ${res.exitCode}, stdout ${JSON.stringify(res.stdout.slice(0, 200))}, stderr ${JSON.stringify(res.stderr.slice(0, 300))}`);
          }
          if (isRecord(parsed) && parsed.ok === true) return { ok: true, value: parsed.value };
          if (isRecord(parsed) && parsed.ok === false && typeof parsed.code === "string") {
            return { ok: false, code: parsed.code };
          }
          throw new Error(`unexpected output ${line.slice(0, 200)}`);
        },
        async runCommand(_id, args, flags): Promise<CliResult> {
          const argv: string[] = [];
          for (const v of Object.values(args)) argv.push(String(v));
          for (const [k, v] of Object.entries(flags)) argv.push(`--${k}`, String(v));
          const res = await runExe(exe, argv, workspaceDir);
          if (res.timedOut) throw new Error("the program did not finish within 20 s");
          return { exitCode: res.exitCode, stdout: res.stdout, stderr: res.stderr };
        },
        async request(path, init) {
          server ??= await startServer();
          return fetch(`http://127.0.0.1:${server.port}${path}`, init);
        },
        close() {
          server?.kill();
        },
      };
    },
  };
}
