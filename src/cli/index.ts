#!/usr/bin/env bun
import { Command } from "commander";

export const MMX_VERSION = "0.1.0";

export function createProgram(): Command {
  const program = new Command();
  program
    .name("mmx")
    .description(
      "MarmotLang (MMX-IR) offline static verifier and deterministic TypeScript transpiler",
    )
    .version(MMX_VERSION, "-v, --version", "output the current version");

  return program;
}

if (import.meta.main) {
  const program = createProgram();
  await program.parseAsync(process.argv);
}
