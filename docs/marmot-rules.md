# MarmotLang 규칙 한 장 요약

TS 문법의 부분집합이다. TS처럼 쓰되 아래 규칙만 다르다. **여기에 없는 규칙은 검증기에도 없다.** 기준 설계: `docs/spec/08-redesign.md`.

## 1. 파일·명령

- 소스는 `.mmx.ts` 파일. 다른 파일은 `import { a, B } from "./x.mmx.ts";`로 가져온다: 경로는 `./`·`../`로 시작하고 `.mmx.ts`로 끝나며, 이름 바꾸기(`as`)·default·`* as`는 없다. `export`한 맨 위 `type`·`function`·`const`만 가져올 수 있고, import는 한 방향으로만 흐른다(순환 금지). 표준 함수·타입은 import 없이 보인다.
- `mmx check f.mmx.ts [--format json] [--effects]` 검증만 · `mmx ir f.mmx.ts` MMX-IR 덤프 · `mmx build f.mmx.ts [--out 폴더]` TS 출력 · `mmx build --target native f.mmx.ts` 실행 파일(아래 6절, C 링커 필요 — 런타임 라이브러리는 `mmx` 옆에) · `mmx test [파일·폴더]` 테스트 · `mmx run f.mmx.ts [인자] [--이름 값]` 실행 (Bun 필요): `main`은 인자·플래그를 받고, `handle`은 HTTP 서버(`--port`, `--db`), 그 밖에는 `mmx run f.mmx.ts 함수 '{"인자": 값}'`.
- 모듈 맨 위에는 `type`, `function`, `const`만 둔다. 함수는 매개변수·반환 타입을 꼭 적는다.

## 2. 타입

`int`(±2^53−1 정수) · `float` · `decimal`(정확한 소수) · `boolean` · `string` · 문자열 리터럴 `"A"` · `T[]` · `Map<K, V>`(K는 string·int) · 레코드 `{ a: T; b: U }` · 유니온 `A | B` · `Option<T>` · `Result<T, E>` · `Json` · 능력 `Fs`·`Db`·`Net`·`Rand`·`Clock` · `Table<T>`.

- `Option<T> = { kind: "some"; value: T } | { kind: "none" }`, `Result<T, E> = { kind: "ok"; value: T } | { kind: "err"; error: E }`.
- `Json = { kind: "null" } | { kind: "bool"; value: boolean } | { kind: "number"; value: float } | { kind: "string"; value: string } | { kind: "array"; items: Json[] } | { kind: "object"; fields: Map<string, Json> }`.
- 판별 유니온은 `kind` 같은 문자열 리터럴 필드로 나눈다. `if (x.kind === "some")`, `switch (x.kind)` 안에서 `x`가 그 갈래로 좁혀진다 (`const`·매개변수만).
- 타입을 알 수 없는 빈 값(`[]`, `none()`, `map.empty()`)은 변수에 타입을 적거나 타입 인자를 준다: `const xs: string[] = [];`, `map.empty<string, int>()`.
- 제네릭: 맨 위 `type Box<T> = { value: T }`, `function first<T>(xs: T[]): Option<T>`. 타입 매개변수에는 제약(`extends`)·기본값이 없고, 함수 안에서 `T`는 속을 모르는 값이다(넘기기·담기·`equals`만). 호출할 때 타입은 추론하거나 `first<int>(xs)`로 준다. `json.encode`·`table`에는 `T`가 든 타입을 쓸 수 없다.

## 3. TS와 다른 점

