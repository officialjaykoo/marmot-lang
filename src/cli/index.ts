#!/usr/bin/env bun
import { Command } from "commander";
import { runBuildCommand } from "./commands/build.ts";
import { runDevCommand } from "./commands/dev.ts";
import { runInitCommand } from "./commands/init.ts";
import { runPromptCommand } from "./commands/prompt.ts";
import { runJobCommand } from "./commands/run.ts";
import { runTestCommand } from "./commands/test.ts";
import { runVerifyCommand } from "./commands/verify.ts";

export const MMX_VERSION = "0.1.0";

export function createProgram(): Command {
  const program = new Command();
  program
    .name("mmx")
    .description(
      "MarmotLang (MMX-IR) offline static verifier and deterministic TypeScript transpiler",
    )
    .version(MMX_VERSION, "-v, --version", "output the current version");

  program
    .command("init")
    .description("Initialize a new MarmotLang project structure and strict guardrails")
    .argument("[dir]", "Target directory", ".")
    .option("--name <name>", "Project name")
    .action(async (dir: string, opts: { name?: string }) => {
      const initOpts: { name?: string } = {};
      if (opts.name !== undefined) {
        initOpts.name = opts.name;
      }
      const code = await runInitCommand(dir, initOpts);
      process.exitCode = code;
    });

  program
    .command("verify")
    .description("Run L3 static semantic verification and dependency impact analysis")
    .argument("[dir]", "Project root directory", ".")
    .option("--changed", "Analyze git-changed files for impact analysis", false)
    .option("--format <format>", "Output format (text | json)", "text")
    .action(async (dir: string, opts: { changed?: boolean; format?: string }) => {
      const code = await runVerifyCommand(dir, opts);
      process.exitCode = code;
    });

  program
    .command("prompt")
    .description("Bundle minimal JSON Schema and compressed model summary to stdout")
    .requiredOption("--scope <file>", "Target .mmx.json file relative to project root")
    .option("--project <dir>", "Project root directory", ".")
    .option("--error-log <file>", "Optional previous verify/test JSON diagnostic file")
    .option("--task <text>", "Optional natural-language authoring goal to append")
    .option("--with-examples", "Include canonical Expr/decimal authoring examples", false)
    .option("--changed", "Include git-changed file impact scope", false)
    .action(
      async (opts: {
        scope: string;
        project?: string;
        errorLog?: string;
        task?: string;
        withExamples?: boolean;
        changed?: boolean;
      }) => {
        const bundleOpts: {
          scope: string;
          projectDir?: string;
          errorLog?: string;
          task?: string;
          withExamples?: boolean;
          changed?: boolean;
        } = {
          scope: opts.scope,
          withExamples: Boolean(opts.withExamples),
          changed: Boolean(opts.changed),
        };
        if (opts.project !== undefined) {
          bundleOpts.projectDir = opts.project;
        }
        if (opts.errorLog !== undefined) {
          bundleOpts.errorLog = opts.errorLog;
        }
        if (opts.task !== undefined) {
          bundleOpts.task = opts.task;
        }
        const code = await runPromptCommand(bundleOpts);
        process.exitCode = code;
      },
    );

  program
    .command("build")
    .description("Verify and deterministically transpile MMX-IR to generated/ TypeScript")
    .argument("[dir]", "Project root directory", ".")
    .option("--scope <target>", "Target endpoint ID or relative IR file path")
    .option("--frozen-lockfile", "Fail with exit code 5 if mmx.lock.json drifts", false)
    .action(async (dir: string, opts: { scope?: string; frozenLockfile?: boolean }) => {
      const code = await runBuildCommand(dir, opts);
      process.exitCode = code;
    });

  program
    .command("test")
    .description("Run generated contract tests (SQLite by default, or --pg for PostgreSQL)")
    .argument("[dir]", "Project root directory", ".")
    .option("--pg", "Run tests against PostgreSQL", false)
    .action(async (dir: string, opts: { pg?: boolean }) => {
      const code = await runTestCommand(dir, opts);
      process.exitCode = code;
    });

  program
    .command("dev")
    .description("Build and serve generated Hono application + /openapi.json locally")
    .argument("[dir]", "Project root directory", ".")
    .option("--port <port>", "Port number (defaults to PORT env or 3000)")
    .option("--no-build", "Serve existing generated/ artifacts without rebuilding")
    .action(async (dir: string, opts: { port?: string; build?: boolean }) => {
      const devOpts: { port?: number; build?: boolean } = {};
      if (opts.port !== undefined) {
        const parsed = Number.parseInt(opts.port, 10);
        if (!Number.isNaN(parsed)) {
          devOpts.port = parsed;
        }
      }
      if (opts.build !== undefined) {
        devOpts.build = opts.build;
      }
      const code = await runDevCommand(dir, devOpts);
      process.exitCode = code;
    });

  program
    .command("run")
    .description("Build and execute a declared MMX-IR batch job from the CLI")
    .argument("<job_id>", "Job ID (matching ir/jobs/<job_id>.mmx.json)")
    .argument("[dir]", "Project root directory", ".")
    .option("--source <file>", "Override source CSV/JSONL file path")
    .option("--dlq <file>", "Override DLQ JSONL output path")
    .option("--manifest <file>", "Write SHA-256 run manifest JSON file")
    .option("--db <url>", "SQLite URL (e.g. sqlite://ledger.sqlite)")
    .option("--no-build", "Run existing generated job without rebuilding")
    .action(
      async (
        jobId: string,
        dir: string,
        opts: {
          source?: string;
          dlq?: string;
          manifest?: string;
          db?: string;
          build?: boolean;
        },
      ) => {
        const runOpts: {
          source?: string;
          dlq?: string;
          manifest?: string;
          db?: string;
          build?: boolean;
        } = {};
        if (opts.source !== undefined) {
          runOpts.source = opts.source;
        }
        if (opts.dlq !== undefined) {
          runOpts.dlq = opts.dlq;
        }
        if (opts.manifest !== undefined) {
          runOpts.manifest = opts.manifest;
        }
        if (opts.db !== undefined) {
          runOpts.db = opts.db;
        }
        if (opts.build !== undefined) {
          runOpts.build = opts.build;
        }
        const code = await runJobCommand(jobId, dir, runOpts);
        process.exitCode = code;
      },
    );

  return program;
}

if (import.meta.main) {
  const program = createProgram();
  await program.parseAsync(process.argv);
}
