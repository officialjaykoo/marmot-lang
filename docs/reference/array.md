# 배열

> 이 파일은 `marmot doc`이 컴파일러의 표준 함수 정의(`crates/marmot/src/std.rs`, `reference.rs`)에서 만든다. 손으로 고치지 않는다.

배열 메서드와 `list.*`. 지역 변수에서는 문장 `xs.push(…)`·`unshift`·`pop()`·`shift()`·`splice`·`sort(cmp)`·`reverse()`·`xs[i] = v`도 쓴다(바뀌는 것은 그 변수 하나, `../builtins.md`).

## xs.length

```ts
xs.length: int
```

길이.

- TS와 다른 점: 바꿀 수 없음.
- 예: `[1, 2].length`

## xs.at

```ts
xs.at(i: int): Option<T>
```

`i`번째(음수는 뒤에서).

- TS와 다른 점: `undefined` 대신 `Option`.
- 예: `[1, 2, 3].at(-1)`

## xs.map

```ts
xs.map<U>(f: (a0: T, a1: int) => U): U[]
```

각 값을 바꾼 새 배열. 콜백은 `(x, i)`.

- 예: `[1, 2].map((x, i) => x * i)`

## xs.filter

```ts
xs.filter(f: (a0: T, a1: int) => boolean): T[]
```

조건에 맞는 값만.

- 예: `[1, 2, 3].filter((x) => x > 1)`

## xs.some

```ts
xs.some(f: (a0: T, a1: int) => boolean): boolean
```

하나라도 맞는지.

- 예: `[1, 2].some((x) => x > 1)`

## xs.every

```ts
xs.every(f: (a0: T, a1: int) => boolean): boolean
```

모두 맞는지.

- 예: `[1, 2].every((x) => x > 0)`

## xs.find

```ts
xs.find(f: (a0: T, a1: int) => boolean): Option<T>
```

처음 맞는 값.

- TS와 다른 점: `undefined` 대신 `Option`.
- 예: `[1, 2, 3].find((x) => x > 1)`

## xs.findLast

```ts
xs.findLast(f: (a0: T, a1: int) => boolean): Option<T>
```

마지막으로 맞는 값.

- TS와 다른 점: `undefined` 대신 `Option`.
- 예: `[1, 2, 3].findLast((x) => x > 1)`

## xs.findIndex

```ts
xs.findIndex(f: (a0: T, a1: int) => boolean): int
```

처음 맞는 위치, 없으면 -1.

- 예: `[1, 2, 3].findIndex((x) => x > 1)`

## xs.findLastIndex

```ts
xs.findLastIndex(f: (a0: T, a1: int) => boolean): int
```

마지막으로 맞는 위치, 없으면 -1.

- 예: `[1, 2, 3].findLastIndex((x) => x > 1)`

## xs.reduce

```ts
xs.reduce<U>(f: (a0: U, a1: T, a2: int) => U, initial: U): U
```

앞에서부터 모으기.

- TS와 다른 점: 처음값 필수.
- 예: `[1, 2, 3].reduce((acc, x) => acc + x, 0)`

## xs.reduceRight

```ts
xs.reduceRight<U>(f: (a0: U, a1: T, a2: int) => U, initial: U): U
```

뒤에서부터 모으기.

- TS와 다른 점: 처음값 필수.
- 예: `["a", "b"].reduceRight((acc, x) => acc + x, "")`

## xs.includes

```ts
xs.includes(value: T): boolean
```

들어 있는지(기본값 배열만).

- TS와 다른 점: 시작 위치 인자 없음.
- 예: `[1, 2].includes(2)`

## xs.indexOf

```ts
xs.indexOf(value: T): int
```

처음 위치, 없으면 -1(기본값 배열만).

- TS와 다른 점: 시작 위치 인자 없음.
- 예: `[1, 2, 1].indexOf(1)`

## xs.lastIndexOf

```ts
xs.lastIndexOf(value: T): int
```