| TS에선 | 여기선 |
|---|---|
| `any`, `unknown`, `number` | 정확한 타입, `int`·`float`·`decimal` |
| `null`, `undefined`, `?.`, `??`, `a?: T` | `Option<T>`, `unwrapOr(o, 기본값)` |
| `throw`, `try/catch` | `Result<T, E>`: `return err("CODE")`, 부른 쪽이 `r.kind` 확인 |
| `class`, `this`, `new`, `interface`, `extends`, `enum` | `type` 레코드·리터럴 유니온 + 함수 |
| `==`, `!=` | `===`, `!==` (기본값끼리만). 레코드·배열·Map은 `equals(a, b)` |
| `arr.push(x)`, `o.f = x`, `m.set(k, v)`, `arr.sort()` | 새 값: `[...arr, x]`, `{ ...o, f: x }`, `map.set(m, k, v)`, `arr.toSorted(cmp)` |
| `s.length`, `s[i]`, `s.slice(a, b)` | `str.len(s)`(코드 포인트 수), `str.chars(s)`, `str.slice(s, a, b)` |
| `arr[i]` → `T \| undefined` | `arr[i]` → `Option<T>`, `m.get(k)` → `Option<V>` |
| `"a" + 1`, `if (str)`, `+s` | 템플릿 `` `a${n}` ``, 조건은 `boolean`만, `toInt(s)` |
| `a < b` (문자열) | `str.compare(a, b) < 0` (코드 포인트 순서) |
| `int / int`, `int + float` | `intDiv(a, b)`, `toFloat(n)` |
| `decimal + decimal` | `dec.add(a, b)` 등 |
| `parseInt`, `parseFloat`, `JSON.parse`, `Math.*`, `String(x)` | `toInt`, `str.toFloat`, `json.parse`, 삼항식, 템플릿·`str.fromInt` |
| `console`, `process`, `fetch`, `Date.now`, `Math.random` | 능력 매개변수 (5절) |
| `async`/`await`, `Promise` | 없음. I/O는 동기처럼 |
| `while`, `do`, `for...in`, 재귀 | `for (const x of 배열·Map·range(a, b))`, `for (let i = a; i < b; i++)` |
| 화살표 함수를 변수에 담기, 함수 안 함수 | 화살표 함수는 표준 함수의 인자로만, 함수는 맨 위에 |
| `case`가 아래로 흘러감, 닫힌 유니온에 `default` | 각 `case`는 `return`·`break`로 끝남, 닫힌 유니온엔 `default` 금지, 열린 `string`엔 `default` 필수 |
| `T extends U`, 기본 타입 인자, 제네릭 화살표 함수, `as`, `!`, 튜플, `&` | 없음 (단순 제네릭만) |
| 정규식 `/x/g` | 플래그 없는 정규식, `re.test(s)`·`s.split(re)`에만 |

- 지역 `let`은 다시 묶을 수 있다(`x = x + 1`, `x += 1`, `x++`). `const`·매개변수·반복 변수는 안 된다.
- `Result`를 돌려주는 호출의 결과를 버리면 오류다.
- 함수의 모든 경로가 `return` 해야 한다.

## 4. 표준 함수 (인자 순서 그대로)

- 전역: `some(v)`, `none()`, `ok(v)`, `err(e)`, `unwrapOr(o, d)`, `equals(a, b)`, `range(a, b): int[]`(a 이상 b 미만), `toInt(s): Option<int>`, `toFloat(n: int): float`, `floatToInt(x): Option<int>`, `intDiv(a, b): int`, `table(name): Table<T>`(변수에 `Table<T>` 적기, T에 `id: string` 필요).
- `str.len(s)`, `str.chars(s): string[]`, `str.compare(a, b): int`, `str.stripPrefix(s, p): Option<string>`, `str.stripSuffix(s, p): Option<string>`, `str.slice(s, a, b)`(코드 포인트 a 이상 b 미만, 범위 밖은 잘라 맞춤), `str.toFloat(s): Option<float>`(`-1.5`, `2e3` 꼴만), `str.fromInt(n)`, `str.fromFloat(x)`.
- 문자열 메서드: `trim()`, `toLowerCase()`, `toUpperCase()`, `startsWith(p)`, `endsWith(p)`, `includes(p)`, `split(구분자 또는 정규식)`, `replaceAll(a, b)`.
- 정규식: `/^\d+$/.test(s)`.
- 배열: `.length`, `map((x, i) => ...)`, `filter(...)`, `some(...)`, `every(...)`, `includes(x)`(기본값 배열), `join(sep)`(string[]), `slice(a, b)`, `toSorted((a, b) => int)`.
- 리스트(불변 배열): `list.map(xs, (x) => y)`, `list.filter(xs, (x) => boolean)`, `list.fold(xs, 처음값, (acc, x) => acc)`, `list.get(xs, i): Option<T>`, `list.set(xs, i, x): Option<T[]>`(새 배열, 범위 밖은 `none()`).
- Map: `m.get(k): Option<V>`, `m.has(k)`, `m.size`, `map.empty()`, `map.get(m, k): Option<V>`, `map.set(m, k, v): Map`, `map.keys(m): K[]`, `map.values(m): V[]`, `map.map(m, (k, v) => u)`, `map.filter(m, (k, v) => boolean)`, `map.fold(m, 처음값, (acc, k, v) => acc)` (모두 넣은 순서).
- 이름공간 이름(`str`·`list`·`map`·`dec`·`json`·`http`)은 함수 이름으로 써도 된다. `list.map(...)`은 언제나 표준 함수다. 지역 변수는 이름공간을 가린다.
- decimal: `dec.parse(s): Option<decimal>`, `dec.lit("1.50")`(리터럴만), `dec.fromInt(n)`, `dec.add(a, b)`, `dec.sub(a, b)`, `dec.mul(a, b)`, `dec.cmp(a, b): int`(-1·0·1), `dec.toString(d)`(소수 자리 유지).
- JSON: `json.parse(text): Result<Json, string>`, `json.stringify(v: Json): string`, `json.encode(값): Json`(decimal은 문자열), `json.get(v, key): Option<Json>`.
- HTTP: `http.match(req, "GET", "/v1/notes/:id"): Option<Map<string, string>>`.
- 테스트: `assertEqual(실제, 기대): Check`(`equals`로 비교), `assertTrue(조건): Check`. `Check = { ok: boolean; message: string; at: string }`.

