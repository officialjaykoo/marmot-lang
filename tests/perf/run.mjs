// Repeatable perf runner: builds each program for marmot and Go, runs marmot, Node and Go,
// checks that all outputs are identical, and prints a markdown table of median times.
//
//   node tests/perf/run.mjs [--runs 7] [--only strings,sort] [--label after] [--no-go] [--no-node]
//
// Environment: MARMOT (path of the marmot executable, default target/release/marmot[.exe]),
// MARMOT_RT_LIB (runtime library to link; see `marmot build`), GO (path of go).
import { execFileSync, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import os from "node:os";

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, "../..");
const exe = process.platform === "win32" ? ".exe" : "";
const arg = (name, def) => {
  const i = process.argv.indexOf(`--${name}`);
  return i < 0 ? def : process.argv[i + 1];
};
const runs = Number(arg("runs", "7"));
const label = arg("label", "run");
const noGo = process.argv.includes("--no-go");
const noNode = process.argv.includes("--no-node"); // 200M-element programs: Node would need GBs
const all = ["strings", "sort", "counting", "recursion", "numeric", "matmul", "mlp", "iofile", "iolines", "iolines2", "fill", "sortkey", "bitsieve", "boolsieve", "bitsieveBig", "boolsieveBig", "jsonlwrite", "jsonlwriteOld", "jsonlread", "jsonlreadOld", "ioout", "dequeq", "heapq", "sortedmap"];
const only = arg("only", all.join(",")).split(",");
const marmot = process.env.MARMOT ?? join(root, "target/release", `marmot${exe}`);
const goBin = process.env.GO ?? (existsSync("C:/Program Files/Go/bin/go.exe") ? "C:/Program Files/Go/bin/go.exe" : "go");
const work = join(here, ".work", label);
mkdirSync(work, { recursive: true });

function hasGo() {
  if (noGo) return false;
  return spawnSync(goBin, ["version"]).status === 0;
}
const useGo = hasGo();
// Rust baselines for the io* programs (tests/perf/rust-io, built once with cargo)
const useRust =
  !noGo && spawnSync("cargo", ["build", "--release", "-q"], { cwd: join(here, "rust-io"), stdio: "ignore", shell: true }).status === 0;

function timeIt(cmd, args, cwd) {
  const times = [];
  let out = "";
  for (let i = 0; i < runs + 1; i++) {
    const t0 = process.hrtime.bigint();
    const r = spawnSync(cmd, args, { cwd, encoding: "utf8", maxBuffer: 1 << 26 });
    const ms = Number(process.hrtime.bigint() - t0) / 1e6;
    if (r.status !== 0) throw new Error(`${cmd} ${args.join(" ")} failed: ${r.stderr}`);
    out = r.stdout;
    if (i > 0) times.push(ms); // the first run is a warm-up (file cache, virus scan of a new exe)
  }
  times.sort((a, b) => a - b);
  return { ms: times[Math.floor(times.length / 2)], out };
}

const rows = [];
for (const p of only) {
  const src = join(here, "programs", `${p}.marmot.ts`);
  execFileSync(marmot, ["build", src], { cwd: join(work), stdio: ["ignore", "ignore", "ignore"] });
  const m = timeIt(join(work, ".marmot-out", p, `${p}${exe}`), [], work);
  const n = noNode ? null : timeIt("node", [join(root, "tests/diff/driver.mjs"), src], work);
  let g = null;
  if (useGo) {
    const gexe = join(work, `${p}-go${exe}`);
    execFileSync(goBin, ["build", "-o", gexe, join(here, "go", `${p}.go`)], { cwd: work });
    g = timeIt(gexe, [], work);
  }
  let r = null;
  if (useRust && existsSync(join(here, "rust-io", "src", `${p}.rs`))) {
    r = timeIt(join(here, "rust-io", "target", "release", `${p}${exe}`), [], work);
  }
  const same = (n === null || m.out === n.out) && (g === null || g.out === m.out) && (r === null || r.out === m.out);
  if (!same) {
    console.error(`OUTPUT MISMATCH in ${p}\nmarmot:\n${m.out}\nnode:\n${n?.out}\ngo:\n${g?.out}\nrust:\n${r?.out}`);
    process.exitCode = 1;
  }
  rows.push({ p, m: m.ms, n: n?.ms, g: g?.ms, r: r?.ms, same });
}

const f = (x) => (x === undefined ? "n/a" : x.toFixed(0));
console.log(`machine: ${os.cpus()[0].model.trim()}, ${os.cpus().length} threads, ${(os.totalmem() / 2 ** 30).toFixed(0)} GiB, ${os.type()} ${os.release()}; node ${process.version}${useGo ? "" : "; go not available"}`);
console.log(`median of ${runs} runs (ms, whole process incl. startup), label ${label}\n`);
console.log("| program | marmot | node | go | rust | outputs identical |\n|---|---:|---:|---:|---:|---|");
for (const r of rows) console.log(`| ${r.p} | ${f(r.m)} | ${f(r.n)} | ${f(r.g)} | ${f(r.r)} | ${r.same ? "yes" : "NO"} |`);
