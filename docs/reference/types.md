# 표준 타입

> 이 파일은 `marmot doc`이 컴파일러의 표준 함수 정의(`crates/marmot/src/std.rs`, `reference.rs`)에서 만든다. 손으로 고치지 않는다.

import 없이 쓰는 타입.

## Check

```ts
type Check = { at: string; message: string; ok: boolean }
```

`assertEqual`·`assertTrue`의 결과.

## Cli

```ts
type Cli = { args: string[]; flags: Map<string, string> }
```

`main`이 받는 명령줄 인자와 `--이름 값` 플래그.

## DbError

```ts
type DbError = "DUPLICATE_ID" | "NOT_FOUND"
```

`db` 오류.

## Exit

```ts
type Exit = { code: int; stderr: string; stdout: string }
```

`main`이 돌려주는 종료 코드와 출력.

## FsError

```ts
type FsError = "NOT_FOUND" | "NOT_A_DIR" | "OUTSIDE_ROOT" | "IO_ERROR"
```

`fs` 오류.

## HttpRequest

```ts
type HttpRequest = { body: string; headers: Map<string, string>; method: string; path: string; query: Map<string, string> }
```

HTTP 요청(`handle`의 인자). `headers`의 이름은 소문자, 같은 이름이 여럿이면 `, `로 이어 붙임.

## HttpResponse

```ts
type HttpResponse = { body: string; headers: Map<string, string>; status: int }
```

HTTP 응답(`handle`의 결과): 웹 표준 `Response`처럼 `status`·`headers`·`body`(글). `http.json`·`http.text`·`http.empty`로 만든다.

## Json

```ts
type Json = { kind: "null" } | { kind: "bool"; value: boolean } | { kind: "number"; value: float } | { kind: "string"; value: string } | { items: Json[]; kind: "array" } | { fields: Map<string, Json>; kind: "object" }
```

JSON 값.

## NetError

```ts
type NetError = "INVALID_URL" | "NETWORK_ERROR" | "TIMEOUT"
```

`net` 오류.

## NetResponse

```ts
type NetResponse = { body: string; status: int }
```

`net.get`의 응답(본문은 UTF-8).

## Option

```ts
type Option<T> = { kind: "some"; value: T } | { kind: "none" }
```

없을 수 있는 값. `if (o.kind === "some")` 안에서 `o.value`.

## Result

```ts
type Result<T, E> = { kind: "ok"; value: T } | { kind: "err"; error: E }
```

실패할 수 있는 결과. 버리면 오류.

## Table

```ts
type Table = Table<T>
```

DB 표(`table<T>(name)`). `T`에는 `id: string`이 필요.

## Worker

```ts
type Worker = Worker<In, Out>
```

워커(`workers.start`로만 생김): `In`을 받아 `Out`으로 답한다.
