import { describe, expect, test } from "bun:test";
import { MMX_VERSION, createProgram } from "../src/cli/index.ts";

describe("mmx CLI bootstrap", () => {
  test("exports version 0.1.0 and configures commander program", () => {
    const program = createProgram();
    expect(program.name()).toBe("mmx");
    expect(MMX_VERSION).toBe("0.1.0");
  });

  test("mmx --version exits 0 and prints 0.1.0", async () => {
    const proc = Bun.spawn(["bun", "run", "src/cli/index.ts", "--version"], {
      stdout: "pipe",
      stderr: "pipe",
    });
    const exitCode = await proc.exited;
    const stdout = await new Response(proc.stdout).text();
    expect(exitCode).toBe(0);
    expect(stdout.trim()).toBe("0.1.0");
  });
});
