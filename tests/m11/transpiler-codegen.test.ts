import { describe, expect, test } from "bun:test";
import type { CommandDocument } from "../../src/ir/schema.ts";
import { emitCliFile, emitCommandFile } from "../../src/transpiler/emit-programs.ts";

const cmd: CommandDocument = {
  schema_version: "0.1",
  kind: "command",
  id: "read_spec_cli",
  cli: { name: "read-spec" },
  input: { flags: { out_dir: { type: "string", nullable: true } } },
  steps: [
    {
      id: "spec",
      op: "let",
      type: { type: "json", schema: { name: { type: "string" } } },
      value: "json.parse('{}')",
    },
    { id: "plain", op: "let", value: "str.upper(steps.spec.name)" },
    { id: "done", op: "return", raw_body: "steps.plain" },
  ],
};

describe("M11 codegen: typed let and lint-clean CLI", () => {
  test("`let` with an explicit `type` narrows the value through its Zod schema", () => {
    const out = emitCommandFile("ir/commands/read_spec_cli.mmx.json", cmd, []).content;
    expect(out).toMatch(
      /const step_spec = z\.object\(\{\s*"name": z\.string\(\),\s*\}\)\.parse\(json\.parse\('\{\}'\)\);/,
    );
    expect(out).toContain("const step_plain = str.upper(step_spec.name);");
  });

  test("generated CLI reads commander options with literal keys", () => {
    const out = emitCliFile([{ relPath: "ir/commands/read_spec_cli.mmx.json", doc: cmd }]).content;
    expect(out).toContain('"out_dir": opts.outDir ?? opts.out_dir,');
    expect(out).not.toContain('opts["');
  });
});
