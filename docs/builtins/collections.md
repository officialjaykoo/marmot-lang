# VecDeque · BinaryHeap · BTreeMap (marmot)

Three marmot types for what arrays and `Map` are slow or unordered at. They are not TS built-ins (TS has none), so no TS name changes meaning; the names are Rust's (`std::collections`, `docs/rules/09-naming.md`).

All three are values like arrays: a method that changes one is a statement on a local variable (`d.pushBack(x);`), storing the variable under a second name and then changing it is E217 (`clone()` makes a copy), and they are not data (no `json.encode`, `equals`, `===`, worker messages). Used as a value, a changing method is E106.

`for...of` goes over what the collection holds when the loop starts (changing it in the body does not change the loop):

| Loop | Order |
|---|---|
| `for (const x of d)` on a `VecDeque<T>` | front to back (Rust's `iter()`) |
| `for (const [k, v] of m)` on a `BTreeMap<K, V>` (`const e of m` gives the `[K, V]` tuple) | key order (Rust's `iter()`) |
| `for (const [key, item] of h)` on a `BinaryHeap<T>` | the order `pop` gives: largest key first, equal keys in push order (Rust's `iter()` order depends on the heap's layout; this one does not) |

Each loop first makes the array `toVec()` or `entries()` would give (for a heap, sorted), then runs over it.

## `VecDeque<T>` — queue, array `shift` copies, this does not

| Use | Result | Meaning |
|---|---|---|
| `new VecDeque<T>()` | `VecDeque<T>` | empty |
| `d.length` | `int` | number of elements |
| `d.pushBack(x);` `d.pushFront(x);` | statement | add at the back / front |
| `d.popBack();` `d.popFront();` | statement | remove (nothing happens when empty) |
| `const x = d.popFront();` | `T \| undefined` | reads the element, then removes it |
| `d.front()` `d.back()` `d.get(i)` | `T \| undefined` | read without removing (`get` outside is `undefined`) |
| `d.toVec()` `d.clone()` | `T[]` / `VecDeque<T>` | front to back; a copy |
| `d.clear();` | statement | empty it |

## `BinaryHeap<T>` — priority queue

The key is a `number` that you give with each item (`h.push(key, item)`), so any item type works and no comparison function is needed. The largest key comes out first; equal keys come out in the order they were pushed (the order never depends on the heap's inner layout). Push `-key` for the smallest first.

| Use | Result | Meaning |
|---|---|---|
| `new BinaryHeap<T>()` | `BinaryHeap<T>` | empty |
| `h.length` | `int` | number of items |
| `h.push(key, item);` | statement | `key` is a `number` (NaN sorts above every number) |
| `h.peek()` | `[number, T] \| undefined` | the largest key and its item |
| `h.pop();` / `const top = h.pop();` | statement / `[number, T] \| undefined` | removes it (and reads it first) |
| `h.clone()` | `BinaryHeap<T>` | a copy |

## `BTreeMap<K, V>` — sorted map

`K` is `string` (UTF-16 code unit order, the order of `<` on strings and of `list.sortByKey` with `str.cmp`), `int` or `number` (`-0` and `0` are one key, as in a `Map`). Any other key type is E201.

| Use | Result | Meaning |
|---|---|---|
| `new BTreeMap<K, V>()` | `BTreeMap<K, V>` | empty |
| `m.length` | `int` | number of entries |
| `m.set(k, v);` `m.delete(k);` `m.clear();` | statement | insert or replace / remove / empty |
| `m.popFirst();` `m.popLast();` | statement | remove the smallest / largest key (`const e = m.popFirst();` reads it first) |
| `m.get(k)` | `V \| undefined` | |
| `m.has(k)` | `boolean` | |
| `m.firstEntry()` `m.lastEntry()` | `[K, V] \| undefined` | the smallest / largest key |
| `m.keys()` `m.values()` `m.entries()` | `K[]` `V[]` `[K, V][]` | in key order |
| `m.range(lo, hi)` | `[K, V][]` | `lo <= key < hi`, in key order |
| `m.clone()` | `BTreeMap<K, V>` | a copy |

```ts
function topThree(scores: BTreeMap<string, number>): string[] {
  const out: string[] = [];
  let m = scores.clone();
  for (let i = 0; i < 3; i++) {
    const e = m.popLast();
    if (e !== undefined) {
      out.push(e[0]);
    }
  }
  return out;
}
```

Speed numbers (x Go) are in `tests/perf/README.md`, *Batch 11*. Tests: `tests/native/stdColls`, `crates/marmot/tests/check_errors.rs` (`std_collections_follow_the_array_rules`).
