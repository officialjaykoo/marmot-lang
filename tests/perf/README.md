# Performance comparison: marmot vs Node vs Go

Seven small programs typical of AI-written code. Each exists three times:

| program | what it does | files |
|---|---|---|
| `strings` | build a 402k-character string (70k words joined), scan it by position (`charAt`, `codePointAt`, `length`), 20k `+=` appends | `programs/strings.marmot.ts`, `go/strings.go` |
| `sort` | 300k numbers: `toSorted`, `map`, `filter`, `reduce` | `programs/sort.marmot.ts`, `go/sort.go` |
| `counting` | 400k string keys counted in a `Map`, then scanned for the best key | `programs/counting.marmot.ts`, `go/counting.go` |
| `recursion` | naive `fib(35)` and a depth-20 binary tree built and summed (2^20 nodes) | `programs/recursion.marmot.ts`, `go/recursion.go` |
| `numeric` | sieve of Eratosthenes to 5M (`boolean[]`), 5M-term floating-point sum | `programs/numeric.marmot.ts`, `go/numeric.go` |

The `.marmot.ts` file is the same TS code for marmot (`marmot build`) and for Node (run through
`tests/diff/driver.mjs`). The Go program is written by hand to print the same text.

## Run it

```bash
cargo build --release -p marmot-cli -p marmot-rt     # marmot + libmarmot_rt.a
node tests/perf/run.mjs [--runs 7] [--only strings,sort] [--label name] [--no-go]
```

The runner builds each program, runs every executable `--runs` times after one warm-up run,
takes the **median** wall time of the whole process (start-up included), and compares the
three outputs byte for byte (any difference prints `OUTPUT MISMATCH` and exits with 1).
`MARMOT` and `GO` environment variables override the tool paths; `MARMOT_RT_LIB` selects the
runtime library to link. Build output goes to `tests/perf/.work/` (ignored by git).
hyperfine was not installed and is not needed.

## Results (2026-12-15)

Machine: 13th Gen Intel Core i3-1315U, 8 threads, 16 GiB, Windows 11 (10.0.26300), Node v24.13.0,
Go 1.27.5 (installed with `winget install GoLang.Go`), marmot release build (LTO), median of 7 runs, ms.
All three outputs identical for every program.

| program | marmot | node | go |
|---|---:|---:|---:|
| strings | 213 | 103 | 56 |
| sort | 167 | 221 | 42 |
| counting | 231 | 135 | 50 |
| recursion | 698 | 254 | 111 |
| numeric | 1511 | 284 | 43 |

Timings on this laptop move by 2x when other builds run; the table above was taken on an
otherwise idle machine. Treat differences under about 30% as noise.

## Batch 6: run-time stack traces (2026-12-16)

Run-time stops and uncaught exceptions print the call chain (`docs/rules/08-runtime-errors.md`). The
mechanism costs nothing on a normal call: no frame pointer, no shadow stack; the runtime scans the
stack only when something fails. A/B of the release build before and after (`MARMOT` and `MARMOT_RT_LIB`
select the old build), same machine, interleaved, median of 15 runs, ms, recursion (`fib(35)` + tree):

| run | before | after |
|---|---:|---:|
| 1 | 154 | 157 |
| 2 | 179 | 170 |
| 3 | 175 | 174 |

`mlp` 292 / 257 and `sort` 319 / 320 in the same style of pair; a 6 MB program grows by about 10 KB
(the frame table). The full run with Go after the change (7 runs, ms): strings 236 / node 192 / go 102,
sort 330 / 508 / 75, counting 253 / 295 / 98, recursion 510 / 497 / 191, numeric 295 / 540 / 95,
matmul 201 / 1455 / 435, mlp 267 / 1547 / 465, all outputs identical. The machine moved by 2-3x between
runs (the Node column shows it); compare only inside one pair.

## `s[i]` / `charAt` / `at` fix (UTF-16 position cache)

