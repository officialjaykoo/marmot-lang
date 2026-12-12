import { describe, expect, test } from "bun:test";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { recordBenchmarkTrial, summarizeAiTrials } from "../../benchmarks/record-trial.ts";
import { runInitCommand } from "../../src/cli/commands/init.ts";

const ROOT = resolve(import.meta.dir, "../..");

function readRoot(rel: string): string {
  return readFileSync(resolve(ROOT, rel), "utf8");
}

// Vendor-specific agent product names that must not appear in agent-neutral guidance.
// Backticked identifiers are stripped first: Hard Constraint 1 names forbidden SDK packages (e.g. `@anthropic-ai/sdk`)
// and the neutrality section names the shim files (e.g. `CLAUDE.md`) on purpose.
// "cursor" is deliberately absent: it is a core DB pagination term in MMX-IR.
const VENDOR_NAMES = /\b(claude|antigravity|gemini|codex|copilot)\b/i;

function stripBacktickedIdentifiers(text: string): string {
  return text.replace(/`@?[a-z0-9._-]+(\/[a-z0-9._-]+)?`/gi, "");
}

describe("Agent-neutral development environment", () => {
  test("AGENTS.md is the single vendor-neutral rule source", () => {
    const agents = stripBacktickedIdentifiers(readRoot("AGENTS.md"));
    expect(agents).not.toMatch(VENDOR_NAMES);
    expect(agents).toContain("Hard Constraints");
    expect(agents).toContain("Standard Execution Loop");
  });

  test("CLAUDE.md is only a pointer that imports AGENTS.md", () => {
    const lines = readRoot("CLAUDE.md")
      .split(/\r?\n/)
      .map((l) => l.trim())
      .filter((l) => l.length > 0 && !l.startsWith("<!--"));
    expect(lines).toEqual(["@AGENTS.md"]);
  });

  test("no other tool-specific instruction file duplicates AGENTS.md", () => {
    // Other tools read AGENTS.md directly; tool-specific shims are not kept (docs/spec/08-redesign.md ch. 10).
    expect(existsSync(resolve(ROOT, "GEMINI.md"))).toBe(false);
  });
});

describe("Agent-independent verification gate", () => {
  test("`bun run check` runs the cargo checks, tsc, biome, and bun test in order and AGENTS.md points to it", () => {
    const pkg: unknown = JSON.parse(readRoot("package.json"));
    const scripts =
      typeof pkg === "object" && pkg !== null && "scripts" in pkg ? pkg.scripts : undefined;
    const check =
      typeof scripts === "object" && scripts !== null && "check" in scripts
        ? scripts.check
        : undefined;
    expect(check).toBe(
      "cargo fmt --check && cargo clippy --all-targets -q -- -D warnings && cargo build -q && cargo test -q && bunx tsc --noEmit && bunx biome check . && bun test",
    );
    expect(readRoot("AGENTS.md")).toContain("bun run check");
  });
});

describe("mmx init scaffolds agent-neutral guidance", () => {
  test("generated AGENTS.md links the authoring skill by path and no generated guide names a vendor", async () => {
    const dir = mkdtempSync(join(tmpdir(), "mmx-agent-neutral-"));
    try {
      expect(await runInitCommand(dir, { name: "neutral_app" })).toBe(0);
      const agents = readFileSync(join(dir, "AGENTS.md"), "utf8");
      const skill = readFileSync(join(dir, ".agents/skills/marmot-author/SKILL.md"), "utf8");
      expect(agents).toContain(".agents/skills/marmot-author/SKILL.md");
      expect(stripBacktickedIdentifiers(agents)).not.toMatch(VENDOR_NAMES);
      expect(stripBacktickedIdentifiers(skill)).not.toMatch(VENDOR_NAMES);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});

describe("Benchmark trials record which coding agent ran them", () => {
  test("optional `agent` field is persisted and aggregated per group+agent; legacy rows stay valid", () => {
    const dir = mkdtempSync(join(tmpdir(), "mmx-agent-trials-"));
    try {
      const jsonlPath = join(dir, "ai_trials.jsonl");
      const mdPath = join(dir, "ai_trials_summary.md");
      const base = { group: "C", scenario: 1, human_interventions: 0, regressed: false } as const;
      recordBenchmarkTrial(jsonlPath, {
        ...base,
        pass_at_1: true,
        repair_rounds: 0,
        agent: "agent-a/model-1",
      });
      recordBenchmarkTrial(jsonlPath, {
        ...base,
        pass_at_1: false,
        repair_rounds: 2,
        agent: "agent-b/model-2",
      });
      recordBenchmarkTrial(jsonlPath, { ...base, pass_at_1: true, repair_rounds: 1 });

      expect(readFileSync(jsonlPath, "utf8")).toContain('"agent":"agent-a/model-1"');

      const summary = summarizeAiTrials(jsonlPath, mdPath);
      expect(summary.totalTrials).toBe(3);
      expect(summary.byGroup.C?.count).toBe(3);
      expect(summary.byGroupAgent["C:agent-a/model-1"]?.m1PassAt1Pct).toBe(100);
      expect(summary.byGroupAgent["C:agent-b/model-2"]?.m2AvgRepairRounds).toBe(2);
      expect(Object.keys(summary.byGroupAgent)).toEqual(["C:agent-a/model-1", "C:agent-b/model-2"]);
      expect(readFileSync(mdPath, "utf8")).toContain("| C | agent-b/model-2 | 1 | 0% |");
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});

describe("Spec documents are plain Markdown addressed to any agent", () => {
  const specs = [
    "docs/spec/01-mmx-ir-schema-and-samples.md",
    "docs/spec/02-cli-verifier-transpiler-design.md",
    "docs/spec/03-benchmark-protocol.md",
    "docs/spec/04-dev-execution-guide-and-checklist.md",
    "docs/spec/05-general-purpose-extension.md",
  ];
  for (const spec of specs) {
    test(`${spec} names no specific agent product`, () => {
      expect(stripBacktickedIdentifiers(readRoot(spec))).not.toMatch(VENDOR_NAMES);
    });
  }

  test("AGENTS.md points agents to the Markdown specs, not .docx", () => {
    const agents = readRoot("AGENTS.md");
    expect(agents).toContain("docs/spec/");
    expect(agents).not.toContain(".docx");
  });
});
