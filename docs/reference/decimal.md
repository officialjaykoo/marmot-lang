# decimal

> 이 파일은 `marmot doc`이 컴파일러의 표준 함수 정의(`crates/marmot/src/std.rs`, `reference.rs`)에서 만든다. 손으로 고치지 않는다.

정확한 소수 `decimal`과 `dec.*`.

## dec.parse

```ts
dec.parse(s: string): Option<decimal>
```

정확한 소수 글을 `decimal`로.

- TS와 다른 점: TS에는 없음.
- 예: `dec.parse("19.99")`

## dec.lit

```ts
dec.lit(s: string): decimal
```

리터럴 글로 만드는 `decimal`.

- TS와 다른 점: TS에는 없음.
- 예: `dec.lit("1.50")`

## dec.fromInt

```ts
dec.fromInt(n: int): decimal
```

정수를 `decimal`로.

- 예: `dec.fromInt(3)`

## dec.add

```ts
dec.add(a: decimal, b: decimal): decimal
```

더하기.

- TS와 다른 점: `+`는 쓰지 않는다.
- 예: `dec.add(dec.lit("0.1"), dec.lit("0.2"))`

## dec.sub

```ts
dec.sub(a: decimal, b: decimal): decimal
```

빼기.

- 예: `dec.sub(dec.lit("1"), dec.lit("0.5"))`

## dec.mul

```ts
dec.mul(a: decimal, b: decimal): decimal
```

곱하기.

- 예: `dec.mul(dec.lit("1.5"), dec.fromInt(2))`

## dec.round

```ts
dec.round(d: decimal, places: int): decimal
```

소수 `places`자리(0~38)로 반올림: 반은 0에서 먼 쪽(2.345 → 2.35, -2.345 → -2.35). 자리가 더 많으면 0을 붙인다. `dec.mul`은 자리가 더해지므로 곱셈을 되풀이할 때 쓴다(38자리를 넘으면 실행 중 멈춤).

- TS와 다른 점: TS에는 decimal이 없다.
- 예: `dec.round(dec.mul(dec.lit("19.99"), dec.lit("0.075")), 2)`

## dec.cmp

```ts
dec.cmp(a: decimal, b: decimal): int
```

비교(-1·0·1).

- TS와 다른 점: `<`는 쓰지 않는다.
- 예: `dec.cmp(dec.lit("1"), dec.lit("2"))`

## dec.toString

```ts
dec.toString(d: decimal): string
```

글로(소수 자리 유지).

- 예: `dec.toString(dec.lit("1.50"))`
