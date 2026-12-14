# 수

> 이 파일은 `marmot doc`이 컴파일러의 표준 함수 정의(`crates/marmot/src/std.rs`, `reference.rs`)에서 만든다. 손으로 고치지 않는다.

`int`·`float` 메서드, `Math`, `Number`.

## n.toString

```ts
n.toString(): string
```

정수를 글로.

- TS와 다른 점: 진법 인자 없음.
- 예: `(42).toString()`

## x.toString

```ts
x.toString(): string
```

실수를 글로(JS와 같은 모양).

- TS와 다른 점: 진법 인자 없음.
- 예: `(0.1 + 0.2).toString()`

## x.toFixed

```ts
x.toFixed(digits: int): string
```

소수 `digits`자리 글(0~100, 정확한 10진 값으로 반올림).

- 예: `(1.005).toFixed(2)`

## Math.abs

```ts
Math.abs<T>(x: T): T
```

절댓값. `int`면 `int`, `float`면 `float`.

- 예: `Math.abs(-3)`

## Math.sign

```ts
Math.sign<T>(x: T): T
```

부호(-1·0·1). `int`면 `int`, `float`면 `float`.

- 예: `Math.sign(-3)`

## Math.min

```ts
Math.min<T>(...values: T[]): T
```

가장 작은 값(1개 이상, 모두 `int`이거나 모두 `float`).

- TS와 다른 점: 인자 0개는 안 됨.
- 예: `Math.min(3, 1, 2)`

## Math.max

```ts
Math.max<T>(...values: T[]): T
```

가장 큰 값(1개 이상).

- TS와 다른 점: 인자 0개는 안 됨.
- 예: `Math.max(3, 1, 2)`

## Math.pow

```ts
Math.pow(x: float, y: float): float
```

거듭제곱(JS의 NaN·무한대 규칙).

- 예: `Math.pow(2.0, 10.0)`

## Math.atan2

```ts
Math.atan2(y: float, x: float): float
```

아크탄젠트(두 인자).

- 예: `Math.atan2(1.0, 1.0)`

## Math.hypot

```ts
Math.hypot(...values: float[]): float
```

제곱합의 제곱근.

- 예: `Math.hypot(3.0, 4.0)`

## Number.isInteger

```ts
Number.isInteger(x: float): boolean
```

정수값인 실수인지.

- 예: `Number.isInteger(2.0)`

## Number.isSafeInteger

```ts
Number.isSafeInteger(x: float): boolean
```

±(2^53−1) 안의 정수값인지.

- 예: `Number.isSafeInteger(9007199254740991.0)`

## Number.isFinite

```ts
Number.isFinite(x: float): boolean
```

유한한지.

- 예: `Number.isFinite(1.0)`

## Number.isNaN

```ts
Number.isNaN(x: float): boolean
```

NaN인지.

- 예: `Number.isNaN(Number.NaN)`

## Math.acos

```ts
Math.acos(x: float): float
```

삼각·쌍곡 함수(끝자리는 근삿값, 명세가 허용).

## Math.acosh

```ts
Math.acosh(x: float): float
```

삼각·쌍곡 함수(끝자리는 근삿값, 명세가 허용).

## Math.asin

```ts
Math.asin(x: float): float
```

삼각·쌍곡 함수(끝자리는 근삿값, 명세가 허용).

## Math.asinh

```ts
Math.asinh(x: float): float
```

삼각·쌍곡 함수(끝자리는 근삿값, 명세가 허용).

## Math.atan

```ts
Math.atan(x: float): float
```

삼각·쌍곡 함수(끝자리는 근삿값, 명세가 허용).

## Math.atanh

```ts
Math.atanh(x: float): float
```

삼각·쌍곡 함수(끝자리는 근삿값, 명세가 허용).

## Math.cbrt

```ts
Math.cbrt(x: float): float
```

세제곱근.

## Math.ceil

```ts
Math.ceil(x: float): float
```

올림.

## Math.cos

```ts
Math.cos(x: float): float
```

삼각·쌍곡 함수(끝자리는 근삿값, 명세가 허용).

## Math.cosh

```ts
Math.cosh(x: float): float
```

삼각·쌍곡 함수(끝자리는 근삿값, 명세가 허용).

## Math.exp

```ts
Math.exp(x: float): float
```

e의 거듭제곱.

## Math.expm1

```ts
Math.expm1(x: float): float
```

`exp(x) - 1`.

## Math.floor

```ts
Math.floor(x: float): float
```

내림.

## Math.fround

```ts
Math.fround(x: float): float
```

가장 가까운 32비트 실수.

## Math.log

```ts
Math.log(x: float): float
```

자연로그.

## Math.log10

```ts
Math.log10(x: float): float
```

상용로그.

## Math.log1p

```ts
Math.log1p(x: float): float
```

`log(1 + x)`.

## Math.log2

```ts
Math.log2(x: float): float
```

밑이 2인 로그.

## Math.round

```ts
Math.round(x: float): float
```

반올림(JS 규칙: `-2.5` → `-2`).

## Math.sin

```ts
Math.sin(x: float): float
```

삼각·쌍곡 함수(끝자리는 근삿값, 명세가 허용).

## Math.sinh

```ts
Math.sinh(x: float): float
```

삼각·쌍곡 함수(끝자리는 근삿값, 명세가 허용).

## Math.sqrt

```ts
Math.sqrt(x: float): float
```

제곱근.

## Math.tan

```ts
Math.tan(x: float): float
```

삼각·쌍곡 함수(끝자리는 근삿값, 명세가 허용).

## Math.tanh

```ts
Math.tanh(x: float): float
```

삼각·쌍곡 함수(끝자리는 근삿값, 명세가 허용).

## Math.trunc

```ts
Math.trunc(x: float): float
```

소수 버림.

## Math.E

```ts
Math.E: float
```

상수.

## Math.LN10

```ts
Math.LN10: float
```

상수.

## Math.LN2

```ts
Math.LN2: float
```

상수.

## Math.LOG10E

```ts
Math.LOG10E: float
```

상수.

## Math.LOG2E

```ts
Math.LOG2E: float
```

상수.

## Math.PI

```ts
Math.PI: float
```

상수.

## Math.SQRT1_2

```ts
Math.SQRT1_2: float
```

상수.

## Math.SQRT2

```ts
Math.SQRT2: float
```

상수.

## Number.EPSILON

```ts
Number.EPSILON: float
```

상수.

## Number.MAX_SAFE_INTEGER

```ts
Number.MAX_SAFE_INTEGER: int
```

상수.

## Number.MAX_VALUE

```ts
Number.MAX_VALUE: float
```

상수.

## Number.MIN_SAFE_INTEGER

```ts
Number.MIN_SAFE_INTEGER: int
```

상수.

## Number.MIN_VALUE

```ts
Number.MIN_VALUE: float
```

상수.

## Number.NEGATIVE_INFINITY

```ts
Number.NEGATIVE_INFINITY: float
```

상수.

## Number.NaN

```ts
Number.NaN: float
```

상수.

## Number.POSITIVE_INFINITY

```ts
Number.POSITIVE_INFINITY: float
```

상수.