Before, every `at`, `charAt`, `codePointAt`, `slice`, `substring` and `length` re-encoded the
whole string to UTF-16 (O(n) per call, so a scan loop was O(n²)). Now each string caches how
to index it: ASCII text is indexed by byte, other text by a cached `u16` vector (filled on first
use, cleared when the string builder appends). Golden test: `tests/native/stringIndex`.

The `strings` program, one run each, same machine:

| input | before | after |
|---|---:|---:|
| 4,000 words (23,008 chars) | 1120 ms | 125 ms |
| 70,000 words (402,408 chars) | did not finish in over 10 minutes (run stopped by hand) | 213 ms |

The "before" run at full size was stopped, since the quadratic cost is clear from the small input
(about 17x the length means about 300x the work). The 125 ms "after" figure at the small size is
mostly process start-up and the 20k appends, not the scan.

## Batch 4: performance foundations (2026-12-16)

Same machine, same session, back to back; "before" is the compiler and runtime built from the
commit before batch 4 (`67db506`, selected with `MARMOT` and `MARMOT_RT_LIB`), "after" is
`9d91ab1`. Median of 7 runs, ms. The machine was about 1.8x slower than for the 2026-12-15 table
(compare the Node column), so compare rows within this table only. All outputs identical.

| program | marmot before | marmot after | speed-up | node | go |
|---|---:|---:|---:|---:|---:|
| strings | 460 | 214 | 2.1x | 195 | 97 |
| sort | 315 | 276 | 1.1x | 440 | 78 |
| counting | 314 | 254 | 1.2x | 249 | 96 |
| recursion | 1519 | 782 | 1.9x | 497 | 188 |
| numeric | 5504 | 282 | 19.5x | 526 | 93 |

What did it (commits `22cad3b`, `f40370c`, `e49cf54`, `d0bfe1f`):

- **mimalloc** as the runtime's global allocator (small objects allocated and freed at a high rate).
- **Inline array access:** the array's vector has a fixed layout (`RVec {ptr, len, cap}`), so a
  read at a proven position is one load, `xs[i] = v` and `push` on an array held once are one
  store, and `xs[i]` used at once with `??`, `=== undefined` or as a condition is one bounds check
  with no `Option` record. This is what fixed `numeric` (`if (flags[j])`).
- **Inline reference counting:** `dup` and the common case of `drop` are a few instructions,
  not a runtime call; records are one allocation.
- **Overflow checks removed by range facts:** `int` additions, subtractions and multiplications
  whose result range is shown to stay within ±2^53 (loop bounds, `while` tests, monotone
  counters) are one machine instruction.

What is left: `recursion` is mostly the tree, where every node's `Option` field is a separate
`some` record (a nullable pointer instead is batch 5); `counting` and `strings` allocate a
string per key or character.

## Batch 5 (2026-12-16)

Same machine, same run (before = binaries of commit 8c07519), median of 7, ms:

| program | before | after | node |
|---|---:|---:|---:|
| strings | 104 | 108 | 101 |
| sort | 145 | 145 | 205 |
| counting | 112 | 112 | 122 |
| recursion | 318 | 182 | 234 |
| numeric | 138 | 140 | 264 |

`recursion` gained from the nullable layout (an optional reference is the pointer itself, no
`some` record). Borrow inference (reads-only parameters skip reference counting) is within noise
on these five. `Map.delete` is O(1) now (not in these programs).

## Allocator (mimalloc): notes from before it was switched

Observations made before batch 4 switched it on (kept as the record):

- `recursion` (2^20 tree nodes), `counting` (a fresh key string per iteration) and `strings`
  (a new one-character string per `charAt`) allocate small objects at a high rate and are 2–4x
  slower than Node. These are the cases where a faster small-object allocator such as mimalloc
  could plausibly help; the Windows system allocator is known to be slow for this pattern.
- `numeric` is the biggest gap (about 35x Go, 5x Node) but its loops should not need many
  allocations (a flat `boolean[]` and float math). That cost is probably elsewhere (for example
  `flags[i]` returning an `Option` that may be boxed, `int` overflow checks, or bounds checks), so
  mimalloc is unlikely to fix it. Profile it before choosing.
