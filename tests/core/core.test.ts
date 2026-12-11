import { describe, expect, test } from "bun:test";
import { cpSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, relative, resolve } from "node:path";
import * as ts from "typescript";
import { type ProjectSource, compileProject } from "../../src/core/index.ts";
import { buildProject } from "../../src/transpiler/index.ts";

// S0.1 (docs/spec/06-self-hosting.md): the compiler core is a pure function of the project's text
// files. The driver reads and writes files and runs external tools; the core never does.
const SRC_DIR = resolve(import.meta.dir, "../../src");
const FIXTURES_DIR = resolve(import.meta.dir, "../../fixtures");

const FORBIDDEN_MODULES = [
  "node:fs",
  "node:fs/promises",
  "node:os",
  "node:path",
  "node:child_process",
  "bun",
  "commander",
];

interface ModuleScan {
  runtimeImports: string[];
  hostGlobals: string[];
}

/**
 * Parses a module with the TypeScript parser: runtime (non-type) import/export specifiers, and
 * real references to the `Bun` or `process` globals. Text inside strings and templates (emitted
 * code) is not code of the compiler, so it is not counted.
 */
function scanModule(file: string): ModuleScan {
  const sf = ts.createSourceFile(file, readFileSync(file, "utf8"), ts.ScriptTarget.Latest, true);
  const runtimeImports: string[] = [];
  for (const statement of sf.statements) {
    if (
      ts.isImportDeclaration(statement) &&
      !statement.importClause?.isTypeOnly &&
      ts.isStringLiteral(statement.moduleSpecifier)
    ) {
      runtimeImports.push(statement.moduleSpecifier.text);
    } else if (
      ts.isExportDeclaration(statement) &&
      !statement.isTypeOnly &&
      statement.moduleSpecifier &&
      ts.isStringLiteral(statement.moduleSpecifier)
    ) {
      runtimeImports.push(statement.moduleSpecifier.text);
    }
  }
  const hostGlobals: string[] = [];
  const visit = (node: ts.Node): void => {
    if (ts.isIdentifier(node) && (node.text === "Bun" || node.text === "process")) {
      const parent = node.parent;
      const isPropertyName =
        (ts.isPropertyAccessExpression(parent) && parent.name === node) ||
        (ts.isPropertyAssignment(parent) && parent.name === node);
      if (!isPropertyName) {
        const { line } = sf.getLineAndCharacterOfPosition(node.getStart(sf));
        hostGlobals.push(`${line + 1}:${node.text}`);
      }
    }
    ts.forEachChild(node, visit);
  };
  visit(sf);
  return { runtimeImports, hostGlobals };
}

function listFiles(dir: string, root: string, acc: Map<string, string>): void {
  for (const name of readdirSync(dir)) {
    const full = join(dir, name);
    if (statSync(full).isDirectory()) {
      listFiles(full, root, acc);
    } else {
      acc.set(relative(root, full).replace(/\\/g, "/"), readFileSync(full, "utf8"));
    }
  }
}

/** Builds a ProjectSource by hand, the way any driver (or a self-hosted one) would. */
function sourceOf(fixture: string): ProjectSource {
  const root = join(FIXTURES_DIR, fixture);
  const files = new Map<string, string>();
  listFiles(root, root, files);
  const irPaths = [...files.keys()].filter((p) => p.endsWith(".mmx.json")).sort();
  return { rootDir: root, irPaths, files, existingPaths: new Set(files.keys()) };
}

describe("compiler core (S0.1)", () => {
  test("the core's import graph uses no file system, process, or Bun APIs", () => {
    const visited = new Set<string>();
    const offenders: string[] = [];
    const visit = (file: string): void => {
      if (visited.has(file)) {
        return;
      }
      visited.add(file);
      const rel = relative(SRC_DIR, file).replace(/\\/g, "/");
      const scan = scanModule(file);
      for (const spec of scan.runtimeImports) {
        if (spec.startsWith(".")) {
          visit(resolve(dirname(file), spec));
        } else if (FORBIDDEN_MODULES.includes(spec)) {
          offenders.push(`${rel} imports ${spec}`);
        }
      }
      for (const use of scan.hostGlobals) {
        offenders.push(`${rel}:${use}`);
      }
    };
    visit(join(SRC_DIR, "core/index.ts"));
    expect(visited.size).toBeGreaterThan(10);
    expect(offenders).toEqual([]);
  });

  test("compiles an in-memory project to exactly the files buildProject writes", async () => {
    const result = compileProject(sourceOf("scenario11_general_purpose"), {});
    expect(result.exitCode).toBe(0);

    const work = mkdtempSync(join(tmpdir(), "mmx-core-"));
    try {
      cpSync(join(FIXTURES_DIR, "scenario11_general_purpose"), work, { recursive: true });
      const built = await buildProject(work, { skipTypecheck: true });
      expect(built.exitCode).toBe(0);
      const written = new Map<string, string>();
      listFiles(join(work, "generated"), work, written);
      written.set("mmx.lock.json", readFileSync(join(work, "mmx.lock.json"), "utf8"));

      const fromCore = new Map(result.outputs.map((file) => [file.relPath, file.content]));
      fromCore.set("mmx.lock.json", result.lockfileText ?? "");
      expect([...fromCore.keys()].sort()).toEqual([...written.keys()].sort());
      for (const [path, content] of written) {
        expect(fromCore.get(path)).toBe(content);
      }
    } finally {
      rmSync(work, { recursive: true, force: true });
    }
  });

  test("returns exit code 2 with the verify report when verification fails", () => {
    const source = sourceOf("scenario1_transfer");
    const files = new Map(source.files);
    files.set(
      "ir/endpoints/transfer_funds.mmx.json",
      (files.get("ir/endpoints/transfer_funds.mmx.json") ?? "").replace(
        "input.body.from_account_id !== input.body.to_account_id",
        "eval(1)",
      ),
    );
    const result = compileProject({ ...source, files }, {});
    expect(result.exitCode).toBe(2);
    expect(result.report.ok).toBe(false);
    expect(result.outputs).toEqual([]);
  });

  test("returns exit code 5 when the lockfile is missing under --frozen-lockfile", () => {
    const result = compileProject(sourceOf("scenario1_transfer"), { frozenLockfile: true });
    expect(result.exitCode).toBe(5);
    expect(result.errorMessage).toBe("mmx.lock.json is missing under --frozen-lockfile.");
  });
});
