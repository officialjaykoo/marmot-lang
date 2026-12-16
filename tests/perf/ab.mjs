// A/B of two runtime builds (and Go) on one program, interleaved, min and median of N runs.
//
//   node tests/perf/ab.mjs <program> --old path/to/old/libmarmot_rt.a [--old-marmot path/to/old/marmot]
//                          [--old-program name] [--new path] [--runs 15] [--stages]
//
// The program is built twice (MARMOT_RT_LIB selects the runtime; --old-marmot the old compiler
// when the change is in code generation too; --old-program builds another program for the old
// build, the same work written with the API that build had), plus
// tests/perf/go/<program>.go when it exists. Runs alternate old, new, go in one loop, so
// machine drift hits all columns alike. Whole-process wall time; with --stages the program's
// own lines "name stage value ms" are summed per stage (min of runs), as strbench prints them.
import { execFileSync, spawnSync } from "node:child_process";
import { existsSync, mkdirSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, "../..");
const exe = process.platform === "win32" ? ".exe" : "";
const arg = (n, d) => {
  const i = process.argv.indexOf(`--${n}`);
  return i < 0 ? d : process.argv[i + 1];
};
const prog = process.argv[2];
const runs = Number(arg("runs", "15"));
const oldLib = resolve(arg("old"));
const newLib = resolve(arg("new", join(root, "target/release/libmarmot_rt.a")));
const stages = process.argv.includes("--stages");
const marmot = process.env.MARMOT ?? join(root, "target/release", `marmot${exe}`);
const goBin = process.env.GO ?? (existsSync("C:/Program Files/Go/bin/go.exe") ? "C:/Program Files/Go/bin/go.exe" : "go");
const work = join(here, ".work", "ab");
mkdirSync(work, { recursive: true });

const oldMarmot = arg("old-marmot", marmot);
const oldProg = arg("old-program", prog);
function build(label, lib, compiler, name) {
  const dir = join(work, label);
  mkdirSync(dir, { recursive: true });
  execFileSync(compiler, ["build", join(here, "programs", `${name}.marmot.ts`)], {
    cwd: dir,
    env: { ...process.env, MARMOT_RT_LIB: lib },
    stdio: "ignore",
  });
  return join(dir, ".marmot-out", name, `${name}${exe}`);
}
const bins = { old: build("old", oldLib, resolve(oldMarmot), oldProg), new: build("new", newLib, marmot, prog) };
const goSrc = join(here, "go", `${prog}.go`);
if (existsSync(goSrc) && spawnSync(goBin, ["version"]).status === 0) {
  execFileSync(goBin, ["build", "-o", join(work, `go${exe}`), goSrc], { stdio: "ignore" });
  bins.go = join(work, `go${exe}`);
}
const samples = Object.fromEntries(Object.keys(bins).map((k) => [k, []]));
const stageMin = Object.fromEntries(Object.keys(bins).map((k) => [k, {}]));
let outs = {};
for (let i = 0; i < runs + 1; i++) {
  for (const k of Object.keys(bins)) {
    const t0 = process.hrtime.bigint();
    const r = spawnSync(bins[k], [], { encoding: "utf8", maxBuffer: 1 << 28 });
    const ms = Number(process.hrtime.bigint() - t0) / 1e6;
    if (r.status !== 0) throw new Error(`${k} failed: ${r.stderr}`);
    if (i === 0) {
      outs[k] = r.stdout;
      continue;
    }
    samples[k].push(ms);
    if (stages) {
      for (const line of r.stdout.split("\n")) {
        const p = line.trim().split(/\s+/);
        if (p.length < 4) continue;
        const key = `${p[0]} ${p[1]}`;
        const v = Number(p[p.length - 1]);
        stageMin[k][key] = Math.min(stageMin[k][key] ?? Infinity, v);
      }
    }
  }
}
const stat = (a) => {
  const s = [...a].sort((x, y) => x - y);
  return { min: s[0], med: s[Math.floor(s.length / 2)] };
};
if (!stages) {
  const same = outs.old === outs.new && (!outs.go || outs.go === outs.old);
  console.log(`${prog}: outputs ${same ? "identical" : "DIFFER"}`);
}
console.log("| build | min ms | median ms | x go (min) |");
console.log("|---|---:|---:|---:|");
const gmin = bins.go ? stat(samples.go).min : null;
for (const k of Object.keys(bins)) {
  const s = stat(samples[k]);
  console.log(`| ${k} | ${s.min.toFixed(1)} | ${s.med.toFixed(1)} | ${gmin ? (s.min / gmin).toFixed(2) : "-"} |`);
}
if (stages) {
  console.log("\n| stage | old | new | go | new/old | new x go |");
  console.log("|---|---:|---:|---:|---:|---:|");
  for (const key of Object.keys(stageMin.old)) {
    const o = stageMin.old[key], n = stageMin.new[key], g = stageMin.go?.[key];
    console.log(`| ${key} | ${o} | ${n} | ${g ?? "-"} | ${(n / o).toFixed(2)} | ${g ? (n / g).toFixed(2) : "-"} |`);
  }
}