## 5. 능력 (부작용은 이것으로만)

함수가 능력 값을 매개변수로 받아야 그 일을 할 수 있다. 능력은 레코드·배열·`const`·`let`에 담거나 돌려줄 수 없다.

- `fs: Fs` (작업 폴더 기준, 절대 경로·`..`는 `OUTSIDE_ROOT`): `fs.readText(path): Result<string, FsError>`, `fs.writeText(path, text): Result<int, FsError>`(쓴 글자 수), `fs.listFiles(dir): Result<string[], FsError>`(아래 모든 파일, `/` 구분 상대 경로, 코드 포인트 순). `FsError = "NOT_FOUND" | "NOT_A_DIR" | "OUTSIDE_ROOT" | "IO_ERROR"`.
- `db: Db`: `db.get(t, id): Option<T>`, `db.all(t): T[]`(id 순), `db.insert(t, row): Result<T, DbError>`, `db.update(t, row): Result<T, DbError>`. `DbError = "DUPLICATE_ID" | "NOT_FOUND"`.
- `rand: Rand`: `rand.uuid(): string` · `clock: Clock`: `clock.nowMs(): int`.
- `net: Net`: `net.get(url): Result<NetResponse, NetError>`(HTTP GET 하나, 리다이렉트 따라감, 10초 제한). `NetResponse = { status: int; body: string }`(404 등도 `ok`), `NetError = "INVALID_URL" | "NETWORK_ERROR" | "TIMEOUT"`(http·https만).

## 6. 진입점

- 함수: `export function name(...): Result<T, E>` — 실패 코드는 `E`(문자열 리터럴 유니온).
- CLI: `export function main(cli: Cli, fs: Fs): Exit` (능력은 필요한 것만; `db: Db`는 `--db` 파일, 없으면 메모리) — `Cli = { args: string[]; flags: Map<string, string> }`, `Exit = { code: int; stdout: string; stderr: string }`.
- HTTP: `export function handle(req: HttpRequest, db: Db, rand: Rand): HttpResponse` — `HttpRequest = { method: string; path: string; query: Map<string, string>; body: string }`, `HttpResponse = { status: int; body: Json }`. 능력 매개변수는 필요한 것만, 순서 자유.

- 값 하나: `export function main(): int`(또는 `boolean`) — 매개변수 없이 값을 계산해 한 줄로 찍는다. 네이티브 출력(`--target native`)은 이 진입점과 `main(cli: Cli, …능력): Exit`를 다루고, 언어 전체(문자열·`float`·`decimal`·배열·Map·레코드·유니온·`switch`·제네릭·화살표 함수)·정규식과 능력 `Fs`·`Rand`·`Clock`·`Net`·`Db`를 TS 출력과 같은 결과로 만든다. 아직 안 되는 것 — `handle`·함수 진입점, `http.match`, `assertEqual`·`assertTrue`(`mmx test`) — 은 위치와 함께 거부한다(TS 출력은 된다). `decimal`이 i128 범위를 넘으면 네이티브만 멈춘다.
- 실행 중 멈춤(int 넘침, 0으로 나누기)은 stderr에 `mmx: <이유>`를 쓰고 종료 코드 101로 끝난다(TS·네이티브 같음).
- 테스트: `*.test.mmx.ts` 파일의 `test`로 시작하는 맨 위 함수 `function testName(): Check[]`(매개변수 없음). `mmx test`가 찾아 실행하고, 실패한 Check마다 그 줄 위치를 보여 준다. 실행 중 멈춤(int 넘침 등)도 실패다.

