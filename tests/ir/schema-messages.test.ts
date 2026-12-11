import { afterEach, describe, expect, test } from "bun:test";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { z } from "zod";
import { loadMmxProject } from "../../src/ir/loader.ts";
import { describeSchemaIssue, mmxSchemaErrorMap } from "../../src/ir/schema-messages.ts";

// S0.3 (docs/spec/06-self-hosting.md): MMX-E001 schema messages come from the compiler's own catalog
// (docs/spec/02 section 2.4), not from Zod's default English text.
function messagesOf(schema: z.ZodTypeAny, data: unknown): string[] {
  const parsed = schema.safeParse(data, { errorMap: mmxSchemaErrorMap });
  return parsed.success ? [] : parsed.error.issues.map((issue) => issue.message);
}

afterEach(() => {
  z.setErrorMap(z.defaultErrorMap);
});

describe("MMX-E001 schema message catalog (S0.3)", () => {
  test("produces the catalog text for every issue kind MMX-IR schemas can raise", () => {
    expect(messagesOf(z.object({ a: z.string() }).strict(), {})).toEqual(["Required"]);
    expect(messagesOf(z.string(), 3)).toEqual(["Expected string, received number"]);
    expect(messagesOf(z.number().int(), 1.5)).toEqual(["Expected integer, received float"]);
    expect(messagesOf(z.literal("0.1"), "0.2")).toEqual(['Invalid literal value, expected "0.1"']);
    expect(messagesOf(z.object({}).strict(), { b: 1, c: 2 })).toEqual([
      "Unrecognized key(s) in object: 'b', 'c'",
    ]);
    expect(messagesOf(z.union([z.string(), z.number()]), true)).toEqual(["Invalid input"]);
    expect(
      messagesOf(
        z.discriminatedUnion("op", [
          z.object({ op: z.literal("guard") }),
          z.object({ op: z.literal("let") }),
        ]),
        { op: "nope" },
      ),
    ).toEqual(["Invalid discriminator value. Expected 'guard' | 'let'"]);
    expect(messagesOf(z.enum(["GET", "POST"]), "PUT")).toEqual([
      "Invalid enum value. Expected 'GET' | 'POST', received 'PUT'",
    ]);
    expect(messagesOf(z.string().regex(/^a$/), "b")).toEqual(["Invalid"]);
    expect(messagesOf(z.string().min(2), "a")).toEqual([
      "String must contain at least 2 character(s)",
    ]);
    expect(messagesOf(z.string().max(1), "ab")).toEqual([
      "String must contain at most 1 character(s)",
    ]);
    expect(messagesOf(z.array(z.string()).min(1), [])).toEqual([
      "Array must contain at least 1 element(s)",
    ]);
    expect(messagesOf(z.number().positive(), 0)).toEqual(["Number must be greater than 0"]);
    expect(messagesOf(z.number().nonnegative(), -1)).toEqual([
      "Number must be greater than or equal to 0",
    ]);
    expect(messagesOf(z.number().max(599), 600)).toEqual([
      "Number must be less than or equal to 599",
    ]);
  });

  test("custom messages declared in the schema are kept as written", () => {
    expect(messagesOf(z.string().regex(/^a$/, { message: "ID must match ^a$" }), "b")).toEqual([
      "ID must match ^a$",
    ]);
  });

  test("describeSchemaIssue does not depend on Zod's default text", () => {
    expect(
      describeSchemaIssue({
        code: "invalid_type",
        expected: "string",
        received: "undefined",
        path: [],
      }),
    ).toBe("Required");
  });

  test("loader messages stay the same even if Zod's global messages change", async () => {
    z.setErrorMap(() => ({ message: "ZOD-GLOBAL-TEXT" }));
    const dir = mkdtempSync(join(tmpdir(), "mmx-schema-msg-"));
    try {
      mkdirSync(join(dir, "ir/models"), { recursive: true });
      writeFileSync(
        join(dir, "ir/models/m.mmx.json"),
        JSON.stringify({ schema_version: "0.1", kind: "model", id: "m1", domain: 3 }),
      );
      const project = await loadMmxProject(dir);
      const issues = project.files.get("ir/models/m.mmx.json")?.schemaIssues ?? [];
      expect(issues.length).toBeGreaterThan(0);
      for (const issue of issues) {
        expect(issue.message).not.toBe("ZOD-GLOBAL-TEXT");
      }
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});
