import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { buildMinimalKindSchema } from "../../ir/json-schema.ts";
import { loadMmxProject, normalizePosixPath } from "../../ir/loader.ts";
import type { ModelDocument, TypeRef } from "../../ir/schema.ts";
import {
  buildProjectDepGraph,
  computeImpactedEndpoints,
  detectGitChangedFiles,
} from "../../verifier/dep-graph.ts";

export interface PromptBundleOptions {
  projectDir?: string;
  scope: string;
  errorLog?: string;
  task?: string;
  withExamples?: boolean;
  changed?: boolean;
}

export interface PromptBundleResult {
  text: string;
  estimatedTokens: number;
}

function inferKindFromScope(scope: string, rawJson: unknown): "model" | "endpoint" | "job" {
  if (typeof rawJson === "object" && rawJson !== null && "kind" in rawJson) {
    const kind = (rawJson as { kind?: unknown }).kind;
    if (kind === "model" || kind === "endpoint" || kind === "job") {
      return kind;
    }
  }
  const normalized = normalizePosixPath(scope);
  if (normalized.includes("/models/")) {
    return "model";
  }
  if (normalized.includes("/jobs/")) {
    return "job";
  }
  return "endpoint";
}

function summarizeTypeRef(t: TypeRef): string {
  const base =
    t.type === "decimal"
      ? `decimal(${t.precision ?? 18},${t.scale ?? 2})`
      : t.type === "enum"
        ? `enum(${t.values.join("|")})`
        : t.type;
  return t.nullable ? `${base}?` : base;
}

function summarizeModel(relPath: string, model: ModelDocument): string {
  const lines: string[] = [`Model: ${relPath} (domain: ${model.domain})`];
  if (model.env && model.env.length > 0) {
    lines.push(`  Env: ${model.env.map((e) => `${e.name}:${e.type}`).join(", ")}`);
  }
  if (model.capabilities && model.capabilities.length > 0) {
    lines.push(
      `  Capabilities: ${model.capabilities.map((c) => `${c.id}(${c.type}, $env:${c.url.$env})`).join(", ")}`,
    );
  }
  if (model.errors && model.errors.length > 0) {
    lines.push(`  Errors: ${model.errors.map((e) => `${e.code}[${e.http_status}]`).join(", ")}`);
  }
  if (model.tables && model.tables.length > 0) {
    lines.push("  Tables:");
    for (const tbl of model.tables) {
      const cols = Object.entries(tbl.columns)
        .map(([col, def]) => `${col}:${summarizeTypeRef(def)}`)
        .join(", ");
      lines.push(`    - ${tbl.id} { ${cols} }`);
    }
  }
  return lines.join("\n");
}

export async function buildPromptBundle(options: PromptBundleOptions): Promise<PromptBundleResult> {
  const rootDir = resolve(process.cwd(), options.projectDir ?? ".");
  const scopePosix = normalizePosixPath(options.scope);
  const scopeAbs = resolve(rootDir, scopePosix);

  let rawText = "";
  let rawJson: unknown = null;
  if (existsSync(scopeAbs)) {
    rawText = readFileSync(scopeAbs, "utf8");
    try {
      rawJson = JSON.parse(rawText) as unknown;
    } catch {
      rawJson = null;
    }
  }

  const kind = inferKindFromScope(scopePosix, rawJson);
  const minimalSchema = buildMinimalKindSchema(kind);

  const project = await loadMmxProject(rootDir);
  const targetLoaded = project.files.get(scopePosix);
  const usesList = targetLoaded?.resolvedUses ?? [];

  const modelSummaries: string[] = [];
  for (const depPath of usesList) {
    const depFile = project.files.get(depPath);
    if (depFile?.document?.kind === "model") {
      modelSummaries.push(summarizeModel(depPath, depFile.document));
    }
  }
  if (modelSummaries.length === 0) {
    for (const [relPath, file] of project.files.entries()) {
      if (file.document?.kind === "model") {
        modelSummaries.push(summarizeModel(relPath, file.document));
      }
    }
  }

  const sections: string[] = [
    `# MMX-IR v0.1 Prompt Context (scope: ${scopePosix}, kind: ${kind})`,
    "",
    "## Minimal JSON Schema (Compact)",
    "```json",
    JSON.stringify(minimalSchema),
    "```",
  ];

  if (options.task) {
    sections.push("", "## Authoring Task", options.task.trim());
  }

  if (options.changed) {
    const graph = buildProjectDepGraph(project);
    const changedFiles = detectGitChangedFiles(project.rootDir);
    const impacted = computeImpactedEndpoints(graph, changedFiles);
    if (changedFiles.length > 0 || impacted.length > 0) {
      sections.push(
        "",
        "## Git Impact Scope",
        `- Changed files: ${changedFiles.join(", ") || "none"}`,
        `- Impacted endpoints: ${impacted.join(", ") || "none"}`,
      );
    }
  }

  if (options.withExamples) {
    sections.push(
      "",
      "## Authoring Rules & Examples",
      "- Decimal expressions: use `dec.gte(steps.wallet.balance, '0.01')` and `dec.sub(steps.wallet.balance, steps.cost, 4)` (never JS `+`/`-`/`*`/`/` on decimals).",
      '- Secret references: declare in model `env[]`, then use `{ "$env": "KEY" }` or `` "`Bearer ${env.KEY}`" `` in `http_call.headers`.',
      "- Containers: `transaction` and `parallel` cannot nest (`MMX-E008`), and `http_call` cannot sit inside `transaction` (`MMX-E009`).",
      "- Escape hatch: export pure synchronous TS function in `custom/<module>.ts` (no `fetch`, `process`, `Bun`, `fs`, `drizzle-orm`, `any`, or `as`).",
      '- Minimal endpoint tail: end `steps[]` with `{ "id": "done", "op": "return", "status": 200, "body": { ... } }`.',
    );
  }

  if (modelSummaries.length > 0) {
    sections.push("", "## Linked Model Summaries", modelSummaries.join("\n"));
  }

  if (rawText.length > 0) {
    sections.push("", `## Current Target IR (${scopePosix})`, "```json", rawText.trim(), "```");
  }

  if (options.errorLog) {
    const errLogAbs = resolve(process.cwd(), options.errorLog);
    if (existsSync(errLogAbs)) {
      const errContent = readFileSync(errLogAbs, "utf8").trim();
      sections.push("", "## Previous Diagnostics", "```json", errContent, "```");
    }
  }

  const text = `${sections.join("\n")}\n`;
  const estimatedTokens = Math.ceil(text.length / 4);
  return { text, estimatedTokens };
}

export async function runPromptCommand(options: PromptBundleOptions): Promise<number> {
  const result = await buildPromptBundle(options);
  process.stdout.write(result.text);
  process.stderr.write(`[mmx prompt] estimated tokens: ~${result.estimatedTokens}\n`);
  return 0;
}
