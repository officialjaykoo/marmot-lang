# [MarmotLang] 01. MMX-IR v0.1 JSON Schema 및 참조 샘플 명세서

> **⚠ 08 문서로 대체됨 (2026-12-12) — 이전 설계 기록.** 이 문서는 v0.4의 JSON 소스 형식(MMX-IR v0.1 `.mmx.json`) 명세다. 새 설계에서 프로그램은 TS 문법의 부분집합(`.mmx.ts`)으로 쓰고, MMX-IR은 사람이 쓰지 않는 **컴파일러 내부 표현**이다([08 문서](08-redesign.md) 3장·4.2절). 이 문서는 기존 TS 구현(`src/`)과 `fixtures/`를 읽을 때 참고용으로만 남긴다.

- **상위 기준 문서:** MarmotLang (mmx) 프로젝트 방향성 및 상세 설계 명세서 v0.4 (`00-project-design.md`)
- **문서 목적:** AI 코딩 에이전트(도구 무관)와 인간 개발자가 `MMX-IR` 파서, Zod/JSON Schema 검증기, 샘플 픽스처, 트랜스파일러를 모호함 없이 구현할 수 있도록 IR 데이터 구조, 타입 시스템, 제어 경계 및 참조 샘플을 엄밀하게 명세한다.
- **스키마 버전:** `0.1`
- **작성일:** 2026-12-06 (KST) / **개정일:** 2026-12-11 (KST) — 범용 확장(`fn`·`command`·`fs`·신규 op 8종) 반영, `schema_version`은 하위 호환이라 `0.1` 유지
- **라이선스:** MIT License

## 1. MMX-IR 설계 규칙 및 파일 분할 구조

### 1.1 멀티 파일 모듈 규칙

`MMX-IR`은 거대한 단일 JSON 파일을 금지하고, 기능·도메인 단위의 `.mmx.json` 파일로 분리한다.

| 파일 경로 패턴 | kind 값 | 책임 범위 |
| --- | --- | --- |
| `ir/models/<domain>.mmx.json` | `"model"` | DB 테이블(DDL 원천), 엔티티 필드, 인덱스, Enum, 도메인 에러 코드, 외부 Capability·환경변수 선언 |
| `ir/endpoints/<name>.mmx.json` | `"endpoint"` | HTTP API 라우트, 입출력 검증, RBAC, 거시적 오케스트레이션(트랜잭션·병렬·재시도), 계약 테스트 |
| `ir/jobs/<name>.mmx.json` | `"job"` | ETL 배치·비동기 워커, 스트리밍 소스/싱크, 동시성 제한, Exponential Backoff, Dead-Letter Queue(DLQ) |
| `ir/fns/<name>.mmx.json` (v0.4) | `"fn"` | HTTP·CLI와 무관한 강타입 재사용 함수. `endpoint`·`command`·`job`·다른 `fn`에서 `call`로 호출 |
| `ir/commands/<name>.mmx.json` (v0.4) | `"command"` | 명령줄 프로그램: 인자(`args`)·플래그(`flags`)·종료 코드·표준출력, 계약 테스트 |
| `ir/types/<name>.mmx.json` (M13) | `"type"` | 이름 있는 레코드 또는 태그 합 타입. 다른 문서가 `{ "type": "ref", "name": "<id>" }`로 참조 |
| `assets/<경로>` (M15) | (문서 아님) | 읽기 전용 텍스트 자산. 하위 폴더 허용. 식 안에서 `asset.text('<경로>')`로 읽는다(3.7절) |

**폴더 이름 공간 (M15, 2026-12-12, [06 문서](06-self-hosting.md) G6·G7).** `fns`·`types` 폴더 아래 하위 폴더에 둔 문서는 한정 이름을 가진다. `ir/fns/text/norm.mmx.json`의 `id`가 `norm`이면 이름은 `text/norm`이고, `ir/fns/` 바로 아래 문서는 `id` 그대로다. 폴더 이름은 `^[a-z][a-z0-9_]{0,48}$`(어기면 `MMX-E002`). `call.fn`·`map.fn`·`reduce.fn`·`{ "type": "ref", "name" }`은 항상 **전체 한정 이름**으로 쓴다(상대 조회 없음: 맨 `id`는 폴더 안을 보지 않는다). 다른 이름 공간이면 같은 `id`가 둘 있어도 되고, 한정 이름이 같은 `fn`(또는 `type`)이 둘이면 `MMX-E002` 중복이다. 규칙은 3.4절·3.7절.

### 1.2 전역 불변 규칙 (Hard Invariants)

- **스키마 버전 및 종류 선언:** 모든 `.mmx.json` 파일의 루트에는 `"schema_version": "0.1"`과 `"kind"`가 필수다.
- **노드 유일 식별자 보장:** 모든 오케스트레이션 스텝과 모델/엔드포인트에는 파일 내 유일한 `"id"`(패턴: `^[a-z][a-z0-9_]{1,48}$`)를 부여한다. 이 ID가 소스 맵 주석(`// @mmx-node: <file>#<id>`)과 의존성 영향 분석의 키가 된다.
- **재귀 스키마 금지:** JSON Schema 기반 제약 디코딩과의 충돌을 방지하기 위해, 스텝(`steps`) 내부에 중첩된 `Branch`/`Loop` 스텝 배열을 허용하지 않는다. 스텝 배열은 최대 깊이 1(flat sequence 또는 `transaction`/`parallel` 컨테이너 1단계)로 제한한다.
- **평문 시크릿 금지:** DB URL, API Key, Webhook Secret 등은 반드시 `{ "$env": "ENV_VAR_NAME" }` 객체 참조만 허용한다.
- **부동소수점 금융 연산 금지:** 금액·비율·정산 필드는 `number` 대신 내장 `decimal` 타입을 강제한다.

## 2. 내장 도메인 타입 및 표현식 규격

### 2.1 내장 타입 시스템 (TypeRef)