- `sort` already beats Node, so allocation is not the limit there.

A fair test is to build `marmot-rt` with mimalloc as the global allocator and rerun this
directory; the runner and `MARMOT_RT_LIB` make that a one-command comparison.

## Batch 5b: matrix product and tensors (2026-12-16)

Two programs, same TS for marmot and Node, a hand-written Go version printing the same text:

| program | what it does | files |
|---|---|---|
| `matmul` | 512x512 times 512x512 doubles, three products in a row (`simd.matmul`, `simd.scale`) | `programs/matmul.marmot.ts`, `go/matmul.go` |
| `mlp` | forward pass of a 256x784 -> 512 (relu) -> 10 network on a batch, four times, with `Tensor<[N, 784]>` shapes in the types | `programs/mlp.marmot.ts`, `go/mlp.go` |

Node runs `simd.matmul` / `tensor.*` as loops defined in `tests/diff/driver.mjs` (the cache-friendly
i-p-j order a Node programmer writes; the same bits as the i-j-p loop). Go uses the same i-p-j loop.
Both give exactly marmot's digits because each output element adds its products in `p` order.

Same machine, same run, median of 7, ms (Go included; all outputs identical):

| program | marmot | node | go |
|---|---:|---:|---:|
| strings | 273 | 247 | 117 |
| sort | 396 | 533 | 104 |
| counting | 298 | 313 | 118 |
| recursion | 446 | 596 | 245 |
| numeric | 297 | 613 | 112 |
| matmul | 197 | 1647 | 487 |
| mlp | 234 | 1718 | 473 |

(This machine was slow that day, as the Node column shows against earlier tables: compare rows
within this table.) The kernel itself, 512x512 doubles, standalone Rust run on the same machine:
the plain triple loop 1065 ms, marmot's exact kernel 39 ms (55 ms without CPU dispatch), the
`gemm` crate 13.7 ms and `matrixmultiply` 16.4 ms, whose results differ from the loop (and from
each other) in the last bits. Inside marmot 20 products take about 0.95 s with `simd.matmul` and
about 0.5 s with `simd.matmulFast` (`gemm`). Why the exact kernel is the default: `docs/builtins/simd.md`.

## Batch 7: close the gap to Go

Same machine, same run, median of 9, ms (Go included, all outputs identical). "before" is the
previous release build run back to back (this machine swings 2-3x between runs, so compare rows
inside one table only):

| program | marmot before | marmot now | node | go | marmot now / go |
|---|---:|---:|---:|---:|---:|
| strings | 99 | 26 | 85 | 61 | 0.4 |
| sort | 122 | 20 | 168 | 35 | 0.6 |
| counting | 93 | 40 | 101 | 40 | 1.0 |
| recursion | 159 | 108 | 188 | 105 | 1.0 |
| numeric | 133 | 66 | 237 | 36 | 1.8 |

