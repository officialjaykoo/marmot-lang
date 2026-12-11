import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { type MmxDocumentKind, buildMinimalKindSchema } from "../../ir/json-schema.ts";
import { loadMmxProject, normalizePosixPath } from "../../ir/loader.ts";
import { namespaceOf, qualifiedName } from "../../ir/namespaces.ts";
import { compareCodePoints } from "../../ir/ordering.ts";
import type { FnDocument, ModelDocument, TypeRef } from "../../ir/schema.ts";
import { buildProjectDepGraph, computeImpactedEndpoints } from "../../verifier/dep-graph.ts";
import { detectGitChangedFiles } from "../../verifier/git-changes.ts";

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

const KIND_FOLDERS: ReadonlyArray<readonly [string, MmxDocumentKind]> = [
  ["models/", "model"],
  ["jobs/", "job"],
  ["fns/", "fn"],
  ["commands/", "command"],
  ["types/", "type"],
  ["endpoints/", "endpoint"],
];

function isDocumentKind(value: unknown): value is MmxDocumentKind {
  return KIND_FOLDERS.some(([, kind]) => kind === value);
}

function inferKindFromScope(scope: string, rawJson: unknown): MmxDocumentKind {
  if (typeof rawJson === "object" && rawJson !== null && "kind" in rawJson) {
    const kind = (rawJson as { kind?: unknown }).kind;
    if (isDocumentKind(kind)) {
      return kind;
    }
  }
  const normalized = `/${normalizePosixPath(scope)}`;
  for (const [folder, kind] of KIND_FOLDERS) {
    if (normalized.includes(`/${folder}`)) {
      return kind;
    }
  }
  return "endpoint";
}

function summarizeTypeRef(t: TypeRef): string {
  const base =
    t.type === "decimal"
      ? `decimal(${t.precision ?? 18},${t.scale ?? 2})`
      : t.type === "enum"
        ? `enum(${t.values.join("|")})`
        : t.type === "array"
          ? `array<${summarizeTypeRef(t.items)}>`
          : t.type === "ref"
            ? t.name
            : t.type === "map"
              ? `map<${summarizeTypeRef(t.values)}>`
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

function summarizeFn({ name, doc: fn }: { name: string; doc: FnDocument }): string {
  const params = Object.entries(fn.input)
    .map(([name, def]) => `${name}: ${summarizeTypeRef(def)}`)
    .join(", ");
  const description = fn.description ? ` — ${fn.description}` : "";
  return `- ${name}(${params}) -> ${summarizeTypeRef(fn.output)}${description}`;
}

type LoadedProject = Awaited<ReturnType<typeof loadMmxProject>>;

/** Fn modules the scope may `call`: every fn except the scope itself (self-calls are recursion, `MMX-E013`). */
/** The fns the target may call, by qualified name; `export: false` fns only in their namespace (M15). */
function callableFns(
  project: LoadedProject,
  scopePosix: string,
): { name: string; doc: FnDocument }[] {
  const fns: { name: string; doc: FnDocument }[] = [];
  for (const [relPath, file] of project.files.entries()) {
    const doc = file.document;
    if (doc?.kind !== "fn" || relPath === scopePosix) {
      continue;
    }
    if (doc.export === false && namespaceOf(relPath) !== namespaceOf(scopePosix)) {
      continue;
    }
    fns.push({ name: qualifiedName(relPath, doc.id), doc });
  }
  return fns.sort((a, b) => compareCodePoints(a.name, b.name));
}

/** Ops whose prerequisites the project lacks: `fs_*` need an `fs` capability, `call` needs another `kind: "fn"` module. */
function unusableOps(project: LoadedProject, hasCallableFn: boolean): string[] {
  let hasFsCapability = false;
  for (const file of project.files.values()) {
    const doc = file.document;
    if (doc?.kind === "model" && doc.capabilities?.some((c) => c.type === "fs")) {
      hasFsCapability = true;
    }
  }
  return [
    ...(hasFsCapability ? [] : ["fs_read", "fs_write", "fs_list", "fs_exists", "fs_delete"]),
    ...(hasCallableFn ? [] : ["call"]),
  ];
}

function hasTypeDocs(project: LoadedProject): boolean {
  return [...project.files.values()].some((file) => file.document?.kind === "type");
}

const RETURN_TAIL_RULES: Record<MmxDocumentKind, string> = {
  model: "- Models have no `steps[]`: declare `env`, `capabilities`, `errors`, and `tables` only.",
  endpoint:
    '- Minimal endpoint tail: end `steps[]` with `{ "id": "done", "op": "return", "status": 200, "body": { ... } }`.',
  job: "- Jobs need no `return`: each source row runs `steps[]`; declare `trigger`, `source`, `concurrency`, `retry`, and `dlq`.",
  fn: '- Minimal fn tail: end `steps[]` with `{ "id": "done", "op": "return", "value": "steps.<id>" }` (or `body`); no `status`.',
  command:
    '- Minimal command tail: end `steps[]` with `{ "id": "done", "op": "return", "exit_code": 0, "body": { ... } }` (`exit_code` 0..255, default 0).',
  type: '- Types have no `steps[]`: declare `fields` (a record) or `tag` + `variants` (a tagged sum type); refer to other types with `{ "type": "ref", "name": "<id>" }`, never in a cycle.',
};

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
  const project = await loadMmxProject(rootDir);
  const fns = kind === "model" ? [] : callableFns(project, scopePosix);
  const minimalSchema = buildMinimalKindSchema(kind, {
    excludeOps: unusableOps(project, fns.length > 0),
    // Without a callable fn, the fn-bodied forms of map/reduce (M12) are unusable as well.
    ...(fns.length > 0 ? {} : { excludeOpFields: { map: ["fn", "args"], reduce: ["fn", "args"] } }),
    // M13/M14: named types exist only with `type` documents; model columns take no ref, json_any or map.
    excludeTypeRefs:
      kind === "model" ? ["ref", "json_any", "map"] : hasTypeDocs(project) ? [] : ["ref"],
  });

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
      RETURN_TAIL_RULES[kind],
    );
  }

  if (modelSummaries.length > 0) {
    sections.push("", "## Linked Model Summaries", modelSummaries.join("\n"));
  }

  if (fns.length > 0) {
    sections.push(
      "",
      "## Callable Fns",
      'Use `{ "op": "call", "fn": "<id>", "args": { ... } }` and link the fn file in `uses`.',
      ...fns.map(summarizeFn),
    );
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