| MMX-IR 타입 | JSON 표현 | Drizzle (PostgreSQL / SQLite) 매핑 | TypeScript / Zod 매핑 | 비고 |
| --- | --- | --- | --- | --- |
| `string` | `{ "type": "string", "min"?, "max"?, "pattern"? }` | `text` / `varchar` | `string` / `z.string()` | 길이·정규식 제약 자동 반영 |
| `int` | `{ "type": "int", "min"?, "max"? }` | `integer` | `number` / `z.number().int()` | 32비트 정수 |
| `bigint` | `{ "type": "bigint" }` | `bigint({ mode: "bigint" })` | `bigint` / `z.coerce.bigint()` | 대형 식별자·카운터 |
| `decimal` | `{ "type": "decimal", "precision": 18, "scale": 2 }` | `numeric(18, 2)` (PG) / `text` (SQLite) | `Decimal` (`decimal.js` 또는 정수 최소단위 `bigint`) / 정규식 검증 문자열 | 부동소수점 오차 원천 차단 |
| `boolean` | `{ "type": "boolean" }` | `boolean` | `boolean` / `z.boolean()` | 기본 논리 불리언 값 |
| `uuid` | `{ "type": "uuid" }` | `uuid` (PG) / `text` (SQLite) | `string` / `z.string().uuid()` | PK 기본 권장 타입 |
| `timestamp` | `{ "type": "timestamp" }` | `timestamp({ withTimezone: true })` | `Date` / `z.coerce.date()` | UTC ISO-8601 직렬화 |
| `enum` | `{ "type": "enum", "values": ["A", "B"] }` | `pgEnum` / `text` | Union Literal / `z.enum([...])` | 문자열 열거형 |
| `json` | `{ "type": "json", "schema"?: ObjectSchema }` | `jsonb` (PG) / `text` (SQLite) | 엄격 타입 객체 / `z.object(...)` | `any` 금지, 스키마 미지정 시 `unknown` |
| `array` | `{ "type": "array", "items": TypeRef, "max"? }` | JSONB 또는 별도 관계 테이블 | `T[]` / `z.array(...)` | 최대 깊이 2 제한 |
| `ref` (M13) | `{ "type": "ref", "name": "<type id>", "nullable"? }` | 테이블 열로 쓸 수 없음 (`MMX-E001`) | `generated/types.ts`의 `type_<id>` / `Type_<id>` | `kind: "type"` 문서 참조. 없는 이름은 `MMX-E003` |
| `json_any` (M13) | `{ "type": "json_any", "nullable"? }` | 테이블 열로 쓸 수 없음 (`MMX-E001`) | `unknown` / `z.unknown()` | 검증 전의 아무 JSON. `json.kind`·`json.get`·`json.has`·`json.flatten`으로만 살펴본다 |
| `map` (M14) | `{ "type": "map", "values": TypeRef, "nullable"? }` | 테이블 열로 쓸 수 없음 (`MMX-E001`) | `Record<string, T>` / `z.record(z.string(), ...)` | 키가 문자열인 불변 사전(보통 JSON 객체). `map.*`로 읽고 새로 만든다. 최상위 TypeRef와 ObjectSchema 필드에 쓸 수 있고, `values`는 2단계 TypeRef |

`ref`·`json_any`는 정적 검사에서 `json` 값으로 다룬다. 이름 있는 타입의 필드 접근은 생성된 TypeScript의 타입 검사와 실행 시 Zod 검증으로 확인되고, 검증기가 필드 이름까지 따라가지는 않는다(M13의 한계).

### 2.2 제한된 TypeScript 단일 표현식 (Expr)

조건 판단(`guard`, `when`), 단순 값 매핑(`select`, `args`)에 사용하는 문자열 표현식이다.

- **허용 문법:** 산술/비교/논리 연산자(`+`, `-`, `*`, `/`, `===`, `!==`, `>`, `>=`, `<`, `<=`, `&&`, `||`, `!`), 삼항 연산자(`? :`), Null 병합(`??`), 프로퍼티 접근(`input.amount`, `steps.from_acc.balance`), 배열 순수 메서드(`.map`, `.filter`, `.reduce`, `.length`), 배열 리터럴(`[a, b]`), 내장 순수 헬퍼 네임스페이스:
  - 정밀 연산: `dec.*`(Decimal), `bint.*`(BigInt)
  - 보안·버전·시간: `sec.*`(SHA-256, 상수시간 비교, 서명), `ver.*`(semver), `time.*`
  - **경로·자산 (M15, [06 문서](06-self-hosting.md) G6):** `path.*`(join·dirname·basename·relative·normalize), `asset.text('<이름>')`. 3.7절
  - **범용 표준 라이브러리 (v0.4):** `str.*`(trim·lower·upper·split·join·replaceAll·slice·padStart·slugify 등), `arr.*`(len·first·last·unique·sortAsc·concat·flatten·range·sumInt·includes), `json.*`(stringify·parse·keys·values), `math.*`(minInt·maxInt·clampInt·absInt·roundDivInt)
- **금지 문법 (L3 정적 검증기에서 차단):** 세미콜론(`;`), 대입 연산자(`=`, `+=`), `function`/`=>` 블록(`{}`), `new`, `await`, `import`, `require`, `process`, `globalThis`, `eval`, `Function`, `fetch`, `Bun`.

#### 2.2.1 정식 문법 (2026-12-12, [06 문서](06-self-hosting.md) S1.0)

표현식은 아래 문법을 따라야 하며, 어긋나면 `MMX-E007`(`Syntax error in expression at position N: …`)이다. 금지 토큰·금지 식별자 검사가 문법 검사보다 먼저 실행되고, 그 문구는 위 목록 그대로다. 구현(`src/ir/expr-parser.ts`)은 재귀 없이 토큰화(상태 기계)와 shunting-yard(연산자 스택)로 후위식을 만들고, 검증기는 그 후위식을 값 스택으로 평가해 참조와 타입을 검사한다.

