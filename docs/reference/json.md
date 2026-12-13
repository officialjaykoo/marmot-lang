# JSON

> 이 파일은 `mmx doc`이 컴파일러의 표준 함수 정의(`crates/mmx/src/std.rs`, `reference.rs`)에서 만든다. 손으로 고치지 않는다.

`Json` 값과 `json.*`.

## json.parse

```ts
json.parse(text: string): Result<Json, string>
```

JSON 글을 `Json` 값으로.

- TS와 다른 점: `JSON.parse`의 예외 대신 `Result`.
- 예: `json.parse("[1, 2]")`

## json.stringify

```ts
json.stringify(value: Json): string
```

`Json` 값을 JSON 글로.

- TS와 다른 점: `JSON.stringify` 대신.
- 예: `json.stringify(json.encode(1))`

## json.encode

```ts
json.encode<T>(value: T): Json
```

아무 값(레코드·배열·Map…)을 `Json`으로. `decimal`은 문자열.

- 예: `json.encode({ id: "a", done: false })`

## json.get

```ts
json.get(value: Json, key: string): Option<Json>
```

객체의 필드.

- 예: `json.get(json.encode({ a: 1 }), "a")`