마지막 위치, 없으면 -1(기본값 배열만).

- TS와 다른 점: 시작 위치 인자 없음.
- 예: `[1, 2, 1].lastIndexOf(1)`

## xs.join

```ts
xs.join(separator?: string): string
```

이어 붙인 글(기본 `,`). `string[]`에만.

- TS와 다른 점: 수 배열은 먼저 `map`으로 글로.
- 예: `["a", "b"].join("-")`

## xs.slice

```ts
xs.slice(start: int, end?: int): T[]
```

`start` 이상 `end` 미만의 새 배열(음수는 뒤에서).

- 예: `[1, 2, 3].slice(1)`

## xs.concat

```ts
xs.concat(...arrays: T[][]): T[]
```

이어 붙인 새 배열.

- TS와 다른 점: 배열 인자만.
- 예: `[1].concat([2], [3, 4])`

## rows.flat

```ts
rows.flat(): T[]
```

한 단계 펼친 새 배열(`T[][]`에만).

- TS와 다른 점: 깊이 인자 없음.
- 예: `[[1], [2, 3]].flat()`

## xs.flatMap

```ts
xs.flatMap<U>(f: (a0: T, a1: int) => U[]): U[]
```

`map` 뒤 한 단계 펼침. `f`는 배열을 돌려줌.

- 예: `[1, 2].flatMap((x) => [x, x])`

## xs.toSorted

```ts
xs.toSorted(compare?: (a0: T, a1: T) => int): T[]
```

정렬한 새 배열(안정 정렬). 비교 함수 없이는 `string[]`만(UTF-16 순서).

- TS와 다른 점: `sort()`와 같되 원본 그대로(새 배열).
- 예: `[3, 1, 2].toSorted((a, b) => a - b)`

## xs.toReversed

```ts
xs.toReversed(): T[]
```

뒤집은 새 배열.

- TS와 다른 점: `reverse()` 대신.
- 예: `[1, 2, 3].toReversed()`

## xs.toSpliced

```ts
xs.toSpliced(start: int, deleteCount?: int, ...items: T[]): T[]
```

`start`에서 `deleteCount`개를 빼고 `items`를 넣은 새 배열.

- TS와 다른 점: `splice()` 대신.
- 예: `[1, 2, 3].toSpliced(1, 1, 9)`

## xs.with

```ts
xs.with(index: int, value: T): T[]
```

`index` 칸만 바꾼 새 배열. 범위 밖이면 실행 중 멈춤(RangeError).

- TS와 다른 점: 원본은 그대로(`xs[i] = v`는 그 변수를 바꿈).
- 예: `[1, 2, 3].with(0, 9)`

## list.map

```ts
list.map<T, U>(xs: T[], f: (a0: T) => U): U[]
```

`xs.map`의 이름공간 꼴(콜백 인자 하나).

- 예: `list.map([1, 2], (x) => x + 1)`

## list.filter

```ts
list.filter<T>(xs: T[], f: (a0: T) => boolean): T[]
```

`xs.filter`의 이름공간 꼴.

- 예: `list.filter([1, 2], (x) => x > 1)`

## list.fold

```ts
list.fold<T, U>(xs: T[], initial: U, f: (a0: U, a1: T) => U): U
```

앞에서부터 모으기.

- 예: `list.fold([1, 2], 0, (acc, x) => acc + x)`

## list.get

```ts
list.get<T>(xs: T[], i: int): Option<T>
```

`i`번째 값(범위 밖은 `none`). `xs[i]`와 같음.

- 예: `list.get([1, 2], 5)`

## list.set

```ts
list.set<T>(xs: T[], i: int, value: T): Option<T[]>
```

`i` 칸을 바꾼 새 배열(범위 밖은 `none`).

- TS와 다른 점: 원본은 그대로, 범위 밖에서 멈추지 않음.
- 예: `list.set([1, 2], 0, 9)`
