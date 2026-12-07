# MarmotLang v0.1 Final 4-Way Benchmark Report

Comparison Groups: **A1** (Raw TS `fetch`+SQLite), **A2** (Hono+Drizzle+Zod), **B** (Naive JSON Spec Interpreter), **C** (MarmotLang `MMX-IR`).

## 1. 4-Way Blackbox Test Matrix (Scenarios 1–5)

| Scenario | Exit Code | Passed | Failed |
| --- | --- | --- | --- |
| Scenario 1: Banking Transfer + Concurrency | 0 | 28 | 0 |
| Scenario 2: Webhook HMAC + Retry + DLQ | 0 | 12 | 0 |
| Scenario 3: Dashboard Aggregation + Timeout | 0 | 24 | 0 |
| Scenario 4: 10,000-Row CSV ETL Stream | 0 | 4 | 0 |
| Scenario 5: Orders CRUD + RBAC + Filters | 0 | 8 | 0 |
| **Total** | **0** | **76** | **0** |

## 2. M5 Evolution Blast-Radius Diff & M6 Token Footprint

| Scenario | Diff LOC (A2 / B / C) | Source Tokens (A1 / A2 / B / C IR) | `mmx prompt` Compact Tokens (C) |
| --- | --- | --- | --- |
| Scenario 1 | 16 / 6 / 22 | 1965 / 1239 / 67 / 1019 | 4710 |
| Scenario 2 | N/A | 1646 / 1829 / 108 / 1634 | 4666 |
| Scenario 3 | 61 / 20 / 55 | 1249 / 808 / 124 / 446 | 4056 |
| Scenario 4 | N/A | 1070 / 1431 / 43 / 616 | 3811 |
| Scenario 5 | N/A | 1830 / 2253 / 62 / 3557 | 4505 |

## 3. M8 Runtime Latency (p50 / p95 ms) & 10k ETL Throughput

| Scenario | A1 (Raw) | A2 (Hono+Drizzle+Zod) | B (Naive JSON) | C (MarmotLang) | C vs A2 p95 Delta |
| --- | --- | --- | --- | --- | --- |
| S1 Transfer | 0.104 / 0.166 ms | 0.477 / 1.145 ms | 0.381 / 0.574 ms | 0.442 / 0.795 ms | -30.57% |
| S2 Webhook | 0.013 / 0.026 ms | 0.157 / 0.261 ms | 0.125 / 0.24 ms | 0.17 / 0.363 ms | +39.08% |
| S3 Dashboard | 0.079 / 0.116 ms | 0.095 / 0.142 ms | 0.106 / 0.162 ms | 0.108 / 0.199 ms | +40.14% |
| S4 10k ETL | 69 ms | 664 ms (15060 rows/s) | 600 ms | 857 ms (11669 rows/s) | N/A (Batch) |
| S5 Orders Query | 0.086 / 0.167 ms | 0.147 / 0.281 ms | 0.196 / 0.366 ms | 0.151 / 0.243 ms | -13.52% |

## 4. Pending Multi-Round AI Metrics (Zero-API Protocol)
- **M1 (Pass@1), M2 (Avg Repair Rounds), M3 (Human Interventions), M4 (Regression Rate), M7 (Schema Complexity Curve)**: Marked `PENDING_LLM_TRIAL` because `mmx` strictly enforces Zero-API / Zero-MCP offline CLI boundaries.
- **PostgreSQL `--pg` mode**: Requires Docker (`Testcontainers`) or `TEST_DATABASE_URL`, not executed locally because Docker is unavailable in this environment.
