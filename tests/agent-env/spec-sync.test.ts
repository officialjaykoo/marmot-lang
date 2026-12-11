import { describe, expect, test } from "bun:test";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { runInitCommand } from "../../src/cli/commands/init.ts";
import { createProgram } from "../../src/cli/index.ts";
import { MmxDocumentSchema, TopLevelStepSchema } from "../../src/ir/schema.ts";

const ROOT = resolve(import.meta.dir, "../..");

function readRoot(rel: string): string {
  return readFileSync(resolve(ROOT, rel), "utf8");
}

const STEP_OPS = [...TopLevelStepSchema.optionsMap.keys()].map(String).sort();
const DOC_KINDS = [...MmxDocumentSchema.optionsMap.keys()].map(String).sort();
const CLI_COMMANDS = createProgram()
  .commands.map((c) => c.name())
  .sort();

describe("Spec documents stay in sync with the code", () => {
  test("the code exposes the expected language surface", () => {
    expect(STEP_OPS.length).toBe(19);
    expect(DOC_KINDS).toEqual(["command", "endpoint", "fn", "job", "model", "type"]);
    expect(CLI_COMMANDS).toContain("compile");
  });

  for (const doc of ["docs/spec/01-mmx-ir-schema-and-samples.md", "docs/mmx-ir-reference.md"]) {
    test(`${doc} documents every step op and document kind`, () => {
      const text = readRoot(doc);
      for (const op of STEP_OPS) {
        expect(text).toContain(`\`${op}\``);
      }
      for (const kind of DOC_KINDS) {
        expect(text).toContain(`"${kind}"`);
      }
    });
  }

  for (const doc of ["docs/spec/00-project-design.md", "docs/cli-reference.md"]) {
    test(`${doc} documents every mmx CLI command`, () => {
      const text = readRoot(doc);
      for (const cmd of CLI_COMMANDS) {
        expect(text).toContain(`mmx ${cmd}`);
      }
    });
  }

  test("the design doc describes MarmotLang as a general-purpose language with explicit limits", () => {
    const text = readRoot("docs/spec/00-project-design.md");
    expect(text).toContain("범용");
    expect(text).toContain("범용의 범위와 한계");
  });

  test("`mmx init` scaffolds general-purpose folders and an authoring guide listing every op", async () => {
    const dir = mkdtempSync(join(tmpdir(), "mmx-init-gp-"));
    try {
      expect(await runInitCommand(dir, { name: "gp_app" })).toBe(0);
      expect(existsSync(join(dir, "ir/fns"))).toBe(true);
      expect(existsSync(join(dir, "ir/commands"))).toBe(true);
      const skill = readFileSync(join(dir, ".agents/skills/marmot-author/SKILL.md"), "utf8");
      for (const op of STEP_OPS) {
        expect(skill).toContain(`\`${op}\``);
      }
      for (const kind of DOC_KINDS) {
        expect(skill).toContain(`\`${kind}\``);
      }
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});
