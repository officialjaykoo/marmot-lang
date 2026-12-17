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

## Batch 10: `BitSet` and string scan loops (2026-12-16)

Owner rule: *even if it is already fast, make it faster; drop an extra only if the gain is within
measurement noise.* Everything below was built first and measured second. Machine as above. Timings
on this laptop moved 2x within one session (the Go column shows it), so every comparison is
interleaved in one run; "x Go" is marmot / Go from the same run.

### `BitSet` (`docs/builtins/bitset.md`): sieve of Eratosthenes, all four programs in one run

Programs: `bitsieve`, `boolsieve` (5M) and `bitsieveBig`, `boolsieveBig` (200M) in `programs/`, with
Go twins in `go/` (`[]bool`, and `[]uint64` with shifts and masks). `node tests/perf/run.mjs --only
bitsieve,boolsieve,bitsieveBig,boolsieveBig --no-node` (Node cannot hold 200M booleans).

| 5M (median of 9, ms) | marmot | Go | x Go |
|---|---:|---:|---:|
| bit set (`BitSet` / Go `[]uint64`) | 31 | 23 | 1.35 |
| byte per number (`boolean[]` / Go `[]bool`) | 43 | 32 | 1.34 |
| marmot `BitSet` against marmot `boolean[]` | 0.72 | | |

| 200M (median of 5, ms) | marmot | Go | x Go |
|---|---:|---:|---:|
| bit set | 2447 | 1789 | 1.37 |
| byte per number | 3100 | 2756 | 1.12 |
| marmot `BitSet` against Go `[]bool` | 0.89 | | |

A second run in a slow phase of the machine (interleaved, min of 15 / 5): 5M BitSet 59, boolean[] 85,
Go bits 35, Go `[]bool` 46; 200M BitSet 4206, boolean[] 5065, Go bits 3999, Go `[]bool` 4978: the
same order (BitSet 0.69x / 0.83x of `boolean[]`).

Peak working set (polled every 3 ms, max of 3 runs):

| | 5M | 200M |
|---|---:|---:|
| marmot `BitSet` | 6.0 MiB | 29.2 MiB |
| marmot `boolean[]` | 14.7 MiB | 262.7 MiB |
| Go bits (`[]uint64`) | 6.3 MiB | 30.3 MiB |
| Go `[]bool` | 11.3 MiB | 197.4 MiB |

Kept: `BitSet` is 1.4x faster than `boolean[]` at 5M and 1.27x at 200M (8-9x less memory), and as
small as Go's bit array. Two things made it fast: `get`/`set` are inline (bounds compare, shift, one
load; `set` also needs the set to be held alone, else the runtime copies it), and a literal `true`
or `false` argument to `set` compiles to one `or` or `and-not` instead of a `select` (5M: 44 -> 31).
Gap that stays: the inner loop reloads the pointer, length and count word each iteration (no
loop-invariant hoisting in Cranelift). `boolean[]` at 200M uses 65 MiB more than Go's `[]bool`
(not looked into; candidate).

### Strings: the TS-exact UTF-16 functions in scan loops

`programs/strbench.marmot.ts` (and `go/strbench.go`; run by hand, it prints its own milliseconds and
the sums differ by design: UTF-16 against bytes) does six jobs on 300k lines of ASCII and of Korean
text (11 MB / 19.5 MB): split + `length`, `indexOf` of every word, `codePointAt` of every position,
`slice` per line, `startsWith`/`includes` per line, `toUpperCase` per line.

**Bug found (quadratic):** `indexOf`, `lastIndexOf`, `includes`, `startsWith`, `endsWith` with a
position re-scanned the string from its start on every call (`byte_of_u16` and a prefix
`encode_utf16().count()`), so a loop `text.indexOf(word, at + 1)` was O(n^2): 20,000 hits in 700 KB
took **4503 ms** (ASCII) and **8634 ms** (Korean); the full 300k-line program did not finish in
5 minutes. Now **1 ms** and **3 ms** for those 20k-line inputs, and 19 / 34 ms at 300k lines. No new
name: same results, so the original got faster (naming rule 3).

