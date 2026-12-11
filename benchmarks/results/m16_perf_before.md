# M16 performance (before)

Bun 1.4.2, win32, commit 8245084. In-process, times in ms.

## scenario11 `validate_and_hash_spec`

| Case | p50 ms | p95 ms | Iterations |
| --- | --- | --- | --- |
| hashSpec | 0.007 | 0.015 | 2000 |

## scenario12 `tokenize_json` (fn-bodied reduce over chars)

| Input | Chars | Tokens | p50 ms | p95 ms | Iterations |
| --- | --- | --- | --- | --- | --- |
| ~1 KB | 1048 | 331 | 12.441 | 17.298 | 50 |
| ~4 KB | 4184 | 1291 | 158.456 | 160.629 | 20 |
| ~16 KB | 16436 | 4981 | 2433.329 | 2513.504 | 5 |

Growth: time(4KB)/time(1KB) = 12.737, time(16KB)/time(4KB) = 15.356 (about 4 is linear, about 16 is quadratic).

## scenario15 `report/render`

| Entries | p50 ms | p95 ms | Iterations |
| --- | --- | --- | --- |
| 100 | 0.158 | 0.346 | 200 |
| 1000 | 1.545 | 2.961 | 30 |
