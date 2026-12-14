# 전역 함수

> 이 파일은 `marmot doc`이 컴파일러의 표준 함수 정의(`crates/marmot/src/std.rs`, `reference.rs`)에서 만든다. 손으로 고치지 않는다.

import 없이 이름으로 부르는 함수.

## some

```ts
some<T>(value: T): Option<T>
```

값이 있는 `Option`.

- TS와 다른 점: `null`/`undefined` 대신 `Option<T>`.
- 예: `some(1)`

## none

```ts
none<T>(): Option<T>
```

값이 없는 `Option`. 타입은 변수에 적거나 타입 인자로 준다.

- TS와 다른 점: `null`/`undefined` 대신.
- 예: `none<int>()`

## ok

```ts
ok<T, U>(value: T): Result<T, U>
```

성공한 `Result`.

- TS와 다른 점: `throw` 대신 `Result<T, E>`.
- 예: `ok<int, string>(1)`

## err

```ts
err<T, U>(error: U): Result<T, U>
```

실패한 `Result`. 오류는 보통 문자열 리터럴 유니온.

- TS와 다른 점: `throw` 대신.
- 예: `err<int, string>("NOT_FOUND")`

## unwrapOr

```ts
unwrapOr<T>(o: Option<T>, fallback: T): T
```

`some`이면 그 값, `none`이면 `fallback`.

- TS와 다른 점: `o ?? fallback`에 해당.
- 예: `unwrapOr(toInt("12"), 0)`

## equals

```ts
equals<T>(a: T, b: T): boolean
```

구조 비교(레코드·배열·Map은 내용으로).

- TS와 다른 점: `===`는 기본값끼리만 쓴다.
- 예: `equals([1, 2], [1, 2])`

## range

```ts
range(start: int, end: int): int[]
```

`start` 이상 `end` 미만의 정수 배열.

- 예: `range(0, 3)`

## toInt

```ts
toInt(s: string): Option<int>
```

`-?숫자`꼴 글을 정수로. TS 수가 정확히 담지 못하거나 다른 꼴은 `none`.

- TS와 다른 점: `parseInt` 대신 (NaN 없음).
- 예: `toInt("-42")`

## toFloat

```ts
toFloat(n: int): float
```

정수를 실수로. `int`에는 `-0`이 없어 `toFloat(0 * -1)`은 `0`이다(TS는 `-0`; `1.0 / …`·`Math.atan2`에서만 보이는 남은 차이).

- TS와 다른 점: TS에는 정수·실수 구분이 없다.
- 예: `toFloat(3)`

## floatToInt

```ts
floatToInt(x: float): Option<int>
```

정수값인 실수를 정수로. 소수가 있거나 범위 밖이면 `none`.

- 예: `floatToInt(3.0)`

## intDiv

```ts
intDiv(a: int, b: int): int
```

0 쪽으로 버리는 정수 나눗셈, TS `Math.trunc(a / b)`와 같은 값(2^53 위에서도). 0으로 나누면 실행 중 멈춤.

- TS와 다른 점: `int / int`는 없다.
- 예: `intDiv(7, 2)`

## table

```ts
table<T>(name: string): Table<T>
```

DB 표 이름. 변수에 `Table<T>`를 적고, `T`에는 `id: string`이 필요.

- 예: `table<Note>("notes")`

## assertEqual

```ts
assertEqual<T>(actual: T, expected: T): Check
```

테스트: `equals`로 비교한 결과.

- 예: `assertEqual(1 + 1, 2)`

## assertTrue

```ts
assertTrue(condition: boolean): Check
```

테스트: 조건이 참인지.

- 예: `assertTrue(1 < 2)`

## decreases

```ts
decreases(measure: int): int
```

재귀 함수 본문의 첫 문장으로만 쓴다: 자기 호출마다 1 이상 줄고 호출하는 자리에서 0 이상인 정수(`int` 매개변수·`.length`·정수의 `+`·`-`·상수배). 검증기가 줄어드는 인자를 스스로 찾지 못할 때 적는 표기이고 증명이 아니다(못 보이면 E405). 실행 때는 아무것도 하지 않는다. 쓰는 곳: `function merge(xs: int[], ys: int[], i: int, j: int): int[] { decreases(xs.length + ys.length - i - j); … }`

- TS와 다른 점: TS에는 없다(Dafny의 `decreases`).