**토큰**
- 숫자: `[0-9]+` 또는 `[0-9]+.[0-9]+` (지수·16진수 표기 없음). 소수점이 있으면 실수 리터럴이다.
- 문자열: `'…'` 또는 `"…"` (`\` 이스케이프). 템플릿: `` `…${식}…` `` — 보간 안의 식도 같은 문법으로 검사하며, 템플릿 안에 템플릿을 넣을 수 없다.
- 식별자: `[A-Za-z_$][A-Za-z0-9_$]*`. `true`·`false`·`null`은 값이다.
- 기호: `( ) [ ] , . ?. ? : => ! + - * / % === !== == != < > <= >= && || ??`. 이 밖의 기호(`**`, `...`, `&`, `|`, `^`, `~`, `#` 등)는 문법 오류다.

**문법** (위에서 아래로 결합이 약한 것부터)
```
식        := 삼항
삼항      := 널병합 ( "?" 식 ":" 식 )?              — 오른쪽 결합
널병합    := 논리합 ( "??" 논리합 )*                — `??`와 `&&`·`||`는 괄호 없이 섞을 수 없다
논리합    := 논리곱 ( "||" 논리곱 )*
논리곱    := 같음 ( "&&" 같음 )*
같음      := 비교 ( ("===" | "!==" | "==" | "!=") 비교 )*
비교      := 덧셈 ( ("<" | ">" | "<=" | ">=") 덧셈 )*
덧셈      := 곱셈 ( ("+" | "-") 곱셈 )*
곱셈      := 단항 ( ("*" | "/" | "%") 단항 )*
단항      := ("!" | "-") 단항 | 후치
후치      := 기본 ( "." 이름 | "?." 이름 | "(" 인자들? ")" | "[" 식 "]" )*
기본      := 숫자 | 문자열 | 템플릿 | 식별자 | "(" 식 ")" | "[" ( 식 ( "," 식 )* )? "]"
인자들    := 인자 ( "," 인자 )*                     — 끝에 쉼표 금지
인자      := 식 | 화살표
화살표    := ( 식별자 | "(" ( 식별자 ( "," 식별자 )* )? ")" ) "=>" 식
```
- 화살표 함수는 **호출 인자로만** 쓴다(예: `steps.items.map(x => x.id)`). 매개변수 이름은 그 본문 안에서만 보이며, 본문 안의 `steps`·`input` 같은 이름이 매개변수면 참조 검사를 하지 않는다.
- **참조:** `input`·`steps`·`auth`·`env`·`summary`·`error`로 시작하는 `.이름`(또는 `['문자열']`) 경로는 모두 해석되어야 한다(`MMX-E004`). 경로 끝의 `.length`·`.map`·`.filter`·`.reduce`·`.some`·`.every`·`.find`·`.includes`·`.toLowerCase`·`.toUpperCase`·`.trim`·`.startsWith`·`.endsWith`·`.slice`·`.join`은 값의 메서드로 보고 경로에서 뺀다.
- **결정 D7 적용 결과:** 정식 문법 적용 뒤에도 픽스처 1~11이 모두 그대로 통과하므로 `schema_version`은 `"0.1"`을 유지한다.

### 2.3 Escape Hatch 바인딩 규격 (custom_call)

복잡한 도메인 연산(예: 누진 수수료 계산, 커스텀 서명 검증)은 `custom/<module>.ts`의 순수 함수로 위임한다.

- IR에서는 `{ "op": "custom_call", "module": "fee_calc", "fn": "calculateTransferFee", "args": { ... }, "returns": "decimal" }` 형태로만 호출한다.
- 함수에는 DB/HTTP/FS 컨텍스트를 절대 전달하지 않으며, `custom/` 파일은 `Biome` 규칙으로 허용된 순수 유틸(`decimal.js`, `node:crypto`의 순수 해시 함수 등) 외의 `import`와 `any`/`as`/`@ts-ignore`를 금지한다.

## 3. MMX-IR v0.1 핵심 JSON Schema 구조

구현 시 단일 원천(Single Source of Truth)을 유지하기 위해, `packages/ir`에서 **Zod 스키마로 MMX-IR v0.1을 정의하고** `zod-to-json-schema`**로 표준 JSON Schema (Draft 2020-12) 파일을 자동 생성**한다.

### 3.1 Model 파일 스키마 (kind: "model")

```json
{
  "schema_version": "0.1",
  "kind": "model",
  "domain": "banking",
  "env": [
    { "name": "DATABASE_URL", "type": "string", "required": true }
  ],
  "capabilities": [
    { "id": "main_db", "type": "postgres", "url": { "$env": "DATABASE_URL" } }
  ],
  "errors": [
    { "code": "ACCOUNT_NOT_FOUND", "http_status": 404, "message": "Account does not exist" },
    { "code": "INSUFFICIENT_FUNDS", "http_status": 409, "message": "Insufficient account balance" },
    { "code": "SAME_ACCOUNT_TRANSFER", "http_status": 400, "message": "Source and destination accounts must differ" }
  ],
  "tables": [
    {
      "id": "accounts",
      "columns": {
        "id": { "type": "uuid", "pk": true },
        "owner_id": { "type": "uuid", "nullable": false },
        "balance": { "type": "decimal", "precision": 18, "scale": 2, "nullable": false },
        "currency": { "type": "enum", "values": ["KRW", "USD"], "nullable": false },
        "updated_at": { "type": "timestamp", "nullable": false, "default": "now" }
      },
      "indexes": [
        { "name": "idx_accounts_owner", "columns": ["owner_id"], "unique": false }
      ]
    }
  ]
}
```

### 3.2 Endpoint 파일 스키마 및 공통 Step 연산자 (kind: "endpoint")

Step 연산자(`op`)는 `endpoint`·`job`·`fn`·`command`의 `steps`에서 공통으로 쓰인다. v0.3 MVP의 **10개**에 v0.4 범용 확장 **8개**를 더해 총 **18개**였고, M12에서 `select` 1개, M15에서 `fs_exists`·`fs_delete` 2개를 더해 **21개**다. 모든 스텝은 평탄한 목록이며, 컨테이너(`transaction`, `parallel`)만 1단계 내부 목록을 가질 수 있다.

| op 종류 | 역할 | 핵심 속성 |
| --- | --- | --- |
| `guard` | 사전 조건 검증 및 도메인 에러 반환 | `condition` (Expr), `error` (등록된 에러 코드) |
| `db_get` | 단건 조회 (선택적 Row Lock) | `capability`, `table`, `where`, `lock?: "for_update"`, `not_found_error?` |
| `db_query` | 다건 조회·필터링·커서 페이징 | `capability`, `table`, `where`, `order_by`, `limit`, `cursor?` |
| `db_insert` | 레코드 삽입 | `capability`, `table`, `values`, `on_conflict?: "error" \| "do_nothing"` |
| `db_update` | 레코드 수정 | `capability`, `table`, `where`, `set` |
| `http_call` | 외부 HTTP API 호출 | `capability`, `method`, `path`, `timeout_ms`, `retry?`, `response_schema`, `fallback?` |
| `custom_call` | `custom/` 순수 함수 호출 | `module`, `fn`, `args`, `returns` |
| `transaction` | 단일 RDB 트랜잭션 블록 (중첩 불가) | `capability`, `isolation?: "read_committed" \| "serializable"`, `steps: Step[]` |
| `parallel` | 동시성 제한 Fan-out/Fan-in (중첩 불가) | `max_concurrency`, `mode: "fail_fast" \| "all_settled"`, `branches: Record<string, Step>` |
| `return` | 결과 반환 (문서 종류별 규칙) | `endpoint`: `status` 필수 + `body` / `raw_body` / `body_base64`. `fn`: `value` 또는 `body`. `command`: `value` / `body` / `raw_body` + 선택 `exit_code`(0~255) |
| `db_delete` (v0.4) | 조건부 레코드 삭제 | `capability`, `table`, `where`, `not_found_error?` → `{ deleted_count }` |
| `let` (v0.4) | 불변 중간값 바인딩 | `value` (Expr), `type?` (지정 시 런타임 Zod 검증으로 타입 확정) |
| `map` (v0.4) | 배열 필터·변환 (중첩 루프 없음) | `items`, `item_var?`, `filter?`, 본문 `expr` **또는** `fn` + `args`(M12), `returns?` |
| `reduce` (v0.4) | 유한 배열 왼쪽 접기 집계 | `items`, `initial`, `acc_var?`, `item_var?`, 본문 `expr` **또는** `fn` + `args`(M12), `stop_when?`(M12), `returns` |
| `select` (M12) | 조건 목록 중 처음 참인 값 선택 | `cases: [{ condition, value }]`(1개 이상), `default` |
| `call` (v0.4) | `kind: "fn"` 함수 호출 | `fn`, `args` (인자 이름·타입 정적 검증) |
| `fs_read` (v0.4) | 루트 폴더 안 파일 읽기 | `capability`(`fs`), `path`, `encoding?: "utf8" \| "base64"`, `not_found_error?` → `{ path, content, size_bytes, sha256 }` |
| `fs_write` (v0.4) | 루트 폴더 안 파일 쓰기 (LF 정규화) | `capability`(`fs`), `path`, `content`, `encoding?`, `mkdirs?` → `{ path, size_bytes, sha256 }` |
| `fs_list` (v0.4) | 루트 폴더 안 파일 목록 (정렬된 상대 경로) | `capability`(`fs`), `path?`, `suffix?`, `recursive?` → `string[]` |
| `fs_exists` (M15) | 루트 폴더 안 경로가 있는지 확인 | `capability`(`fs`), `path` → `boolean` |
| `fs_delete` (M15) | 루트 폴더 안 파일·폴더 삭제 | `capability`(`fs`), `path`, `recursive?: boolean`, `not_found_error?` → `{ path, deleted }` (`path`는 루트 기준 `/` 경로, `deleted`는 boolean) |

`return`을 제외한 모든 leaf 스텝은 선택적 `when`(Expr)으로 조건부 실행할 수 있다. **알려진 한계:** `when`으로 건너뛴 단계에는 결과가 없다. 나중에 그 결과를 읽으면(예: `return`에서) 실행 중 "Step '<id>' produced no result" 오류가 나고, 검사기가 이것을 **경고**(`MMX-E004`, `WARN`)로 알려 준다. 읽는 단계의 `when`이 같은 문자열이면 경고하지 않는다. 오류가 아니라서 `mmx verify`는 통과한다([06 문서](06-self-hosting.md) 5.2절 R7).

### 3.3 Job 파일 스키마 (kind: "job")

ETL 배치 및 비동기 워커를 선언한다.

- `trigger`**:** `"cron"` | `"queue"` | `"cli_batch"`
- `source`**:** `{ "type": "csv_stream" | "json_stream" | "db_cursor", "schema": ObjectSchema }`
- `concurrency`**:** 최대 동시 처리 워커 수 (`int`, 1~100)
- `retry`**:** `{ "max_attempts": int, "backoff": "exponential", "base_ms": int }`
- `dlq`**:** `{ "table": string }` 또는 `{ "file_path": string }` (검증·처리 실패 레코드 격리 대상)
- `steps`**:** 단일 레코드 또는 청크(chunk) 처리 스텝 배열

### 3.4 Fn 파일 스키마 (kind: "fn", v0.4)

- `id`, `uses?`, `description?`, `input` (ObjectSchema: 인자 이름 → TypeRef), `output` (TypeRef), `steps`, `tests?`
- 마지막 스텝은 `return`(`value` 또는 `body`)이어야 한다 (`MMX-E015`).
- `tests[]`: `args` + `expect.returns_equals` / `returns_match` / `error_code`, 선택 `seed`.
- `export?: boolean`(M15, 기본 `true`): `false`이면 같은 이름 공간 폴더의 문서만 이 `fn`을 직접 참조할 수 있고, 다른 곳에서 참조하면 `MMX-E003`이다.
- 이름 공간 폴더 안의 `fn`은 한정 이름(`text/norm`)으로 호출한다(1.1절). `uses`는 연결·영향 분석용 IR 파일 경로 목록이고 참조는 한정 이름으로 풀리므로, `fn`·`type`을 `uses`에 적는 것은 선택이다.
- 생성물: `generated/fns/<id>.ts`의 `execute_<id>(deps)` — 입력은 Zod로 검증된다. 이름 공간 안의 `fn`은 파일 이름에 폴더를 `.`으로 잇고(`generated/fns/text.norm.ts`), TypeScript 식별자에는 `$`로 잇는다(`execute_text$norm`). `generated/index.ts`의 `fns` 맵 키는 한정 이름(`"text/norm"`)이다. 출력 폴더는 평평하게 유지된다.

### 3.5 Command 파일 스키마 (kind: "command", v0.4)

- `id`, `uses?`, `cli: { name, description? }` (`name`은 케밥 케이스), `input?: { args?, flags? }`, `output?` (TypeRef), `steps`, `tests?`
- 마지막 스텝은 `return`이며 선택적으로 `exit_code`를 준다. 표준출력은 `raw_body`(문자열 그대로) 또는 `value`/`body`(JSON)로 정해진다.
- **실패 처리 (v0.4):** command는 예상된 실패에서 멈추지(크래시) 않는다. 모델에 선언된 도메인 에러(`guard`, `not_found_error`, 호출한 `fn` 안에서 난 에러 포함), 잘못된 입력 데이터(깨진 JSON, 타입 지정 `let`·`fn` 입력 검증 실패 → `INVALID_INPUT`), 선언된 루트 밖 파일 경로(`PATH_OUTSIDE_WORKSPACE`)는 **종료 코드 1**, 인자·플래그가 잘못되면 **종료 코드 2**(에러 코드 `INVALID_ARGUMENTS`)로 끝난다. 이때 표준출력은 비우고, 표준에러에 JSON 한 줄 `{"error":{"code":"…","message":"…"}}`을 쓴다. 선언되지 않은 예외는 버그이므로 그대로 던진다.
- `fs_roots?`(M15): `{ "<fs capability id>": "<플래그 이름>" }`. 그 플래그가 주어지면 이번 실행에서 해당 capability의 루트(환경변수 값)를 대신한다. 키는 `fs` capability여야 하고(`MMX-E003`), 값은 선언된 문자열 플래그여야 한다(`MMX-E004`).
- `tests[]`: `args`, `flags`, `files`(테스트용 작업 폴더에 미리 만들 파일), `expect.exit_code` + `stdout_equals` / `stdout_contains` / `json_equals` / `files_written` / `error_code`(실패 시 에러 코드).
- 생성물: `generated/commands/<id>.ts`의 `run_<id>(deps)`, 그리고 command가 1개 이상이면 단독 CLI 진입점 `generated/cli.ts`.

### 3.6 파일시스템 Capability (`type: "fs"`, v0.4)

- 모델의 `capabilities`에 `{ "id": "workspace", "type": "fs", "url": { "$env": "WORKSPACE_DIR" } }`처럼 루트 폴더를 **환경변수 참조로만** 선언한다.
- 런타임은 빈 경로, `/`로 시작하는 경로, 드라이브 접두사(`C:`), `..` 세그먼트를 거부하고, 최종 경로가 루트 안에 있는지 검증한다 (`resolveJailedPath`).
- `fs_*` 스텝(M15의 `fs_exists`·`fs_delete` 포함)은 `fs` 타입 capability만 참조할 수 있다 (`MMX-E003`). `fs_delete`는 capability 루트 자체를 지우려 하면 샌드박스 오류로 거부하고, 폴더는 `recursive: true` 없이는 오류이며(도메인 오류가 아닌 일반 `Error`라서 `command`는 `commandFailure`에 걸리지 않고 예외가 그대로 올라가 CLI가 처리되지 않은 예외로 끝난다. 정해진 JSON 오류 출력도 없다), 없는 경로는 `deleted: false`를 돌려준다(`not_found_error`가 있으면 그 도메인 에러를 던지고, 연결된 모델에 선언되지 않은 코드면 `MMX-E003`). 경로는 다른 `fs_*`처럼 루트 안에 갇힌다. `custom/` 코드의 파일 접근 금지는 그대로다.

### 3.7 Type 파일 스키마 (kind: "type", M13, 2026-12-12, [06 문서](06-self-hosting.md) G2)

- `id`, `description?`, 그리고 둘 중 **정확히 하나**: `fields`(ObjectSchema, 레코드) 또는 `tag` + `variants`(태그 합 타입: 갈래 이름 → ObjectSchema). 어기면 `MMX-E001`.
- 합 타입 값은 `tag` 필드에 갈래 이름을 담는다. 갈래의 필드에 `tag`와 같은 이름을 다시 선언하면 `MMX-E001`. 갈래는 1개 이상.
- `export?: boolean`(M15, 기본 `true`): `false`이면 같은 이름 공간 폴더의 문서만 직접 참조할 수 있고 다른 곳에서는 `MMX-E003`이다. 비공개 타입의 값이 공개 `fn`을 통해 밖으로 나가는 것은 허용한다. 이름 공간 안의 타입은 한정 이름으로 `ref`하며, 생성 파일 이름·식별자 규칙은 `fn`과 같다(`type_text$word`).
- 타입끼리 `ref`로 참조할 수 있으나 **순환은 금지**(`MMX-E013`). 트리는 번호로 가리키는 노드 표(아레나)로 표현한다. 같은 `id`의 타입이 둘이면 `MMX-E002`.
- 생성물: 타입 문서가 하나라도 있으면 `generated/types.ts`. 각 타입은 참조하는 타입 뒤에 오고(동률은 `id` 코드포인트 순), 레코드는 `z.object`, 합 타입은 `z.discriminatedUnion(tag, [...])`(갈래 이름 순, 태그는 `z.literal`)이다. 이 스키마를 쓰는 생성 파일에는 `import * as mmxTypes from ".../types.ts";`가 마지막 import 뒤에 붙는다.
- `fn.output`이 `ref`이면 `return` 값을 그 스키마로 검증해 돌려준다(`outputSchema_<id>.parse(...)`). 그래서 `return`의 `body`에 모든 갈래의 필드를 함께 적고 태그를 식으로 고를 수 있다. 고른 갈래에 없는 필드는 버려진다. 타입이 없는 이전 출력은 그대로다.

**JSON 살펴보기 함수 (M13, G3·G8).** 프로젝트가 하나라도 호출할 때만 `generated/runtime.ts`의 `json`에 들어간다(쓰지 않는 프로젝트의 생성물은 바이트 단위로 같다). 모두 재귀 없이 작업 목록으로 돈다.

| 함수 | 결과 | 설명 |
| --- | --- | --- |
| `json.tryParse(text)` | `{ ok, value, error }` | 실패해도 예외 없이 `ok: false`, `value: null`, `error`: 파서 오류 문구(문구 통일은 S2) |
| `json.kind(v)` | `"null"`·`"boolean"`·`"number"`·`"string"`·`"array"`·`"object"` | |
| `json.get(v, path)` | 값 또는 `null` | `path`는 키·번호 배열(`['steps', 3, 'op']`). 배열 번호는 `'3'`도 된다. 자기 소유 키만 본다 |
| `json.has(v, path)` | boolean | 값이 `null`이어도 키가 있으면 `true` |
| `json.flatten(v)` | `{ id, parent, key, path, kind, value }[]` | 전위 순서 노드 표. 뿌리는 `id: 0`, `parent: null`, `key: null`, `path: ""`. 배열 번호는 문자열 키, `path`는 키를 `.`으로 이은 것(`tags.0`). `value`는 스칼라만, 배열·객체는 `null` |

**문자열·정규식·사전·집합 함수 (M14, 2026-12-12, G4·G5·G11).** 아래 함수도 프로젝트가 호출한 것만 `runtime.ts`에 생성한다(`map`·`re`·`set` 네임스페이스와 그 import도 쓸 때만). 문자열 위치는 기존 `str.slice`처럼 UTF-16 코드 단위다. 새로 넣은 모든 정렬은 코드 포인트 순서(로캘 무관)이고, 시계·난수를 쓰지 않는다. `arr.sortAsc`·`fs_list`·`for_update` 잠금 순서도 S1.R(2026-12-12)부터 코드 포인트 순서다(생성 `runtime.ts`의 `compareCodePoints`).

| 네임스페이스 | 함수 |
| --- | --- |
| `str` | `len(s)`(UTF-16 길이), `charAt(s, i)`(범위 밖은 `""`), `codeAt(s, i)`(코드 포인트, 범위 밖 `-1`), `indexOf(s, sub, from?)`, `lastIndexOf(s, sub, from?)`, `chars(s)`(코드 포인트 단위 배열), `repeat(s, n)`(음수는 0), `isDigit`·`isAlpha`·`isSpace`(ASCII 기준, 빈 문자열은 `false`), `quoteJson(s)`(JSON 문자열 리터럴), `normalizeLf(s)`(`\r\n`·`\r` → `\n`), `utf8Len(s)` |
| `arr` | `sortBy(a, (x) => key)`(안정 정렬, 숫자 키는 값 순서·문자열 키는 코드 포인트 순서, 숫자가 앞), `groupBy(a, (x) => key)`(→ `map`), `indexOf(a, v)`, `flatMap(a, (x, i) => [...])`, `any(a, pred)`, `all(a, pred)`, `enumerate(a)`(→ `[번호, 값]`), `zip(a, b)`(→ `[a, b]`, 짧은 쪽 길이) |
| `re` | `test(pattern, s)`(플래그 `u` 고정), `matchAll(pattern, s)`(플래그 `gu` 고정, → `{ match, index, groups }[]`, 잡히지 않은 묶음은 `""`). 잘못된 패턴은 실행 시 오류 |
| `map` | `get(m, k)`(없으면 `null`, 자기 소유 키만), `has`, `set(m, k, v)`·`delete(m, k)`(새 사전을 돌려줌, 원본 불변), `keys`·`values`·`entries`(키의 코드 포인트 순서), `fromEntries([[k, v], ...])` |
| `set` | 집합은 중복 없는 **코드 포인트 순서 문자열 배열**: `of(a)`, `has`, `add`, `delete`, `union`, `intersect`, `diff` |

함수 인자 자리의 화살표 함수(`(x) => ...`)는 S1.0 문법 그대로다. 템플릿 리터럴의 `${...}` 안에 쓴 `steps.<id>`·`env.<KEY>`도 이제 생성 코드에서 바르게 바뀐다(M14에서 고침. 전에는 바뀌지 않아 빌드가 실패했고, 그런 식을 쓰던 픽스처는 없었다).

**경로·자산 함수 (M15, 2026-12-12, [06 문서](06-self-hosting.md) G6·G7).** 프로젝트가 호출한 것만 생성한다(`runtime.ts`의 `path`, `generated/assets.ts`). 쓰지 않는 프로젝트의 생성물은 바이트 단위로 같다.

| 함수 | 결과 | 설명 |
| --- | --- | --- |
| `path.join(...parts)` | string | 문자열 계산만 하고 파일 시스템은 건드리지 않는다. 구분자는 항상 `/`이고 `\`는 `/`로 본다 |
| `path.dirname(p)`, `path.basename(p)` | string | |
| `path.relative(from, to)` | string | |
| `path.normalize(p)` | string | |
| `asset.text('<이름>')` | string | `<이름>`은 프로젝트 `assets/` 아래 파일 경로(하위 폴더 허용)이며 **문자열 리터럴 하나**여야 한다. 리터럴이 아니면 `MMX-E004`, 그런 파일이 없으면 `MMX-E003` |

식이 참조한 자산만 `generated/assets.ts`에 묶고(`\r\n`·`\r`은 `\n`으로 바꿈), 쓰는 파일이 이를 import한다.

`json.stringify`·`json.flatten`의 객체 키 순서는 JSON.parse가 만든 순서를 따른다. 단, JavaScript 객체는 정수 모양 키(`"1"`, `"20"`)를 앞으로 옮기므로 그런 키의 원래 순서는 보존되지 않는다. 원문 순서가 필요하면 토큰화(시나리오 12)로 다룬다.

## 4. 참조 샘플 픽스처 1: 계좌 이체 API (시나리오 1)

`ir/models/banking.mmx.json`에는 `accounts`, `transfers`, `idempotency_keys` 테이블이 선언되어 있다고 가정한다. 아래는 실제 트랜스파일 대상이 되는 `ir/endpoints/transfer_funds.mmx.json` 전체 명세다.n
{
"schema_version": "0.1",
"kind": "endpoint",
"id": "transfer_funds",
"uses": ["ir/models/banking.mmx.json"],
"route": {
"method": "POST",
"path": "/v1/transfers"
},
"auth": {
"required": true,
"roles": ["user", "admin"]
},
"idempotency": {
"header": "Idempotency-Key",
"capability": "main_db",
"table": "idempotency_keys",
"ttl_seconds": 86400
},
"input": {
"body": {
"from_account_id": { "type": "uuid" },
"to_account_id": { "type": "uuid" },
"amount": { "type": "decimal", "precision": 18, "scale": 2, "gt": "0" }
}
},
"output": {
"200": {
"transfer_id": { "type": "uuid" },
"from_balance": { "type": "decimal", "precision": 18, "scale": 2 },
"to_balance": { "type": "decimal", "precision": 18, "scale": 2 }
}
},
"steps": [
{
"id": "check_diff_accounts",
"op": "guard",
"condition": "input.body.from_account_id !== input.body.to_account_id",
"error": "SAME_ACCOUNT_TRANSFER"
},
{
"id": "transfer_tx",
"op": "transaction",
"capability": "main_db",
"isolation": "read_committed",
"steps": [
{
"id": "lock_from",
"op": "db_get",
"capability": "main_db",
"table": "accounts",
"where": { "id": "input.body.from_account_id" },
"lock": "for_update",
"not_found_error": "ACCOUNT_NOT_FOUND"
},
{
"id": "lock_to",
"op": "db_get",
"capability": "main_db",
"table": "accounts",
"where": { "id": "input.body.to_account_id" },
"lock": "for_update",
"not_found_error": "ACCOUNT_NOT_FOUND"
},
{
"id": "check_balance",
"op": "guard",
"condition": "dec.gte(steps.lock_from.balance, input.body.amount)",
"error": "INSUFFICIENT_FUNDS"
},
{
"id": "debit_from",
"op": "db_update",
"capability": "main_db",
"table": "accounts",
"where": { "id": "input.body.from_account_id" },
"set": { "balance": "dec.sub(steps.lock_from.balance, input.body.amount)" }
},
{
"id": "credit_to",
"op": "db_update",
"capability": "main_db",
"table": "accounts",
"where": { "id": "input.body.to_account_id" },
"set": { "balance": "dec.add(steps.lock_to.balance, input.body.amount)" }
},
{
"id": "record_transfer",
"op": "db_insert",
"capability": "main_db",
"table": "transfers",
"values": {
"from_account_id": "input.body.from_account_id",
"to_account_id": "input.body.to_account_id",
"amount": "input.body.amount"
}
}
]
},
{
"id": "build_response",
"op": "return",
"status": 200,
"body": {
"transfer_id": "steps.record_transfer.id",
"from_balance": "steps.debit_from.balance",
"to_balance": "steps.credit_to.balance"
}
}
],
"tests": [
{
"id": "test_success_transfer",
"seed": {
"accounts": [
{ "id": "11111111-1111-4111-8111-111111111111", "owner_id": "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa", "balance": "1000.00", "currency": "KRW" },
{ "id": "22222222-2222-4222-8222-222222222222", "owner_id": "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb", "balance": "500.00", "currency": "KRW" }
]
},
"request": {
"headers": { "Idempotency-Key": "idem-001" },
"body": {
"from_account_id": "11111111-1111-4111-8111-111111111111",
"to_account_id": "22222222-2222-4222-8222-222222222222",
"amount": "250.00"
}
},
"expect": {
"status": 200,
"body_match": { "from_balance": "750.00", "to_balance": "750.00" }
}
}
]
}

* **구현 주의 (데드락 방지):** 트랜스파일러는 동일 테이블에 대한 복수 `for_update` 락 요청 시(예: `lock_from`, `lock_to`), 교착 상태(Deadlock) 방지를 위해 PK 정렬 순서(Canonical Lock Ordering)로 락을 획득하거나 문서화된 락 순서 경고를 검증기에서 발생시켜야 한다.

## 5. 참조 샘플 픽스처 2: 다중 외부 API 병렬 집계 (시나리오 3)

`parallel` 노드, 타임아웃, 부분 실패 `fallback` 매핑의 표준 형태다.

```json
{
  "schema_version": "0.1",
  "kind": "endpoint",
  "id": "get_user_dashboard",
  "uses": ["ir/models/dashboard.mmx.json"],
  "route": { "method": "GET", "path": "/v1/dashboard/:user_id" },
  "auth": { "required": true, "roles": ["user", "admin"] },
  "input": {
    "params": { "user_id": { "type": "uuid" } }
  },
  "output": {
    "200": {
      "profile": { "type": "json" },
      "credit_score": { "type": "int", "nullable": true },
      "partial_degraded": { "type": "boolean" }
    }
  },
  "steps": [
    {
      "id": "fetch_all",
      "op": "parallel",
      "max_concurrency": 3,
      "mode": "all_settled",
      "branches": {
        "profile": {
          "id": "call_profile_api",
          "op": "http_call",
          "capability": "profile_service",
          "method": "GET",
          "path": "/users/${input.params.user_id}",
          "timeout_ms": 1500,
          "retry": { "max_attempts": 2, "backoff": "exponential", "base_ms": 100 },
          "response_schema": { "name": { "type": "string" }, "tier": { "type": "string" } }
        },
        "credit": {
          "id": "call_credit_api",
          "op": "http_call",
          "capability": "credit_service",
          "method": "GET",
          "path": "/score/${input.params.user_id}",
          "timeout_ms": 800,
          "response_schema": { "score": { "type": "int" } },
          "fallback": { "score": null }
        }
      }
    },
    {
      "id": "return_dashboard",
      "op": "return",
      "status": 200,
      "body": {
        "profile": "steps.fetch_all.profile.data",
        "credit_score": "steps.fetch_all.credit.data.score",
        "partial_degraded": "steps.fetch_all.credit.used_fallback"
      }
    }
  ]
}
```

## 6. 참조 샘플 픽스처 3: 범용 도구 (시나리오 11, v0.4)

`fixtures/scenario11_general_purpose/`는 범용 확장 전체를 한 프로젝트에서 보여 준다.

| 파일 | 내용 |
| --- | --- |
| `ir/models/workspace.mmx.json` | SQLite(`main_db`) + 파일시스템(`workspace`, `fs`) capability, 도메인 에러, `artifacts` 테이블 |
| `ir/fns/validate_and_hash_spec.mmx.json` | `guard`(semver 검사) → `let`(slug) → `map`(태그 정리) → `let`(중복 제거·정렬) → `reduce`(개수) → `let`(SHA-256) → `return` |
| `ir/commands/gen_artifact.mmx.json` | `fs_read`로 JSON 사양 읽기 → 타입 지정 `let`으로 검증 → `call`로 함수 재사용 → `fs_write`로 Markdown 생성 → `db_insert`로 기록 |
| `ir/endpoints/create_artifact.mmx.json` | 같은 `fn`을 HTTP API에서 재사용 + 저장 |
| `ir/endpoints/delete_artifact.mmx.json` | `db_delete` + `not_found_error`(404) |

검증 흐름: `mmx verify` → `mmx build` → `mmx test` → `generated/index.ts` 라이브러리 가져오기 → `mmx exec gen_artifact` → `mmx compile --target cli`로 만든 실행 파일 실행 (`tests/m11/`).

**`fn` 참조 반복·`stop_when`·`select` (M12, 2026-12-12, [06 문서](06-self-hosting.md) G1):**
- `map`/`reduce`의 본문은 `expr`(식 하나)와 `fn`(다른 `fn` 문서 참조) 중 **정확히 하나**다(어기면 `MMX-E001`). `fn`을 쓰면 `args`로 인자를 넘기며, `args` 식 안에서 `item_var`·`acc_var`·`index`를 쓸 수 있다. 인자 검사는 `call`과 같다(`MMX-E003`·`MMX-E004`). `reduce`는 `fn`의 출력이 다음 누적값이므로 `fn.output`이 `returns`와 맞아야 한다. `fn` → `fn` 참조 그래프(`call`·`map`·`reduce` 모두)에 순환이 있으면 `MMX-E013`. 반복 본문은 다른 문서에 대한 **참조**이지 중첩 노드가 아니다(결정 D2).
- `reduce.stop_when`: 항목 하나를 처리한 뒤 **새 누적값**으로 검사하는 boolean 식. 참이면 남은 항목을 건너뛴다(반복은 여전히 `items` 길이로 유한).
- `select`: `cases`를 순서대로 보고 처음으로 `condition`이 참인 `value`를, 없으면 `default`를 `steps.<id>`로 묶는다.
- 생성 코드: `fn` 본문·`stop_when`은 `items` 길이만큼 도는 반복문(누적값은 `returns`의 Zod 스키마로 확정), `select`는 조건식 사슬. 본문이 `expr`이고 `stop_when`이 없으면 이전과 같은 `runMap`/`runReduce`.

### 6.1 참조 샘플 픽스처 4: JSON 토큰화기 (시나리오 12, M12)

`fixtures/scenario12_json_scanner/`는 문자 단위 스캐너를 평탄한 단계만으로 작성한다.

| 파일 | 내용 |
| --- | --- |
| `ir/fns/scan_step.mmx.json` | 문자 하나와 현재 상태 → 다음 상태. `let`으로 문자 분류, `select` 4개로 다음 모드·버퍼·토큰·오류 결정 |
| `ir/fns/scan_finish.mmx.json` | 입력 끝: 남은 숫자·단어 토큰 내보내기, 닫히지 않은 문자열 오류 |
| `ir/fns/token_kind.mmx.json` | `kind:text` 토큰의 종류 부분 |
| `ir/fns/tokenize_json.mmx.json` | `reduce`(본문 `fn: scan_step`, `stop_when`으로 첫 오류에서 멈춤) → `call scan_finish` → `map`(본문 `fn: token_kind`) → `return` |

### 6.2 참조 샘플 픽스처 5: 검증 전 JSON 문서 검사기 (시나리오 13, M13)

`fixtures/scenario13_json_checker/`는 검증 전의 JSON 문서를 살펴보고, 문제를 예외가 아닌 **값**으로 모아 돌려준다(G8).

| 파일 | 내용 |
| --- | --- |
| `ir/types/issue.mmx.json` | 레코드 `{ path, message }` |
| `ir/types/check_result.mmx.json` | 태그 합 타입 `status`: `ok { node_count }` · `invalid { issues: issue[] }` · `parse_error { message }` |
| `ir/fns/make_issue.mmx.json` | `issue` 하나 만들기 (`output: ref issue`) |
| `ir/fns/type_issue.mmx.json` | `json_any` 값을 받아 "expected X, got Y" 문제 만들기 |
| `ir/fns/check_document.mmx.json` | `json.tryParse` → `json.flatten` → `map` 4개(빠진 필드, 문자열이 아닌 필드, 버전, `null` 노드; 본문은 `fn`) → `arr.concat` → `select`로 상태 결정 → `ref check_result`로 검증된 `return` |

검증 흐름: `mmx verify` → `mmx build` → `mmx test`(계약 테스트 3개) → `generated/index.ts`의 `json.*`·`fns.check_document` 직접 실행 (`tests/m13/`).

### 6.3 참조 샘플 픽스처 6: 텍스트 템플릿 생성기 (시나리오 14, M14)

`fixtures/scenario14_text_templates/`는 M14 문자열·정규식·사전·집합 함수로 텍스트를 만든다.

| 파일 | 내용 |
| --- | --- |
| `ir/fns/render_template.mmx.json` | `re.matchAll`로 `{{name}}` 찾기 → `set.of`·`set.diff`로 이름·빠진 이름 → `reduce`로 `map.get` 값 채우기 (입력 `values`는 `map` 타입) |
| `ir/fns/emit_module.mmx.json` | 사전을 TypeScript 소스로: `map.keys`(코드 포인트 순서), `str.quoteJson`, `re.test`로 식별자 검사 |
| `ir/fns/text_stats.mmx.json` | `str.normalizeLf`, `re.matchAll('\\p{L}+')`, `arr.sortBy`, `arr.groupBy`(→ `map` 출력 필드), `arr.enumerate`, `str.utf8Len` |

검증 흐름: `mmx verify` → `mmx build` → `mmx test`(계약 테스트 5개) (`tests/m14/`).

### 6.4 참조 샘플 픽스처 7: 여러 모듈로 나뉜 파일 도구 (시나리오 15, M15)

`fixtures/scenario15_file_tools/`는 M15의 이름 공간 폴더·`export: false`·`fs_exists`·`fs_delete`·`path.*`·내장 텍스트 자산·`fs_roots`를 함께 쓴다.

| 파일 | 내용 |
| --- | --- |
| `ir/types/report/entry.mmx.json` | 타입 `report/entry`: 파일 경로와 폴더 깊이 |
| `ir/fns/paths/inside.mmx.json` | `paths/inside`, `export: false` — `path.normalize`·`path.join`으로 상대 경로 정리 (`paths` 폴더 안에서만 호출) |
| `ir/fns/paths/target.mmx.json` | `paths/target` — `paths/inside`를 호출해 `reports/<이름>` 경로 계산 |
| `ir/fns/report/to_entry.mmx.json` | `report/to_entry` — 경로 문자열 → `report/entry` |
| `ir/fns/report/line.mmx.json` | `report/line` — `report/entry` 하나를 들여쓴 줄로 (`str.repeat`, `path.basename`) |
| `ir/fns/report/render.mmx.json` | `report/render` — `map`(`fn: "report/line"`) 뒤 `asset.text('report_header.txt')` 머리글 아래에 이어 붙임 |
| `ir/commands/scan.mmx.json` | `fs_roots: { workspace: "root" }` — `fs_list` → `report/to_entry` → `report/render` → `paths/target` → `fs_write` → `fs_exists` |
| `ir/commands/clean.mmx.json` | `fs_exists`로 확인한 뒤 `when`으로 `fs_delete`(`recursive: true`) |
| `assets/report_header.txt` | 보고서 머리글 텍스트 자산 |

검증 흐름: `mmx verify` → `mmx build`(두 번 빌드해 `generated/`가 바이트 단위로 같음) → `mmx test`(계약 테스트 8개) (`tests/m15/scenario15.test.ts`).

## 7. 스키마 확장 및 버전 관리 정책

- **비파괴 확장 (Minor** `0.x`**):** 선택적 프로퍼티 추가, 신규 내장 타입 추가, 신규 문서 종류·연산자 추가만 허용한다. v0.4 범용 확장(`fn`, `command`, `fs`, 신규 op 8종)은 기존 문서를 하나도 깨뜨리지 않으므로 `schema_version: "0.1"`을 유지한다.
- **파괴적 변경:** `schema_version`을 올리며 `mmx verify`가 버전 불일치 시 마이그레이션 안내 오류(`MMX-E001`)를 반환한다.
- **표현식 문법 정식화 때의 판정 (2026-12-11 확정, [06 문서](06-self-hosting.md) 결정 D7):** 셀프 호스팅 S1.0(옛 S0.5, 2026-12-12에 S1로 옮김)에서 2.2절의 표현식 규칙을 정식 문법으로 바꾼 뒤에도 기존 픽스처가 모두 통과하면 `schema_version: "0.1"`을 유지한다. 기존 픽스처가 하나라도 거부되면 파괴적 변경으로 보고 `"0.2"`로 올리며, `mmx verify`가 `MMX-E001`로 마이그레이션 안내를 낸다.
- **JSON Schema 자동 산출:** `bun run schema:export` 실행 시 `schemas/mmx-ir-v0.1.schema.json`이 항상 최신 Zod 정의와 동기화되어야 한다.