What changed: `charAt` shares one-character strings, `s.codePointAt(i) ?? n` and `m.get(k) ?? n`
make no `Option` record, `acc += x` appends in place, `toSorted((a, b) => a - b)` (or `b - a`) on
numbers sorts natively (NaN or -0 in the array falls back to V8's TimSort), `main` does not free its
locals at exit, `boolean[]` built by a literal is one byte per element, and the live-object and
in-place-write counters run only under `MARMOT_LEAK_CHECK`. Details and what was dropped: `docs/HANDOFF.md` *batch 7*.

## Batch 8: JSON and file I/O (2026-12-16)

Three programs write and then read 100k records (6 fields, one nested record, one array; ~12 MB):
`iofile` (one JSON file: `json.toString(json.encode(rows))`, `fs.writeString`, `fs.readToString`,
`json.decode<Rec[]>`), `iolines` (JSONL with whole-file calls: `join("\n")`, `split("\n")`, `json.decode`
per line) and `iolines2` (JSONL with `fs.createWriter` + `w.writeLine` and `fs.lines`). The
`.marmot.ts` files declare record fields in name order (the order `json.encode` writes), so Node's
`JSON.stringify` writes the same bytes. Go (`encoding/json`) in `go/io*.go`, Rust (`serde_json` with a
formatter that writes numbers as JS does, `BufWriter`) in `rust-io/`; all four outputs are identical. A first
argument `write` or `read` runs one phase.

Same machine, same run, median of 7, ms, whole process (this machine needs about 60 ms just to start a
process); "old" is the build before the batch (`8b53a9b`):

| program | marmot old | marmot | node | go | rust |
|---|---:|---:|---:|---:|---:|
| iofile | 800 | 174 | 425 | 249 | 134 |
| iolines | 548 | 203 | 460 | 294 | 140 |
| iolines2 | n/a (new API) | 174 | 476 | 257 | 135 |

Phases alone (median of 7, old / new): iofile write 508 / 142, read 323 / 109; iolines write 400 / 165,
read 228 / 112; iolines2 write 131, read 117. The other seven programs are unchanged within noise.

What it did: `json.toString(json.encode(v))` writes straight from the value into one buffer (`itoa`,
`ryu-js`, escape by copying runs); `json.decode<T>` builds marmot values while reading (serde
`DeserializeSeed`), falling back to the tree path for unions, maps, literals, decimals and options and for
every error (so messages keep their path). **`sonic-rs` was tried and dropped**: with the same decoder, 100k
records in 12 MB took 70 ms with `serde_json` and 67-69 ms with `sonic-rs` (2-4 %, inside the noise), because
parsing alone is 10 ms and the rest is allocating marmot values. `fs.lines` maps files of 1 MiB or more
(`memmap2`), about 3 ms faster than `fs::read` on 12 MB.

## Batch 9: naming, fill loops, `list.sortByKey`, `simd.sumFast` (2026-12-16)

Same machine, interleaved old (before this batch) and new release builds, median of 15 (9 for the
full table) runs, ms, whole process; Go and Node in the same run. All outputs identical.

| program | marmot old | marmot new | node | go | marmot new vs Go |
|---|---:|---:|---:|---:|---:|
| fill (20M `boolean[]` + 5M zeros, push loops) | 63 / 81 | 38 / 37 | 461 / 424 | 21 / 20 | 1.8x |
| numeric (sieve 5M + sum) | 62 / 61 | 54 / 61 | 230 / 303 | 46 / 39 | 1.2x–1.5x (inside noise) |
| sortkey (300k records, `list.sortByKey`) | n/a | 57 | 205 | 243 | 0.23x |
| sort, strings, counting, recursion, matmul, mlp | | unchanged (inside noise) | | | |

- **fill:** a loop that only pushes one literal is one fill (`src/fill.rs`, runtime `marmot_arr_push_n`).
  A 100M-element `boolean[]` plus 20M zeros: 289 → 192 ms (Go `make` + fill 103 ms); the zeros come from
  the allocator already zeroed, so the pages are never touched. On the 5M sieve the push loop is a small
  part of the run, so `numeric` moves by less than the noise.
- **`list.sortByKey`** (300k records, int key): 109 ms against 184 ms for `toSorted((a, b) => a.key - b.key)`
  in the same build (1.7x); Go `sort.SliceStable` 312 ms, Node 295 ms.
- **`simd.sumFast`** (200k `Float64Array` summed 3000 times): 145 ms against 203 ms for `simd.sum` (1.4x)
  and 1060 ms for the plain loop. The last digits of `sumFast` depend on the CPU.
- **`BitSet` not built:** a proxy sieve to 200M in Go, `[]bool` 2889 ms against a `uint64` bit array 1939 ms
  (1.5x); marmot `boolean[]` was 3199 ms (1.1x Go). No gain at 5M. Memory 8x smaller is the real gain; kept as a follow-up.
- Programs added: `fill`, `sortkey` (`programs/`, `go/`); the Node shim `tests/diff/driver.mjs` got `list.sortByKey`, `simd.sumFast`.
