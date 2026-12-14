# JSON

> 이 파일은 `marmot doc`이 컴파일러의 표준 함수 정의(`crates/marmot/src/std.rs`, `reference.rs`)에서 만든다. 손으로 고치지 않는다.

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

아무 값(레코드·배열·Map…)을 `Json`으로. `decimal`은 문자열. 레코드 필드는 **이름 순**(`{ id, title, done }` → `{"done":…,"id":…,"title":…}`): 레코드 타입에는 필드 순서가 없어서(같은 필드면 같은 타입) 늘 같은 글이 나오게 정한 규칙이다. `Map`과 `json.parse`로 읽은 객체는 넣은 순서(JS와 같음).

- TS와 다른 점: `JSON.stringify`는 객체를 만든 순서라 다르다 — 그래서 이름이 `json.encode`.
- 예: `json.encode({ id: "a", done: false })`

## json.decode

```ts
json.decode<T>(text: string): Result<T, string>
```

JSON 글을 타입 `T`의 값으로 읽고 검사(`json.decode<T>(text)`). 맞지 않으면 어디가 왜 틀렸는지(`$.items[2].title: expected a string, got a number`). 없는 `Option` 필드와 `null`은 없음, 모르는 필드는 무시, `decimal`은 문자열이나 수. 리터럴 타입(`"home" | "work"`)도 검사.

- TS와 다른 점: `JSON.parse(text) as T`의 검사 없는 단언 대신.
- 예: `json.decode<Note>("{\"id\": \"n1\", \"text\": \"hi\"}")`

## json.get

```ts
json.get(value: Json, key: string): Option<Json>
```

객체의 필드.

- 예: `json.get(json.encode({ a: 1 }), "a")`
