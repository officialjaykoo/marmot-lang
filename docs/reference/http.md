# HTTP

> 이 파일은 `marmot doc`이 컴파일러의 표준 함수 정의(`crates/marmot/src/std.rs`, `reference.rs`)에서 만든다. 손으로 고치지 않는다.

HTTP 서버 진입점 `handle`과 `http.*`. `marmot run f.marmot.ts --port 8080 --db 파일`.

## http.match

```ts
http.match(req: HttpRequest, method: string, pattern: string): Option<{ 이름: string, … }>
```

메서드가 같고 `:이름`이 아닌 조각이 모두 같으면 `:이름` 조각들을 필드로 하는 레코드(퍼센트 디코딩). 패턴은 문자열 리터럴이고 결과 타입은 패턴에서 나온다: `"/todos/:id"` → `Option<{ id: string }>`, 그래서 `m.value.id`. 서버 진입점은 `export function handle(req: HttpRequest, …능력): HttpResponse`.

- TS와 다른 점: Express식 라우터 대신 함수 하나.
- 예: `http.match({ method: "GET", path: "/todos/7", query: map.empty<string, string>(), headers: map.empty<string, string>(), body: "" }, "GET", "/todos/:id")`

## http.json

```ts
http.json(status: int, value: Json): HttpResponse
```

`Json` 값을 본문으로 하는 응답(`content-type: application/json`). 헤더를 더하려면 `{ ...res, headers: map.set(res.headers, "location", url) }`.

- TS와 다른 점: 웹 표준 `Response.json(value, { status })` 대신.
- 예: `http.json(201, json.encode({ id: "n1" }))`

## http.text

```ts
http.text(status: int, text: string): HttpResponse
```

글 본문 응답(`content-type: text/plain; charset=utf-8`).

- TS와 다른 점: `new Response(text, { status })` 대신.
- 예: `http.text(200, "pong")`

## http.empty

```ts
http.empty(status: int): HttpResponse
```

본문·헤더 없는 응답(`204 No Content` 등).

- TS와 다른 점: `new Response(null, { status })` 대신.
- 예: `http.empty(204)`