What changed in the runtime (`crates/marmot-rt/src/strings.rs`, same semantics, `tests/diff/string-scan`):

- `s.length` is counted once (one vectorized pass over the bytes, no allocation, no UTF-16 copy),
  kept in the string, maintained through `+=`, and read inline by compiled code (`len16`, word 1 of the string).
- ASCII text is recognised by `length == byte length`; it needs no index.
- Long non-ASCII text keeps a checkpoint every 64 UTF-16 units plus the last conversion, so a position
  <-> byte conversion scans a few characters, not the prefix.
- Short non-ASCII strings are sliced by scanning instead of building a UTF-16 copy first.
- The string object stays 48 bytes (a first version with two extra cache fields made ASCII slice,
  `startsWith` and `toUpperCase` 20-50% slower; the A/B caught it).

A/B against the build before the change (same program without the `indexOf` stage, interleaved,
min of 21 runs, ms):

| stage | ASCII old -> new | x | Korean old -> new | x |
|---|---:|---:|---:|---:|
| split + length | 32 -> 30 | 0.94 | 56 -> 30 | 0.54 |
| `codePointAt` of every position | 71 -> 51 | 0.72 | 59 -> 54 | 0.95 |
| `slice` per line | 10 -> 11 | 1.10 | 31 -> 18 | 0.58 |
| `startsWith` + `includes` per line | 13 -> 14 | 1.08 | 19 -> 20 | 1.05 |
| `toUpperCase` per line | 23 -> 24 | 1.04 | 122 -> 96 | 0.79 |

(Same binary against a copy of itself: within +-5% except `codePointAt` +-15%.)

