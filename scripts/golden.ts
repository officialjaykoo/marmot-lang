// Golden output collector (docs/spec/06-self-hosting.md S0.4).
// `bun run golden:update` rewrites tests/golden/manifest.json; tests/golden/golden.test.ts compares against it.
import { createHash } from "node:crypto";
import {
  cpSync,
  existsSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join, relative, resolve } from "node:path";
import { buildPromptBundle } from "../src/cli/commands/prompt.ts";
import { buildProject } from "../src/transpiler/index.ts";
import { formatVerifyReport } from "../src/verifier/diagnostics.ts";
import { verifyProject } from "../src/verifier/index.ts";

const REPO_ROOT = resolve(import.meta.dir, "..");
const FIXTURES_DIR = join(REPO_ROOT, "fixtures");
export const GOLDEN_MANIFEST_PATH = join(REPO_ROOT, "tests/golden/manifest.json");

type JsonValue = null | boolean | number | string | JsonValue[] | { [key: string]: JsonValue };
type PathKey = string | number;

function isJsonObject(value: JsonValue | undefined): value is { [key: string]: JsonValue } {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function parseJson(text: string): JsonValue {
  const value: JsonValue = JSON.parse(text);
  return value;
}

function sha256(content: string | Buffer): string {
  return createHash("sha256").update(content).digest("hex");
}

function byCodePoint(a: string, b: string): number {
  if (a < b) {
    return -1;
  }
  return a > b ? 1 : 0;
}

function listFiles(dir: string, root: string, acc: string[]): void {
  if (!existsSync(dir)) {
    return;
  }
  for (const name of readdirSync(dir).sort(byCodePoint)) {
    const full = join(dir, name);
    if (statSync(full).isDirectory()) {
      listFiles(full, root, acc);
    } else {
      acc.push(relative(root, full).replace(/\\/g, "/"));
    }
  }
}

// Expression fields of a step, and step fields whose values are maps of expressions.
const EXPR_KEYS = [
  "condition",
  "when",
  "value",
  "expr",
  "items",
  "initial",
  "path",
  "content",
  "raw_body",
  "body_base64",
  "filter",
  "limit",
];
const EXPR_MAP_KEYS = ["args", "body", "headers", "set", "values", "where"];

function collectExprSites(node: JsonValue, path: PathKey[], acc: PathKey[][]): void {
  if (Array.isArray(node)) {
    node.forEach((child, index) => collectExprSites(child, [...path, index], acc));
    return;
  }
  if (!isJsonObject(node)) {
    return;
  }
  const isStep = typeof node.op === "string";
  for (const [key, value] of Object.entries(node)) {
    if (isStep && EXPR_KEYS.includes(key) && typeof value === "string") {
      acc.push([...path, key]);
    } else if (isStep && EXPR_MAP_KEYS.includes(key) && isJsonObject(value)) {
      for (const [subKey, subValue] of Object.entries(value)) {
        if (typeof subValue === "string") {
          acc.push([...path, key, subKey]);
        }
      }
    } else {
      collectExprSites(value, [...path, key], acc);
    }
  }
}

function getAt(root: JsonValue, path: PathKey[]): JsonValue | undefined {
  let current: JsonValue | undefined = root;
  for (const key of path) {
    if (Array.isArray(current) && typeof key === "number") {
      current = current[key];
    } else if (isJsonObject(current) && typeof key === "string") {
      current = current[key];
    } else {
      return undefined;
    }
  }
  return current;
}

function withValueAt(root: JsonValue, path: PathKey[], value: JsonValue): string {
  const clone = parseJson(JSON.stringify(root));
  const parent = getAt(clone, path.slice(0, -1));
  const last = path[path.length - 1];
  if (Array.isArray(parent) && typeof last === "number") {
    parent[last] = value;
  } else if (isJsonObject(parent) && typeof last === "string") {
    parent[last] = value;
  } else {
    throw new Error(`Cannot set value at ${path.join(".")}`);
  }
  return JSON.stringify(clone, null, 2);
}

const EXPR_MUTANTS: ReadonlyArray<readonly [string, (expr: string) => string]> = [
  ["missing_ref", (e) => `(${e}) + steps.zz_missing_ref`],
  ["semicolon", (e) => `${e}; 1`],
  ["eval", (e) => `eval(${e})`],
  ["float_mul", (e) => `${e} * 1.5`],
  ["dangling_op", (e) => `${e} ===`],
];

function mutationCases(original: string): [string, string][] {
  const doc = parseJson(original);
  const cases: [string, string][] = [
    ["invalid_json", original.slice(0, Math.floor(original.length / 2))],
    ["bad_kind", withValueAt(doc, ["kind"], "bogus_kind")],
    ["bad_id", withValueAt(doc, ["id"], "Bad-Id")],
  ];
  const sites: PathKey[][] = [];
  collectExprSites(doc, [], sites);
  for (const site of sites) {
    const base = getAt(doc, site);
    if (typeof base !== "string") {
      continue;
    }
    for (const [name, mutate] of EXPR_MUTANTS) {
      cases.push([`${site.join(".")}:${name}`, withValueAt(doc, site, mutate(base))]);
    }
    const lastKey = site[site.length - 1];
    if (typeof lastKey === "string" && EXPR_KEYS.includes(lastKey) && lastKey !== "when") {
      const stepPath = site.slice(0, -1);
      cases.push([
        `${stepPath.join(".")}.op:bogus_op`,
        withValueAt(doc, [...stepPath, "op"], "bogus_op"),
      ]);
    }
  }
  return cases;
}

async function collectFixture(
  fixture: string,
  workDir: string,
  out: Map<string, string>,
): Promise<void> {
  cpSync(join(FIXTURES_DIR, fixture), workDir, { recursive: true });

  const report = await verifyProject(workDir);
  out.set(`${fixture}/verify.json`, sha256(formatVerifyReport(report, "json")));

  const irFiles: string[] = [];
  listFiles(join(workDir, "ir"), workDir, irFiles);
  for (const rel of irFiles) {
    const bundle = await buildPromptBundle({ projectDir: workDir, scope: rel, withExamples: true });
    out.set(`${fixture}/prompt/${rel}`, sha256(`${bundle.estimatedTokens}\n${bundle.text}`));
  }

  for (const rel of irFiles) {
    const abs = join(workDir, rel);
    const original = readFileSync(abs, "utf8");
    const lines: string[] = [];
    for (const [name, text] of mutationCases(original)) {
      writeFileSync(abs, text);
      const mutated = await verifyProject(workDir);
      lines.push(`${name}\t${formatVerifyReport(mutated, "json")}`);
    }
    writeFileSync(abs, original);
    out.set(`${fixture}/mutations/${rel}`, sha256(lines.join("\n")));
  }

  const result = await buildProject(workDir, { skipTypecheck: true });
  out.set(`${fixture}/build-exit`, sha256(String(result.exitCode)));
  const outputs: string[] = [];
  listFiles(join(workDir, "generated"), workDir, outputs);
  if (existsSync(join(workDir, "mmx.lock.json"))) {
    outputs.push("mmx.lock.json");
  }
  for (const rel of outputs) {
    out.set(`${fixture}/build/${rel}`, sha256(readFileSync(join(workDir, rel))));
  }
}

/** Collects `key -> sha256` for every golden output of every fixture, keys in code-point order. */
export async function collectGolden(): Promise<Map<string, string>> {
  const collected = new Map<string, string>();
  const tempRoot = mkdtempSync(join(tmpdir(), "mmx-golden-"));
  try {
    for (const fixture of readdirSync(FIXTURES_DIR).sort(byCodePoint)) {
      await collectFixture(fixture, join(tempRoot, fixture), collected);
    }
  } finally {
    rmSync(tempRoot, { recursive: true, force: true });
  }
  return new Map([...collected.entries()].sort(([a], [b]) => byCodePoint(a, b)));
}

if (import.meta.main) {
  const collected = await collectGolden();
  writeFileSync(
    GOLDEN_MANIFEST_PATH,
    `${JSON.stringify(Object.fromEntries(collected), null, 2)}\n`,
    "utf8",
  );
  console.log(`Wrote ${collected.size} golden entries to tests/golden/manifest.json`);
}
