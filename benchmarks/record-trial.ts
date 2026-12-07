import { appendFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { parseArgs } from "node:util";
import { z } from "zod";

export const TrialRecordSchema = z.object({
  group: z.enum(["A1", "A2", "B", "C"]),
  scenario: z.number().int().min(1).max(6),
  pass_at_1: z.boolean(),
  repair_rounds: z.number().int().min(0),
  human_interventions: z.number().int().min(0),
  regressed: z.boolean(),
  notes: z.string().optional(),
});

export type TrialRecord = z.infer<typeof TrialRecordSchema>;

export interface GroupTrialStats {
  readonly count: number;
  readonly m1PassAt1Pct: number;
  readonly m2AvgRepairRounds: number;
  readonly m3AvgHumanInterventions: number;
  readonly m4RegressionRatePct: number;
}

export interface TrialSummary {
  readonly totalTrials: number;
  readonly byGroup: Partial<Record<TrialRecord["group"], GroupTrialStats>>;
}

export function recordBenchmarkTrial(jsonlPath: string, entry: TrialRecord): void {
  const validated = TrialRecordSchema.parse(entry);
  mkdirSync(dirname(jsonlPath), { recursive: true });
  appendFileSync(jsonlPath, `${JSON.stringify(validated)}\n`, "utf8");
}

export function summarizeAiTrials(jsonlPath: string, summaryMdPath?: string): TrialSummary {
  if (!existsSync(jsonlPath)) {
    return { totalTrials: 0, byGroup: {} };
  }
  const lines = readFileSync(jsonlPath, "utf8")
    .split(/\r?\n/)
    .filter((l) => l.trim().length > 0);
  const buckets = new Map<TrialRecord["group"], TrialRecord[]>();

  let totalTrials = 0;
  for (const line of lines) {
    const parsed = TrialRecordSchema.parse(JSON.parse(line) as unknown);
    totalTrials += 1;
    const arr = buckets.get(parsed.group) ?? [];
    arr.push(parsed);
    buckets.set(parsed.group, arr);
  }

  const byGroup: Partial<Record<TrialRecord["group"], GroupTrialStats>> = {};
  for (const [grp, rows] of buckets.entries()) {
    const n = rows.length;
    const passCount = rows.filter((r) => r.pass_at_1).length;
    const regCount = rows.filter((r) => r.regressed).length;
    const repairs = rows.reduce((sum, r) => sum + r.repair_rounds, 0);
    const interventions = rows.reduce((sum, r) => sum + r.human_interventions, 0);
    byGroup[grp] = {
      count: n,
      m1PassAt1Pct: Number(((passCount / n) * 100).toFixed(2)),
      m2AvgRepairRounds: Number((repairs / n).toFixed(2)),
      m3AvgHumanInterventions: Number((interventions / n).toFixed(2)),
      m4RegressionRatePct: Number(((regCount / n) * 100).toFixed(2)),
    };
  }

  if (summaryMdPath) {
    mkdirSync(dirname(summaryMdPath), { recursive: true });
    const md: string[] = [
      "# MarmotLang Offline AI Trial Summary (M1–M4)",
      "",
      `Total recorded trials: **${totalTrials}**`,
      "",
      "| Group | Trials | M1 Pass@1 (%) | M2 Avg Repair Rounds | M3 Avg Human Interventions | M4 Regression Rate (%) |",
      "| --- | --- | --- | --- | --- | --- |",
    ];
    for (const grp of ["A1", "A2", "B", "C"] as const) {
      const s = byGroup[grp];
      if (!s) {
        continue;
      }
      md.push(
        `| ${grp} | ${s.count} | ${s.m1PassAt1Pct}% | ${s.m2AvgRepairRounds} | ${s.m3AvgHumanInterventions} | ${s.m4RegressionRatePct}% |`,
      );
    }
    writeFileSync(summaryMdPath, `${md.join("\n")}\n`, "utf8");
  }

  return { totalTrials, byGroup };
}

if (import.meta.main) {
  const { values } = parseArgs({
    args: Bun.argv.slice(2),
    options: {
      group: { type: "string" },
      scenario: { type: "string" },
      "pass-at-1": { type: "string" },
      repairs: { type: "string", default: "0" },
      interventions: { type: "string", default: "0" },
      regressed: { type: "string", default: "false" },
      notes: { type: "string" },
    },
    strict: true,
  });

  const jsonlPath = resolve(process.cwd(), "benchmarks/results/ai_trials.jsonl");
  const summaryMdPath = resolve(process.cwd(), "benchmarks/results/ai_trials_summary.md");

  if (values.group && values.scenario && values["pass-at-1"]) {
    const entry: TrialRecord = {
      group: z.enum(["A1", "A2", "B", "C"]).parse(values.group),
      scenario: Number.parseInt(values.scenario, 10),
      pass_at_1: values["pass-at-1"] === "true",
      repair_rounds: Number.parseInt(values.repairs ?? "0", 10),
      human_interventions: Number.parseInt(values.interventions ?? "0", 10),
      regressed: values.regressed === "true",
    };
    if (values.notes !== undefined) {
      entry.notes = values.notes;
    }
    recordBenchmarkTrial(jsonlPath, entry);
  }

  const summary = summarizeAiTrials(jsonlPath, summaryMdPath);
  console.log(JSON.stringify(summary, null, 2));
}
