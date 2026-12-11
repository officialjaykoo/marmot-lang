import { describe, expect, test } from "bun:test";
import { buildPromptBundle } from "../../src/cli/commands/prompt.ts";

const PROJECT = "fixtures/scenario11_general_purpose";

function section(text: string, heading: string): string {
  const start = text.indexOf(`## ${heading}`);
  if (start === -1) {
    return "";
  }
  const end = text.indexOf("\n## ", start + 1);
  return text.slice(start, end === -1 ? undefined : end);
}

describe("mmx prompt understands fn and command documents", () => {
  test("fn scope gets the fn schema, not the endpoint schema", async () => {
    const bundle = await buildPromptBundle({
      projectDir: PROJECT,
      scope: "ir/fns/validate_and_hash_spec.mmx.json",
    });
    expect(bundle.text).toContain("kind: fn)");
    const schema = section(bundle.text, "Minimal JSON Schema");
    expect(schema).toContain('"const":"fn"');
    expect(schema).toContain('"returns_equals"');
    expect(schema).not.toContain('"route"');
  });

  test("command scope gets the command schema", async () => {
    const bundle = await buildPromptBundle({
      projectDir: PROJECT,
      scope: "ir/commands/gen_artifact.mmx.json",
    });
    expect(bundle.text).toContain("kind: command)");
    const schema = section(bundle.text, "Minimal JSON Schema");
    expect(schema).toContain('"const":"command"');
    expect(schema).toContain('"exit_code"');
    expect(schema).toContain('"files_written"');
    expect(schema).not.toContain('"route"');
  });

  test("a new (not yet written) file is classified by its folder", async () => {
    const fnBundle = await buildPromptBundle({
      projectDir: PROJECT,
      scope: "ir/fns/new_helper.mmx.json",
    });
    expect(fnBundle.text).toContain("kind: fn)");
    const cmdBundle = await buildPromptBundle({
      projectDir: PROJECT,
      scope: "ir/commands/new_tool.mmx.json",
    });
    expect(cmdBundle.text).toContain("kind: command)");
  });

  test("callable fn signatures are listed so `call` steps can be written correctly", async () => {
    const bundle = await buildPromptBundle({
      projectDir: PROJECT,
      scope: "ir/commands/gen_artifact.mmx.json",
    });
    const fns = section(bundle.text, "Callable Fns");
    expect(fns).toContain(
      "validate_and_hash_spec(name: string, version: string, tags: array<string>)",
    );
    expect(fns).toContain("-> json");
  });

  test("a fn cannot call itself (MMX-E013), so `call` is pruned when it is the only fn", async () => {
    const bundle = await buildPromptBundle({
      projectDir: PROJECT,
      scope: "ir/fns/validate_and_hash_spec.mmx.json",
    });
    expect(section(bundle.text, "Minimal JSON Schema")).not.toContain('"const":"call"');
    expect(section(bundle.text, "Callable Fns")).toBe("");
  });

  test("--with-examples gives the return rule for the target kind", async () => {
    const fnBundle = await buildPromptBundle({
      projectDir: PROJECT,
      scope: "ir/fns/validate_and_hash_spec.mmx.json",
      withExamples: true,
    });
    expect(fnBundle.text).toContain("Minimal fn tail");
    expect(fnBundle.text).not.toContain("Minimal endpoint tail");

    const cmdBundle = await buildPromptBundle({
      projectDir: PROJECT,
      scope: "ir/commands/gen_artifact.mmx.json",
      withExamples: true,
    });
    expect(cmdBundle.text).toContain("Minimal command tail");
    expect(cmdBundle.text).toContain('"exit_code"');
  });
});
