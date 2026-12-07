# MarmotLang Phase 1 Benchmark Report (Draft — A2 vs C)

## 1. Blackbox Functional & Concurrency Equivalence
- Scenario 1 (Transfer API: A2 vs C): exit code `0`
- Scenario 3 (Dashboard Parallel Aggregation: A2 vs C): exit code `0`

## 2. Measured Local Metrics (M5, M6, M8)

| Metric | Scenario 1 (A2) | Scenario 1 (C) | Scenario 3 (A2) | Scenario 3 (C) |
| --- | --- | --- | --- | --- |
| M5. Evolution Diff (Changed Lines) | 16 lines (1 file) | 22 lines (2 files) | 61 lines (1 file) | 55 lines (2 files) |
| M6. Endpoint Source Tokens (~chars/4) | 1239 | 1019 | 808 | 446 |
| M6. mmx prompt Context Bundle Tokens | N/A | 9516 | N/A | 8862 |
| M8. Runtime p50 / p95 (ms) | 1.496 / 8.119 | 1.572 / 6.332 (-22.01%) | 0.178 / 0.317 | 0.223 / 0.376 (+18.61%) |

## 3. Pending Live Zero-API AI Trials (M1–M4, M7)
Per the Zero-API constraint (Doc 04), `mmx` does not invoke external LLM APIs programmatically.
To finalize the `GO` / `REDESIGN` / `PIVOT` decision per Doc 03 Section 5.2:
- Run identical natural-language prompts across A2 and C using `mmx prompt --scope ...` and `mmx verify`.
- Record Pass@1 (M1), repair rounds (M2), human interventions (M3), regression rate (M4), and complexity curve (M7) in `benchmarks/results/`.

## 4. Checkpoint Status
**Human Checkpoint Reached (Milestone 4 DoD):** Both A2 and C pass identical blackbox suites, runtime latency overhead is measured, and draft Go/Pivot report is ready for review before proceeding to Milestone 5.
