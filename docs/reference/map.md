# Map

> 이 파일은 `marmot doc`이 컴파일러의 표준 함수 정의(`crates/marmot/src/std.rs`, `reference.rs`)에서 만든다. 손으로 고치지 않는다.

`Map<K, V>`(K는 `string`·`int`, 넣은 순서 유지)와 `map.*`. 지역 변수에서는 `new Map<K, V>()`·`new Map(m)`(복사)과 문장 `m.set(k, v)`·`m.delete(k)`·`m.clear()`도 쓴다(바뀌는 것은 그 변수 하나, `../builtins.md`).

## m.size

```ts
m.size: int
```

항목 수.

- 예: `map.empty<string, int>().size`

## m.get

```ts
m.get(key: K): Option<V>
```

키의 값.

- TS와 다른 점: `undefined` 대신 `Option`.
- 예: `map.set(map.empty<string, int>(), "a", 1).get("a")`

## m.has

```ts
m.has(key: K): boolean
```

키가 있는지.

- 예: `map.empty<string, int>().has("a")`

## map.empty

```ts
map.empty<K, V>(): Map<K, V>
```

빈 Map. 키는 `string`이나 `int`.

- TS와 다른 점: `new Map<K, V>()`와 같음.
- 예: `map.empty<string, int>()`

## map.set

```ts
map.set<K, V>(m: Map<K, V>, key: K, value: V): Map<K, V>
```

항목을 넣거나 바꾼 새 Map(넣은 순서 유지).

- TS와 다른 점: 원본은 그대로(바꾸려면 지역 변수에 문장 `m.set(k, v)`).
- 예: `map.set(map.empty<string, int>(), "a", 1)`

## map.get

```ts
map.get<K, V>(m: Map<K, V>, key: K): Option<V>
```

키의 값.

- 예: `map.get(map.empty<string, int>(), "a")`

## map.keys

```ts
map.keys<K, V>(m: Map<K, V>): K[]
```

키 배열(넣은 순서).

- TS와 다른 점: 반복자 대신 배열.
- 예: `map.keys(map.empty<string, int>())`

## map.values

```ts
map.values<K, V>(m: Map<K, V>): V[]
```

값 배열(넣은 순서).

- TS와 다른 점: 반복자 대신 배열.
- 예: `map.values(map.empty<string, int>())`

## map.map

```ts
map.map<K, V, U>(m: Map<K, V>, f: (a0: K, a1: V) => U): Map<K, U>
```

값을 바꾼 새 Map.

- 예: `map.map(map.empty<string, int>(), (k, v) => v + 1)`

## map.filter

```ts
map.filter<K, V>(m: Map<K, V>, f: (a0: K, a1: V) => boolean): Map<K, V>
```

조건에 맞는 항목만(지우기도 이것으로).

- TS와 다른 점: `m.delete` 대신.
- 예: `map.filter(map.empty<string, int>(), (k, v) => k !== "a")`

## map.fold

```ts
map.fold<K, V, U>(m: Map<K, V>, initial: U, f: (a0: U, a1: K, a2: V) => U): U
```

넣은 순서로 모으기.

- 예: `map.fold(map.empty<string, int>(), 0, (acc, k, v) => acc + v)`
