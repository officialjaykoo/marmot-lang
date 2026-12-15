# TS built-ins: Methods that change the original (decision)

**Owner decision (2026-12-13) — Swift-style value semantics.** On local variables, change values as in TS. Only **that one variable** changes: if the value has a single holder, Perceus reference counting changes it in place, otherwise it is copied first (08 chapter 5). In TS other names holding the same value change too, so the checker accepts a change **only when it can show no such name exists** (MARMOT-E217; the rule is in the [one-page rules](marmot-rules.md) section 3 *changing values*). Accepted programs therefore give the same result as TS. Parameters, loop variables, module values and `class` values cannot be changed (E106; copy with `const ys = [...xs];` and change the copy). The earlier decision ("forbid all of them; only the ES2023 names that return a new value") was replaced by this one, and the ES2023 names still work.

| TS | Here | Status |
|---|---|---|
| `xs.push(a, b)` / `xs.unshift(a, b)` | as in TS (statements only; no spread argument `push(...ys)` — `xs = [...xs, ...ys]`) | supported |
| `xs.pop()` / `xs.shift()` | as in TS; the value is `Option<T>` (`const x = xs.pop();` or a statement) | supported |
| `xs.sort(cmp)` / `xs.reverse()` / `xs.splice(i, n, ...ys)` | as in TS (statements only; for a value use `toSorted`, `toReversed`, `toSpliced`) | supported |
| `xs[i] = x` | as in TS. `i === xs.length` appends, out of range stops the program (TS makes a hole). `xs[i] += …` and `xs[i]++` are `xs[i] = xs[i] + …` | supported |
| `o.f = x` / `o.f += x` / `o.f++` | as in TS (one field level only; `q.p.x = …` is E106) | supported |
| `new Map<K, V>()` / `new Map(m)` | an empty Map / a copy | supported |
| `m.set(k, v)` / `m.delete(k)` / `m.clear()` | as in TS (statements only) | supported |
| `xs.fill(v)` / `xs.copyWithin(...)` | `xs.map(() => v)` / `slice`, `concat` | forbidden E106 |

