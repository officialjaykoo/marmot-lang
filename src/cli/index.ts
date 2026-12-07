#!/usr/bin/env bun
import { Command } from "commander";
import { runBuildCommand } from "./commands/build.ts";
import { runInitCommand } from "./commands/init.ts";
import { runPromptCommand } from "./commands/prompt.ts";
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
    .action(async (opts: { scope: string; project?: string; errorLog?: string }) => {
      const bundleOpts: { scope: string; projectDir?: string; errorLog?: string } = {
        scope: opts.scope,
      };
      if (opts.project !== undefined) {
        bundleOpts.projectDir = opts.project;
      }
      if (opts.errorLog !== undefined) {
        bundleOpts.errorLog = opts.errorLog;
      }
      const code = await runPromptCommand(bundleOpts);
      process.exitCode = code;
    });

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

  return program;
}

if (import.meta.main) {
  const program = createProgram();
  await program.parseAsync(process.argv);
}
