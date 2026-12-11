// M16 performance measurement (docs/spec/06-self-hosting.md G10): internal fn->fn calls validate
// inputs with Zod on every call, and fn-bodied reduce re-parses the whole accumulator per item.
// Usage: bun run benchmarks/m16-perf.ts <label>   (writes benchmarks/results/m16_perf_<label>.{json,md})
// Re-run with a different label after changing the code generator and compare the two files.
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { buildProject } from "../src/transpiler/index.ts";

const HASH_WARMUP = 200;
const HASH_ITERATIONS = 2000;
const SCAN_SIZES: readonly {
  readonly bytes: number;
  readonly warmup: number;
  readonly iterations: number;
}[] = [
  { bytes: 1024, warmup: 3, iterations: 50 },
  { bytes: 4096, warmup: 3, iterations: 20 },
  { bytes: 16384, warmup: 3, iterations: 5 },
];
const REPORT_SIZES: readonly {
  readonly n: number;
  readonly warmup: number;
  readonly iterations: number;
}[] = [
  { n: 100, warmup: 10, iterations: 200 },
  { n: 1000, warmup: 3, iterations: 30 },
];

interface Deps {
  db: unknown;
  env: Record<string, unknown>;
  fetchImpl: typeof fetch;
  args: Record<string, unknown>;
}

interface Generated {
  createSqliteDatabase: (f?: string) => { close: () => void };
  loadEnv: (src: Record<string, string>) => Record<string, unknown>;
  fns: Record<string, (deps: Deps) => Promise<unknown>>;
}

interface Stats {
  readonly p50: number;
  readonly p95: number;
  readonly iterations: number;
}