Against Go, same program (min of 11, ms; Go slices strings without copying, marmot copies):
ASCII split 36 vs 2, `indexOf` 19 vs 3, `codePointAt` 58 vs 62 (0.94), `slice` 14 vs 0,
`startsWith` 16 vs 0, `toUpperCase` 30 vs 54 (0.56); Korean split 38 vs 7, `indexOf` 42 vs 13,
`codePointAt` 61 vs 81 (0.75), `slice` 20 vs 0, `startsWith` 17 vs 2, `toUpperCase` 114 vs 89. What is
left is allocation of every substring: string views (a slice that shares its parent's bytes) would
close most of it and are the next candidate.

### Byte-based helpers: built, measured, dropped

Built as `str.byteLen`, `str.byteAt`, `str.sliceBytes`, `str.find` (Rust names, byte offsets) and
timed against the TS function in the same program (300k lines, min of 15, ms; after the fixes above):

| job | TS function | byte helper |
|---|---|---|
| length of every line (ASCII / Korean) | `length` 3 / 3 | `byteLen` 1 / 1 |
| every occurrence in the whole text (ASCII / Korean) | `indexOf` 16 / 80 -> 34 after the scan hint | `find` 37 / 36 |
| first occurrence in each line (ASCII / Korean) | `indexOf` 16 / 18 | `find` 32 / 38 |
| every position, length hoisted (ASCII / Korean) | `codePointAt` 50 / 31 | `byteAt` 49 / 59 |
| `slice` of each line (ASCII / Korean) | `slice` 11 / 17 | `sliceBytes` 22 / 21 |

`byteLen` was 7-10 ms against 1-2 ms before `length` was cached and counted without allocating; now
the gap (2 ms over 300k calls) is at timer resolution, so it was dropped. `find` returns an `Option`
(a heap record per hit) and lost everywhere once `indexOf` got its fix; its one win (Korean whole-text
loop, 2.2x) disappeared with the scan hint. `byteAt` and `sliceBytes` were equal or slower. None of
the four is in the language. `str.lines` was not built: `split("\n")` already searches with `memmem`
and allocates the same substrings (`split + length` above), and Rust's `lines` also drops `\r` and
the last empty line, which is a semantic change, not a speed one.

## Batch 11: standard library additions (2026-12-16)

Same machine as the batches above (i3-1315U, Windows, Go 1.2x `go build`, marmot release build). `tests/perf/run.mjs --runs 11 --only …` runs marmot and Go interleaved (median of 11 after one warm-up); the numbers are whole-process times in ms. Node is not timed. Run-to-run noise on this laptop is about ±7% (the same program moved by that much between runs), so a gain below that is "noise".

| program | what | marmot | Go | x Go |
|---|---|---:|---:|---:|
| `ioout` | 1,000,000 lines streamed with `io.writeLine` (Go: `bufio.Writer` 64 KiB) | 214–248 | 194–203 | 1.09–1.26 |
| `dequeq` | `VecDeque`, 3M steps (Go: slice with a head index) | 115 | 79 | 1.46 |
| `heapq` | `BinaryHeap`, 1M pushes + 1M pops (Go: `container/heap`) | 722 | 691 | 1.04 |
| `sortedmap` | `BTreeMap<int, int>`, 500k sets, 500k `has`, in-order walk (Go has no sorted map: `map` + `sort.Ints` of the keys) | 444 | 221 | 2.0 |
| `jsonlread` | write 100k records, read them back with `fs.jsonLines<Rec>` (Go: `bufio.Scanner` + `json.Unmarshal`) | 359 | 523 | 0.69 |
| `jsonlreadAll` | the same with `fs.readToString` + `split` + `json.decode` | 406 | 513 | 0.79 |
| `jsonlwrite` | 300k records with `json.toWriter` into a `BufWriter` (Go: `json.Encoder`, HTML escaping off) | 742 | 676 | 1.10 |
| `jsonlwriteStr` | the same with `w.writeStr(json.toString(json.encode(r)))` (Go: `json.Marshal`) | 693 | 714 | 0.97 |

What the measurements decided:

- **`fs.jsonLines` against read-all-and-split:** 359 against 406 ms in the last run, but 404 against 450 and 404 against 408 in the two before: within noise on time. It is kept because it is the item the owner asked for and it holds one line instead of the whole file (that is a memory gain, not a time gain).
- **`json.toWriter` against `json.toString(json.encode(r))` + `writeStr`:** 639/684, 682/683, 710/663 and 742/693 ms in four runs: the same speed within noise (the intermediate string was already cheap). Kept for the item (no intermediate string), not for speed.
- **Records built by the runtime (`Option`, `Result`, tuples) no longer allocate two name lists and look the literal `"some"` up in a table per call** (`records.rs`: shape hash and heap mask from one pass over the fields). Found because `d.front()` cost 100 ns per call, almost all of it the `Option` record. `dequeq` 522 → 321 ms (A/B, one interleaved run, medians); `heapq` 800 → 764; `sortedmap` 475 → 437. It speeds up every runtime function that returns an `Option` or `Result`.
- **`make_mut` counts reuse only under `MARMOT_LEAK_CHECK`** (it was an atomic add on every update that did not go inline); `dequeq` 594 → 512 ms before the record change.
- **`d.front() ?? n`, `d.back() ?? n`, `d.get(i) ?? n`, `m.get(k) ?? n` on numbers make no `Option` at all** (one runtime call, like `m.get(k) ?? 0` on a `Map`): `dequeq` 321 → 115 ms; before any of this it was 594 ms, 7.4 x Go.
- **`BinaryHeap` keys kept as integers in `total_cmp` order** instead of doubles compared with `total_cmp` and a tie-break: `heapq` 718 → 653 ms median (632 → 528 min), A/B interleaved.
- **Not improved:** `sortedmap` stays at 2 x Go (a B-tree against Go's hash map plus one sort; the walk builds 500k tuple records), and `ioout` at 1.1–1.25 x Go (the 64 KiB buffer sits behind a mutex so workers can write too; the template string per line is the rest). Both are listed in `docs/HANDOFF.md` as candidates.

No regression on programs that did not change (old build `400f6f8` against the new build, one interleaved run each, medians in ms): `strings` 60 → 61, `sort` 53 → 54, `counting` 108 → 102, `recursion` 326 → 326, `iolines2` 432 → 407, `sortkey` 140 → 142, `bitsieve` 90 → 91.

## Batch 2b: string views and inline records (2026-12-16)

Tool: `node tests/perf/ab.mjs <program> --old <old libmarmot_rt.a> --old-marmot <old marmot.exe> --runs 15 [--stages]` builds the old and the new compiler output and runs them interleaved (with Go when `tests/perf/go/<program>.go` exists); numbers are the min of the runs. Machine noise is about +-10-20%. Programs: `strviews`, `recarr`, `recscan`.

### String views (zero-copy substrings)

`slice`, `substring`, `trim*`, `split` parts and `fs.lines` parts point into the bytes of one root string (`VIEW` bit in the tag; the root is kept alive by the view; a view never points at another view). UTF-16 length and index behave exactly as before (`tests/diff/string-views`).

Retention policy (a small view must not pin a huge root):
- a single cut (`slice`, `substring`, `trim`) shorter than 64 bytes is copied (measured: a view of a ~35 byte tail is no faster than a copy and pins the root);
- roots up to 64 KiB are always viewed above that size; a bigger root is viewed only if the cut is at least 1/8 of it;
- bulk cuts (`split`, `fs.lines`) are viewed from 16 bytes up for roots up to 64 MiB, else copied;
- an empty cut is the shared empty string, one ASCII byte is the shared one-char string.

| stage (old -> new ms) | new/old | new x Go |
|---|---:|---:|
| strviews splitLines 133 -> 79 | 0.59 | 3.4 |
| strviews eat (`rest = rest.slice(k)` on 200 KB) 26 -> 0 | ~0 | - |
| strviews sliceLong 23 -> 10 | 0.43 | - |
| strviews field | 0.80 | - |
| strviews splitWords, sliceShort, sliceTail, trim, keys | 0.97-1.0 | 2.7 / - / - / - / 1.0 |
| strbench ascii splitLen 57 -> 34 | 0.60 | - |
| iolines | 0.91 | - |

strviews total 2.99x -> 2.24x Go. Short cuts gain nothing (allocating and copying a short string costs the same as making a view); the gain is in `split`, big slices and consume-style parsers. Go's 0 ms stages (no allocation at all) need fat-slice strings and were not tried.

### Inline records in arrays

An array of records whose fields are all `int`/`float`/`bool` (1-32 fields) made by an array literal or `push` keeps the field words inline (`INLINE` form, stride words per element). Compiled field reads (`for (const p of xs)` when `p` is only read through `p.f`, `xs[i].f`, lambda parameters of `map`, `sortByKey`, `some`/`every`, `find*`, `flatMap`, `reduce`/`fold`, `filter`) read the words directly; `xs.push({..})` and `filter` write the fields without a record object; any other use turns the array into ordinary record values first (as `bool[]` bytes already do). Output equals Node's (`tests/diff/record-arrays`, plain, leak check, RC check).

| stage (old -> new ms) | new/old | new x Go |
|---|---:|---:|
| recarr build (1M records) 91 -> 32 | 0.35 | 0.44 |
| recarr indexed 29 -> 14 | 0.48 | 1.08 |
| recarr map 95 -> 88 | 0.93 | 5.9 |
| recarr sort 557 -> 522 | 0.94 | 1.00 |
| recarr filter 8 -> 12 | 1.50 | 0.50 |
| recarr forOf 31 -> 43 | 1.39 | 3.1 |
| recscan idxA / ofA (inline array) 68 -> 48 / 51 -> 36 | 0.71 / 0.71 | - |
| recscan idxB / ofB (boxed array, same loops) 66 -> 74 / 58 -> 64 | 1.12 / 1.10 | - |

recarr total 1.24x -> 1.10x Go. Kept: build is 2.8x faster, indexed reads 2x, scans over inline arrays 1.4x. Costs: reading an array that is *not* inline through the fused read pays one extra select (about +10%), and `for...of` over a small inline array was slower in one run (+12 ms on 1M, one run; not understood). Other programs (sortkey, recursion, counting, sort, strings) were within noise.

Skipped: slimming the record header (3 -> 2 words; ~20% of memory, invasive); proving element references dead beyond field-only reads; small-string inline storage (growing `StrObj` slowed things before); viewing `fs.jsonLines` text.

## Batch 12: packages (2026-12-16)

`simd.matmulFast` and `tensor.*` moved to the `tensor` package; the `mlp` program (`perf/mlp.marmot.ts`) and its numbers above stay valid there (same native code, built as part of the program's runtime). The core runtime has no `gemm`, `rusqlite` or `tiny_http`: hello world went from 6.30 MB to 3.76 MB; nothing else in the runtime changed.

## Batch 6: workers (2026-12-16)

Workers became TS's `Worker` (`docs/rules/11-workers.md`): messages move when the sender holds
them alone (else a deep copy), typed arrays can be transferred, channels are `crossbeam-channel`,
and a receiver spins up to 50 µs before it sleeps. Same machine, `node tests/perf/ab.mjs`,
interleaved, 15 runs, ms (min / median). "old" is the build before batch 6 running the same work
written with the old API (those old-API programs were deleted afterwards; they cannot be built by the current compiler); x Go is by min.

| program | what | old | new | go | old x go | new x go |
|---|---|---:|---:|---:|---:|---:|
| `wkping` | 200k round trips of an `int` to one worker | 2049 / 3178 | 338 / 355 | 129 / 137 | 15.8 | 2.6 |
| `wkstream` | 400k lines: `BufWriter` → `fs.lines` → 40 chunks to 4 workers → JSON lines out | 292 / 355 | 307 / 342 | 221 / 234 | 1.33 | 1.39 (noise) |
| `wktransfer` | 32 MB `Float64Array` to a worker and back 20 times, transferred both ways, doubled in place | - | 309 / 344 | 143 / 166 | - | 2.2 |

- Channel choice, measured first (Rust microbenchmark, 200k ping-pong round trips, min / median):
  `std::sync::mpsc` 1583 / 1797 ms, `crossbeam-channel` 190 / 392 ms; one-way throughput of 2M
  messages 79 vs 81 ms (equal). crossbeam it is.
- Spinning before sleeping (`recv_soon`, 50 µs, `spin_loop` for the first 256 tries, then
  `yield_now`): `wkping` 913 / 1174 → 338 / 355 in one A/B run (2.7x). Spinning 4096 times before
  yielding gave 332 / 350 against 331 / 362: noise, so the shorter spin stays (it leaves the CPU
  sooner when there are more threads than cores).
- `wkstream` is bound by writing, reading and splitting the lines; `fs.lines` gives string views,
  which are copied into a message in both builds, so the move does not show here.
- `wktransfer`: the same loops without a worker take the same time (5 interleaved runs of each,
  430-660 ms on a busy machine, within its noise), so the transfers cost nothing visible; the gap
  to Go is the element loop `t[i] = t[i] * 2`, not the messages.
- No change for programs without workers (the runtime's typed arrays gained a detached flag): `fill`
  median 125.5 → 127.9 ms (min 87.8 / 120.3, noise; Go 38.6), `matmul` median 199.4 → 196.5 ms (Go 421.7).

## Batch 13: bounds checks in loops (2026-12-17)

Loop versioning (`crates/marmot/src/native/func/versions.rs`, after LLVM's loop versioning and
IRCE and the induction-variable facts of Go's prove pass and V8 TurboFan): a counted loop whose
counter starts at 0 or more and only grows is compiled twice, and one test before the loop
(`bound <= xs.length` for every array, typed array or `BitSet` indexed by the counter, plus "held
alone", "booleans packed" and "reuse counting off" when the body writes) picks the copy without
index, uniqueness and form checks, with the element pointer and length loaded once. `BitSet`
`get`/`set` read and write the word in compiled code. Also in this batch: `for (i = a; i <= b; i++)
xs.push(lit)` became a fill (before only `<`), float values no longer go through an integer
register between two float operations, and a runtime bug was fixed: `#arr.pushN` turned a packed
`boolean[]` (one byte per element) into words (eight bytes), so the first fill of a `boolean[]`
made it 8x larger and every later loop took the slow path.

Same machine, `node tests/perf/ab.mjs <program> --old <batch 12 runtime> --old-marmot <batch 12
compiler>`, interleaved, 15 runs (9 for the `Big` programs), ms (min / median); x Go by median.

| program | what | old | new | go | old x go | new x go |
|---|---|---:|---:|---:|---:|---:|
| `numeric` | fill 5M `boolean[]`, sieve, float sum | 110 / 178 | 99 / 117 | 90 / 96 | 1.86 | 1.22 |
| `bitsieve` | `BitSet` sieve to 50M | 79 / 90 | 65 / 68 | 56 / 59 | 1.53 | 1.17 |
| `wktransfer` | 32 MB `Float64Array` doubled in a worker, 20 round trips | 331 / 345 | 162 / 205 | 155 / 171 | 2.02 | 1.20 |
| `fill` | 20M `boolean[]` and 5M `number[]` by push loops | 100 / 125 | 23 / 26 | 39 / 43 | 2.88 | 0.60 |
| `boolsieve` | `boolean[]` sieve | 111 / 124 | 80 / 86 | 70 / 77 | 1.61 | 1.12 |
| `bitsieveBig` | `BitSet` sieve, large | 5651 / 6408 | 3656 / 4009 | 4070 / 4126 | 1.55 | 0.97 |
| `boolsieveBig` | `boolean[]` sieve, large | 5840 / 6412 | 4302 / 5091 | 5043 / 5107 | 1.26 | 1.00 |

- `numeric` split in two (same run style, 11 runs): the sieve half 99 / 122 → 81 / 86 ms; the
  float half (`x += 1 / (i * i)`) 55.6 / 57.0 → 50.7 / 54.2 ms, from removing the `vmovq` round
  trips (small, same direction in min and median, kept). The first release build of this batch
  measured `numeric` at 173 / 215 ms (slower than before): that was the `pushN` bug above, which
  the new `<=` fill exposed in this program.
- `numeric`'s inner sieve loop `for (j = i * 2; j <= n; j += i) flags[j] = false` is now four
  instructions in its fast copy (store a byte, add, compare, branch; `j + i` cannot overflow by
  the counter's range), as in Go.
- `wktransfer`'s loop `t[i] = t[i] * 2` is now load, multiply, store; the rest is the transfers.
- `recarr` by stage (min, 15 runs): `forOf` 63 → 35 ms; `indexed` 19 → 26 and `map` 103 → 117
  are noise: the loop's instructions are the same in both builds (only the registers differ).
- No change (9 runs, medians old → new, Go): `recursion` 203 → 199 (193), `sort` 55 → 51 (79),
  `sortkey` 135 → 138 (616), `strings` 61 → 59 (94), `strviews` by stage equal, `matmul` 189 → 172
  (437), `sortedmap` 422 → 429 (226), `heapq` 740 → 737 (707), `dequeq` 119 → 114 (83), `wkping`
  352 → 362 (136), `counting` 99 → 101 (102).

## Lone-surrogate stop (2026-12-17)

`charAt`, `at`, `slice`, `substring`, `padStart`/`padEnd` and the JSON readers now stop (or give an `err`) where they used to put U+FFFD for half of a character past U+FFFF (`docs/errors/E213.md`). The check is the `String::from_utf16` that replaced `from_utf16_lossy` (one validation either way) and sits behind the existing view fast path, so a cut on character boundaries does no extra work. `node tests/perf/ab.mjs <program> --old <runtime lib of a96d462> --runs 15`, min ms (x Go = marmot / Go; below 1 is faster than Go), same interleaved run:

| program | old | new | go | old x Go | new x Go |
|---|---:|---:|---:|---:|---:|
| strings | 56.8 | 56.8 | 80.0 | 0.71 | 0.71 |
| strbench | 729.6 | 725.6 | 536.5 | 1.36 | 1.35 |
| strviews | 810.0 | 689.7 | 338.4 | 2.39 | 2.04 |

`strings` and `strbench` are equal within noise (medians 61.4 / 61.0 ms and 934 / 937 ms). `strviews` moved by more than the change can explain (it never cuts inside a pair), so it is machine drift, not a speed-up: its median moved 938 → 886 ms.