## 7. 보장하는 것 / 하지 않는 것

- 보장: 타입이 맞음, null·undefined 없음, 처리 안 한 `Result` 없음, 빠진 `switch` 갈래 없음, 부작용은 시그니처의 능력으로만, 모든 함수가 끝남(재귀·`while` 없음).
- 보장 안 함 (실행 중 멈춤): `int` 넘침, 0으로 나누기·나머지(`intDiv`, `%`), 메모리 부족, 요구사항과 다른 논리.

## 8. 오류 코드

| 코드 | 뜻 |
|---|---|
| MMX-E100 | `any`·`unknown`·`never`·`object` 타입 없음 |
| MMX-E101 | `null`·`undefined`·`?.`·`??`·선택 속성·선택 매개변수 없음 |
| MMX-E102 | `throw`·`try` 없음 |
| MMX-E103 | `class`·`this`·`new`·`interface`·`extends` 없음 |
| MMX-E104 | `==`·`!=` 없음 |
| MMX-E105 | `number` 타입 없음 |
| MMX-E106 | 값을 고칠 수 없음 (필드·인덱스 대입, `push`·`sort`·`set` 등, 모듈 전역 `let`) |
| MMX-E107 | 문자열 `.length`·`s[i]` 없음 |
| MMX-E108 | TS 전역 함수(`parseInt`, `JSON`, `Math`, `String` ...) 없음 |
| MMX-E109 | `async`·`await`·`Promise`·generator 없음 |
| MMX-E110 | 지원하지 않는 타입 문법(`enum`, `as`, `!`, 튜플, `&`, 조건부·매핑 타입 ...) |
| MMX-E111 | `import`·`export default`·`export { }` 없음 |
| MMX-E112 | `var` 없음 |
| MMX-E113 | 함수 값 제한(화살표 함수는 호출 인자로만, 함수 안 함수·기본값·나머지 매개변수 없음) |
| MMX-E114 | 그 밖의 지원하지 않는 문법(구조 분해, 비트 연산, `typeof`, `in`, 쉼표 ...) |
| MMX-E115 | 정규식 제한(플래그 없음, `test`·`split`에만) |
| MMX-E116 | 타입 매개변수 제약·기본값, 제네릭 화살표 함수 없음 |
| MMX-E117 | 순환 import |
| MMX-E118 | 가져올 파일·이름이 없거나 export되지 않음 |
| MMX-E199 | TS 문법 오류 |
| MMX-E200 | 없는 이름 |
| MMX-E201 | 타입이 맞지 않음 |
| MMX-E202 | `int`·`float` 섞기, `int / int` |
| MMX-E203 | `decimal`에 연산자 사용 |
| MMX-E204 | 암묵적 형변환(문자열 + 다른 값, 조건이 `boolean`이 아님, 문자열 `<`) |
| MMX-E205 | 없는 필드·메서드·표준 함수 |
| MMX-E206 | `Option`·`Result`를 열지 않고 `.value`·`.error` 사용 |
| MMX-E207 | `Result`를 버림 |
| MMX-E208 | `switch` 갈래 문제(빠짐, 흘러 내려감, 겹침, `default` 규칙) |
| MMX-E209 | 레코드·배열·Map에 `===` 사용 |
| MMX-E210 | 다시 묶을 수 없는 이름(`const`·매개변수·반복 변수) |
| MMX-E211 | 타입을 알 수 없음(타입을 적으세요) |
| MMX-E212 | 인자 개수 |
| MMX-E213 | 잘못된 리터럴 |
| MMX-E214 | 같은 이름 두 번, 예약된 이름 |
| MMX-E215 | 진입 함수(`main`·`handle`) 모양 |
| MMX-E300 | 전역 I/O(`console`, `process`, `fetch`, `Date` ...) 없음 |
| MMX-E301 | 능력 값 유출(담기·돌려주기·다시 묶기) |
| MMX-E302 | 능력 타입은 함수 매개변수에만 |
| MMX-E400 | `while`·`do` 없음 |
| MMX-E401 | 재귀 없음 |
| MMX-E402 | `for` 형태 제한 |
| MMX-E403 | 반복 변수·반복 범위를 본문에서 바꿈 |
| MMX-E404 | 모든 경로가 `return` 하지 않음 |