async function load(
  fixture: string,
  envExtra: Record<string, string>,
  patch?: (dir: string) => void,
) {
  const dir = resolve(process.cwd(), ".mmx-tmp/m16-perf", fixture);
  rmSync(dir, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
  mkdirSync(dir, { recursive: true });
  cpSync(resolve(process.cwd(), "fixtures", fixture), dir, { recursive: true });
  if (patch !== undefined) {
    patch(dir);
  }
  const built = await buildProject(dir);
  if (built.exitCode !== 0) {
    throw new Error(
      `build of ${fixture} failed: exitCode=${built.exitCode} ${built.errorMessage ?? ""}`,
    );
  }
  const mod = (await import(pathToFileURL(resolve(dir, "generated/index.ts")).href)) as Generated;
  const db = mod.createSqliteDatabase(":memory:");
  const env = mod.loadEnv({ DATABASE_URL: "sqlite://:memory:", ...envExtra });
  const call = (name: string, args: Record<string, unknown>): Promise<unknown> => {
    const fn = mod.fns[name];
    if (fn === undefined) {
      throw new Error(`fn ${name} not exported by ${fixture}`);
    }
    return fn({ db, env, fetchImpl: fetch, args });
  };
  return { call, close: () => db.close() };
}

function round(x: number): number {
  return Math.round(x * 1000) / 1000;
}

function percentile(sorted: readonly number[], p: number): number {
  const idx = Math.min(sorted.length - 1, Math.ceil((p / 100) * sorted.length) - 1);
  return round(sorted[Math.max(0, idx)] ?? 0);
}

async function measure(
  warmup: number,
  iterations: number,
  fn: (i: number) => Promise<unknown>,
): Promise<Stats> {
  for (let i = 0; i < warmup; i++) {
    await fn(i);
  }
  const samples: number[] = [];
  for (let i = 0; i < iterations; i++) {
    const t0 = performance.now();
    await fn(i);
    samples.push(performance.now() - t0);
  }
  samples.sort((a, b) => a - b);
  return { p50: percentile(samples, 50), p95: percentile(samples, 95), iterations };
}

/** Deterministic JSON text of at least `bytes` characters, cut at a record boundary. */
function jsonText(bytes: number): string {
  const record = (i: number) =>
    `{"id": ${i}, "name": "item-${i}", "tags": ["a", "b\\"c"], "ok": true, "score": -${i}.5e1, "none": null}`;
  const parts: string[] = [];
  let len = 2;
  for (let i = 0; len < bytes; i++) {
    const r = record(i);
    parts.push(r);
    len += r.length + 2;
  }
  return `[${parts.join(", ")}]`;
}

function entries(n: number): { path: string; depth: number }[] {
  return Array.from({ length: n }, (_, i) => ({ path: `d${i}/f${i}.txt`, depth: 1 }));
}

function gitCommit(): string {
  const proc = Bun.spawnSync(["git", "rev-parse", "--short", "HEAD"], {
    stdout: "pipe",
    stderr: "pipe",
  });
  return proc.stdout.toString().trim() || "unknown";
}

async function main(label: string): Promise<void> {
  const ws = mkdtempSync(join(tmpdir(), "mmx-m16-perf-"));
  const results: Record<string, unknown> = {};
  try {
    // 1. scenario11 validate_and_hash_spec
    const s11 = await load("scenario11_general_purpose", { WORKSPACE_DIR: ws });
    const hashSpec = await measure(HASH_WARMUP, HASH_ITERATIONS, (i) =>
      s11.call("validate_and_hash_spec", {
        name: `Bench ${i}`,
        version: "2.0.1",
        tags: ["b", " A ", "b"],
      }),
    );
    s11.close();
    results.hashSpec = hashSpec;

    // 2. scenario12 tokenize_json
    // The fixture caps `text` at 10000 chars; raise the cap in the COPY only so 16 KB inputs are valid.
    const s12 = await load("scenario12_json_scanner", {}, (dir) => {
      const f = join(dir, "ir/fns/tokenize_json.mmx.json");
      writeFileSync(f, readFileSync(f, "utf8").replace(`"max": 10000`, `"max": 100000`));
    });
    const scan: {
      bytes: number;
      chars: number;
      tokens: number;
      p50: number;
      p95: number;
      iterations: number;
    }[] = [];
    for (const size of SCAN_SIZES) {
      const text = jsonText(size.bytes);
      const out = (await s12.call("tokenize_json", { text })) as {
        tokens: string[];
        error: string | null;
      };
      if (out.error !== null) {
        throw new Error(`tokenize_json reported an error at ${size.bytes}: ${out.error}`);
      }
      const stats = await measure(size.warmup, size.iterations, () =>
        s12.call("tokenize_json", { text }),
      );
      scan.push({ bytes: size.bytes, chars: text.length, tokens: out.tokens.length, ...stats });
    }
    s12.close();
    const p = (b: number) => scan.find((s) => s.bytes === b)?.p50 ?? 0;
    results.tokenizeJson = {
      sizes: scan,
      ratio4kOver1k: round(p(4096) / p(1024)),
      ratio16kOver4k: round(p(16384) / p(4096)),
    };

    // 3. scenario15 report/render
    const s15 = await load("scenario15_file_tools", { WORKSPACE_DIR: ws });
    const render: { n: number; p50: number; p95: number; iterations: number }[] = [];
    for (const size of REPORT_SIZES) {
      const list = entries(size.n);
      const stats = await measure(size.warmup, size.iterations, () =>
        s15.call("report/render", { entries: list }),
      );
      render.push({ n: size.n, ...stats });
    }
    s15.close();
    results.reportRender = render;
  } finally {
    rmSync(ws, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
  }

  const report = {
    label,
    environment: {
      bun: Bun.version,
      platform: process.platform,
      commit: gitCommit(),
    },
    ...results,
  };

  const tok = results.tokenizeJson as {
    sizes: typeof SCAN_SIZES extends never
      ? never
      : {
          bytes: number;
          chars: number;
          tokens: number;
          p50: number;
          p95: number;
          iterations: number;
        }[];
    ratio4kOver1k: number;
    ratio16kOver4k: number;
  };
  const hs = results.hashSpec as Stats;
  const rr = results.reportRender as { n: number; p50: number; p95: number; iterations: number }[];
  const md = [
    `# M16 performance (${label})`,
    "",
    `Bun ${report.environment.bun}, ${report.environment.platform}, commit ${report.environment.commit}. In-process, times in ms.`,
    "",
    "## scenario11 `validate_and_hash_spec`",
    "",
    "| Case | p50 ms | p95 ms | Iterations |",
    "| --- | --- | --- | --- |",
    `| hashSpec | ${hs.p50} | ${hs.p95} | ${hs.iterations} |`,
    "",
    "## scenario12 `tokenize_json` (fn-bodied reduce over chars)",
    "",
    "| Input | Chars | Tokens | p50 ms | p95 ms | Iterations |",
    "| --- | --- | --- | --- | --- | --- |",
    ...tok.sizes.map(
      (s) =>
        `| ~${s.bytes / 1024} KB | ${s.chars} | ${s.tokens} | ${s.p50} | ${s.p95} | ${s.iterations} |`,
    ),
    "",
    `Growth: time(4KB)/time(1KB) = ${tok.ratio4kOver1k}, time(16KB)/time(4KB) = ${tok.ratio16kOver4k} (about 4 is linear, about 16 is quadratic).`,
    "",
    "## scenario15 `report/render`",
    "",
    "| Entries | p50 ms | p95 ms | Iterations |",
    "| --- | --- | --- | --- |",
    ...rr.map((r) => `| ${r.n} | ${r.p50} | ${r.p95} | ${r.iterations} |`),
    "",
  ].join("\n");

  const outDir = resolve(process.cwd(), "benchmarks/results");
  mkdirSync(outDir, { recursive: true });
  writeFileSync(join(outDir, `m16_perf_${label}.json`), `${JSON.stringify(report, null, 2)}\n`);
  writeFileSync(join(outDir, `m16_perf_${label}.md`), md);
  process.stdout.write(md);
}

if (import.meta.main) {
  const label = process.argv[2];
  if (label === undefined || !/^[A-Za-z0-9_-]+$/.test(label)) {
    process.stderr.write("usage: bun run benchmarks/m16-perf.ts <label>\n");
    process.exit(2);
  }
  await main(label);
}
