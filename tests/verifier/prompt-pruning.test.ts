import { describe, expect, test } from "bun:test";
import { buildPromptBundle } from "../../src/cli/commands/prompt.ts";

function schemaSection(text: string): string {
  const start = text.indexOf("## Minimal JSON Schema");
  const end = text.indexOf("\n## ", start + 1);
  return text.slice(start, end === -1 ? undefined : end);
}

describe("mmx prompt prunes ops the project cannot use", () => {
  test("no fs capability and no fn modules: fs_* and call ops are omitted from the schema", async () => {
    const bundle = await buildPromptBundle({
      projectDir: "fixtures/scenario1_transfer",
      scope: "ir/endpoints/transfer_funds.mmx.json",
    });
    const schema = schemaSection(bundle.text);
    for (const op of ["fs_read", "fs_write", "fs_list", "call"]) {
      expect(schema).not.toContain(`"const":"${op}"`);
    }
    expect(schema).toContain('"const":"db_get"');
    expect(schema).toContain('"const":"let"');
  });

  test("project with an fs capability and fn modules keeps fs_* and call ops", async () => {
    const bundle = await buildPromptBundle({
      projectDir: "fixtures/scenario11_general_purpose",
      scope: "ir/endpoints/create_artifact.mmx.json",
    });
    const schema = schemaSection(bundle.text);
    for (const op of ["fs_read", "fs_write", "fs_list", "call"]) {
      expect(schema).toContain(`"const":"${op}"`);
    }
  });
});
