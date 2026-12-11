import { describe, expect, test } from "bun:test";
import { buildPromptBundle } from "../../src/cli/commands/prompt.ts";
import { type MinimalKindSchemaOptions, buildMinimalKindSchema } from "../../src/ir/json-schema.ts";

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

// zod-to-json-schema writes repeated union members as refs by position
// (`#/definitions/LeafStep/anyOf/16`). Pruning variants used to leave those refs unchanged, so
// they pointed past the end of the array or at a different op.
type Json = null | boolean | number | string | Json[] | { [key: string]: Json };

function resolvePointer(root: Json, ref: string): Json | undefined {
  let node: Json | undefined = root;
  for (const seg of ref.replace(/^#\//, "").split("/")) {
    if (Array.isArray(node)) {
      node = node[Number(seg)];
    } else if (typeof node === "object" && node !== null) {
      node = node[seg];
    } else {
      return undefined;
    }
  }
  return node;
}

function collectRefs(node: Json, out: string[]): void {
  if (Array.isArray(node)) {
    for (const item of node) {
      collectRefs(item, out);
    }
  } else if (typeof node === "object" && node !== null) {
    for (const [key, value] of Object.entries(node)) {
      if (key === "$ref" && typeof value === "string") {
        out.push(value);
      } else {
        collectRefs(value, out);
      }
    }
  }
}

/** The `op` of every member of a definition's `anyOf`, following refs. */
function unionOps(root: Json, defName: string): string[] {
  const def = resolvePointer(root, `#/definitions/${defName}`);
  const members = typeof def === "object" && def !== null && !Array.isArray(def) ? def.anyOf : [];
  const ops: string[] = [];
  for (const member of Array.isArray(members) ? members : []) {
    let node: Json | undefined = member;
    for (let hops = 0; hops < 10; hops += 1) {
      const ref =
        typeof node === "object" && node !== null && !Array.isArray(node) ? node.$ref : undefined;
      if (typeof ref !== "string") {
        break;
      }
      node = resolvePointer(root, ref);
    }
    const props =
      typeof node === "object" && node !== null && !Array.isArray(node)
        ? node.properties
        : undefined;
    const op =
      typeof props === "object" && props !== null && !Array.isArray(props) ? props.op : undefined;
    const tag = typeof op === "object" && op !== null && !Array.isArray(op) ? op.const : undefined;
    ops.push(typeof tag === "string" ? tag : "?");
  }
  return ops;
}

describe("pruned prompt schemas keep every ref valid", () => {
  const FS_OPS = ["fs_read", "fs_write", "fs_list", "fs_exists", "fs_delete"];
  const cases: [string, MinimalKindSchemaOptions][] = [
    ["nothing pruned", {}],
    ["fs ops", { excludeOps: FS_OPS }],
    [
      "fs ops and call",
      {
        excludeOps: [...FS_OPS, "call"],
        excludeOpFields: { map: ["fn", "args"], reduce: ["fn", "args"] },
      },
    ],
    ["fs ops, call, ref", { excludeOps: [...FS_OPS, "call"], excludeTypeRefs: ["ref"] }],
    ["type refs only", { excludeTypeRefs: ["ref", "json_any", "map"] }],
  ];
  for (const kind of ["endpoint", "job", "fn", "command", "type", "model"] as const) {
    for (const [label, options] of cases) {
      test(`${kind}: ${label}`, () => {
        const root: Json = JSON.parse(JSON.stringify(buildMinimalKindSchema(kind, options)));
        const refs: string[] = [];
        collectRefs(root, refs);
        expect(refs.filter((ref) => resolvePointer(root, ref) === undefined)).toEqual([]);
        if (kind === "model" || kind === "type") {
          return;
        }
        const leaf = unionOps(root, "LeafStep");
        const top = unionOps(root, "TopLevelStep");
        expect(new Set(leaf).size).toBe(leaf.length);
        expect(new Set(top).size).toBe(top.length);
        expect([...top].sort()).toEqual([...leaf, "parallel", "transaction"].sort());
        for (const op of options.excludeOps ?? []) {
          expect(top).not.toContain(op);
        }
      });
    }
  }
});
