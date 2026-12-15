# Performance comparison: marmot vs Node vs Go

Five small programs typical of AI-written code. Each exists three times:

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

## Allocator (mimalloc): not switched, what the numbers suggest

Nothing was changed. Observations only:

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
