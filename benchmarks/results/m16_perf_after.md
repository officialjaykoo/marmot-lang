# M16 performance (after)

Bun 1.4.2, win32, commit 0f7900d. In-process, times in ms.

## scenario11 `validate_and_hash_spec`

| Case | p50 ms | p95 ms | Iterations |
| --- | --- | --- | --- |
| hashSpec | 0.006 | 0.016 | 2000 |

## scenario12 `tokenize_json` (fn-bodied reduce over chars)

| Input | Chars | Tokens | p50 ms | p95 ms | Iterations |
| --- | --- | --- | --- | --- | --- |
| ~1 KB | 1048 | 331 | 1.166 | 3.285 | 50 |
| ~4 KB | 4184 | 1291 | 6.062 | 6.86 | 20 |
| ~16 KB | 16436 | 4981 | 54.035 | 54.39 | 5 |

Growth: time(4KB)/time(1KB) = 5.199, time(16KB)/time(4KB) = 8.914 (about 4 is linear, about 16 is quadratic).

## scenario15 `report/render`

| Entries | p50 ms | p95 ms | Iterations |
| --- | --- | --- | --- |
| 100 | 0.149 | 0.271 | 200 |
| 1000 | 2.28 | 3.778 | 30 |
