# HTTP

> 이 파일은 `mmx doc`이 컴파일러의 표준 함수 정의(`crates/mmx/src/std.rs`, `reference.rs`)에서 만든다. 손으로 고치지 않는다.

HTTP 서버 진입점 `handle`과 `http.*`. `mmx run f.mmx.ts --port 8080 --db 파일`.

## http.match

```ts
http.match(req: HttpRequest, method: string, pattern: string): Option<Map<string, string>>
```

메서드가 같고 `:이름`이 아닌 조각이 모두 같으면 `:이름` 조각들(퍼센트 디코딩). 서버 진입점은 `export function handle(req: HttpRequest, …능력): HttpResponse`.

- TS와 다른 점: Express식 라우터 대신 함수 하나.
- 예: `http.match({ method: "GET", path: "/todos/7", query: map.empty<string, string>(), body: "" }, "GET", "/todos/:id")`
