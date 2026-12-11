# MarmotLang General-Purpose 4-Way Benchmark (Scenario 6, Step 0)

Task: a spec-to-artifact tool — a reusable library function (`validate_and_hash_spec`) and a CLI command
(`gen-artifact`) that reads a JSON spec inside a sandboxed workspace, writes Markdown, records a SQLite row,
and fails with exit 1 (domain/input error) or exit 2 (bad arguments) plus a JSON line on stderr.

| Group | Black-box (pass / fail) | Authored files | Non-empty lines | Source tokens | Tokens w/o embedded tests | `hashSpec` p50 / p95 ms | `gen-artifact` p50 / p95 ms |
| --- | --- | --- | --- | --- | --- | --- | --- |
| A1 (Raw TypeScript) | 8 / 0 | 1 | 155 | 1380 | 1380 | 0.003 / 0.009 | 0.299 / 0.415 |
| A2 (Zod + Drizzle framework) | 8 / 0 | 1 | 163 | 1452 | 1452 | 0.003 / 0.01 | 0.483 / 0.821 |
| B (Naive JSON spec) | 8 / 0 | 2 | 195 | 1738 | 1738 | 0.005 / 0.014 | 0.386 / 0.596 |
| C (MarmotLang MMX-IR) | 8 / 0 | 3 | 231 | 1691 | 1411 | 0.019 / 0.036 | 0.677 / 1.06 |

`mmx prompt --scope ir/commands/gen_artifact.mmx.json` context for C: ~5185 tokens.

## Notes

- Source tokens = authored characters / 4. B counts its JSON spec plus its interpreter (written for this scenario only). C counts only its IR (model + fn + command); the mmx toolchain is generic and not counted.
- C's IR embeds 4 contract tests (`tests[]`) that A1/A2/B do not have; the 'w/o embedded tests' column estimates C without them.
- Latency is in-process (no process spawn). C validates fn/command inputs with Zod on every call, which explains most of its overhead.
- AI-authoring metrics (M1 Pass@1, M2 fix rounds, M3 human interventions, M6 tokens) need real agent trials recorded with benchmarks/record-trial.ts.
