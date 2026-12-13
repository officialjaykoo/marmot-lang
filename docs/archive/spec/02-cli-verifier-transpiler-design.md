# [MarmotLang] 02. mmx CLI·정적 검증기·트랜스파일러 상세 구현 설계서

> **⚠ 08 문서로 대체됨 (2026-12-12) — 이전 설계 기록.** 이 문서는 TypeScript(Bun)로 만든 v0.4 컴파일러의 구현 설계다. 새 컴파일러는 Rust로 만든다([08 문서](08-redesign.md) 4장). 오류 코드 `MMX-E001`~`E015`는 옛 JSON IR의 뜻으로만 남고, 새 언어는 `MMX-E100`부터 쓴다(08 Q15).
>
> **새 구현의 출발점으로 유효한 것:** 1.1절 핵심(순수 함수)·구동부 분리, 2.3절 구조화 진단 JSON 형식(08 3.3.7절이 소스 위치·`ts_habit`·`hint`·`fix`로 확장), 3.1절 결정론·재현 빌드 규칙, 6장 종료 코드 규약(새 `mmx`에서 다시 정할 때의 출발점).

- **상위 기준 문서:** MarmotLang (mmx) 프로젝트 방향성 및 상세 설계 명세서 v0.4 (`00-project-design.md`)
- **개정일:** 2026-12-11 (KST) — 범용 확장(M11) 반영: `fn`·`command` 생성기, `mmx exec`·`mmx compile`, 검증 규칙 확장
- **참조 명세:** [MarmotLang] 01. MMX-IR v0.1 JSON Schema 및 참조 샘플 명세서
- **문서 목적:** `marmot-lang` 저장소의 실제 TypeScript(Bun) 소스 코드 아키텍처, 내부 모듈 인터페이스, L3 정적 검증 오류 코드, L4 결정론적 트랜스파일 매핑 규칙, L5 테스트·소스 맵 역추적 구현 명세를 정의한다.
- **개발 런타임:** Bun (TypeScript Strict)
- **연동 제약:** **Zero-API / Zero-MCP** (내부 LLM API 호출, 키 관리, 네트워크 데몬, MCP 서버 일절 금지)

## 1. 저장소 디렉토리 및 모듈 아키텍처

단일 Bun 워크스페이스(Monorepo 또는 단일 패키지 모듈 분리)로 구성하되, 초기 MVP는 의존성 복잡도를 줄이기 위해 단일 패키지 내부 모듈 분리 구조를 채택한다. (2026-12-11 실제 구조 기준)

```
marmot-lang/
├── LICENSE                         # MIT License
├── package.json                    # bin: { "mmx": "./src/cli/index.ts" }, scripts.check = 3중 검증
├── tsconfig.json                   # 극단적 strict 옵션 강제
├── biome.json                      # 린트·포매팅·Escape Hatch 보안 규칙
├── schemas/
│   └── mmx-ir-v0.1.schema.json     # Zod에서 자동 추출된 JSON Schema
├── scripts/
│   ├── export-schema.ts            # bun run schema:export
│   └── golden.ts                   # bun run golden:update — 기준 출력(골든) 수집·갱신 (06 문서 S0.4)
├── src/
│   ├── cli/
│   │   ├── index.ts                # CLI 진입점 (init, verify, prompt, build, test, dev, run, exec, compile)
│   │   └── commands/
│   │       ├── init.ts  prompt.ts  verify.ts  build.ts  test.ts
│   │       ├── dev.ts              # 로컬 HTTP 서버
│   │       ├── run.ts              # 배치 잡 실행
│   │       ├── exec.ts             # (v0.4) command 실행
│   │       └── compile.ts          # (v0.4) 단독 실행 파일 컴파일
│   ├── core/                       # 순수 컴파일러 핵심 (06 문서 S0.1) — 아래 1.1절
│   │   ├── index.ts                # 공개 표면
│   │   ├── compile.ts              # compileProject: 텍스트 → 검증 보고서·생성 파일·락파일
│   │   ├── project.ts  verify.ts   # 메모리 안 로더, 검증 파이프라인
│   │   ├── lockfile.ts             # 락파일 계산·비교·직렬화
│   │   └── source.ts  paths.ts  node-marker.ts  version.ts
│   ├── ir/
│   │   ├── schema.ts               # MMX-IR v0.1 Zod 스키마 (SSOT)
│   │   ├── json-schema.ts          # JSON Schema 추출 및 prompt용 축약 스키마
│   │   ├── loader.ts               # 구동부: 프로젝트 파일을 읽어 ProjectSource를 만듦
│   │   └── expr-guard.ts           # 제한된 TS 표현식 AST/토큰 검증기
│   ├── verifier/
│   │   ├── index.ts                # L3 정적 의미 검증 파이프라인
│   │   ├── rules/                  # 개별 의미 검증 규칙 모듈
│   │   ├── dep-graph.ts            # Node ID 의존성 그래프 및 영향 분석
│   │   └── diagnostics.ts          # 구조화 진단 포매터
│   ├── transpiler/
│   │   ├── index.ts                # L4 결정론적 트랜스파일러 진입점
│   │   ├── lockfile.ts             # mmx.lock.json 생성·해시 검증
│   │   ├── emit-drizzle.ts         # DB 스키마 + 마이그레이션 생성
│   │   ├── emit-zod.ts             # 입력·환경변수·응답 Zod 스키마 생성
│   │   ├── emit-hono.ts            # 라우터·미들웨어·스텝 코드·런타임 표준 라이브러리 생성
│   │   ├── emit-jobs.ts            # 배치 잡 생성
│   │   ├── emit-programs.ts        # (v0.4) fn·command·cli.ts·index.ts 생성
│   │   ├── emit-openapi.ts         # OpenAPI 3.1 생성
│   │   ├── emit-tests.ts           # tests -> bun:test 코드 생성
│   │   └── sourcemap.ts            # @mmx-node 주석 삽입 및 역매핑 파서
│   └── runner/
│       ├── typecheck.ts            # tsc --noEmit + biome check 실행 및 파싱
│       └── test-runner.ts          # SQLite / Testcontainers PG 테스트 러너
├── fixtures/                       # 시나리오 1~11 참조 .mmx.json 픽스처
├── benchmarks/                     # 4-Way Go/Pivot 벤치마크 하네스
└── tests/                          # mmx 자체 단위·통합 테스트
    └── golden/                     # 기준 출력 해시 목록(manifest.json)과 비교 테스트 (06 문서 S0.4)
```

**기준 출력(골든) 규칙 (2026-12-12, [06 문서](06-self-hosting.md) S0.4):** `tests/golden/golden.test.ts`는 모든 픽스처에 대해 ① `mmx verify` JSON 보고서 ② 빌드 결과(`generated/` 전체와 `mmx.lock.json`) ③ IR 파일마다의 `mmx prompt --with-examples` 묶음 ④ 정해진 방식으로 망가뜨린 입력(잘린 JSON, 잘못된 `kind`·`id`·`op`, 표현식 변형 5종)의 진단 보고서를 만들어, `tests/golden/manifest.json`의 SHA-256 값과 바이트 단위로 비교한다. 출력이 바뀌는 변경은 의도한 경우에만 `bun run golden:update`로 목록을 갱신하고, 그 이유를 커밋 메시지에 적는다.

### 1.1 핵심과 구동부 (2026-12-12, [06 문서](06-self-hosting.md) S0.1)

- **핵심** (`src/core/`): `compileProject(source, { scope?, frozenLockfile? })`는 순수 함수다. `source`(`ProjectSource`)는 프로젝트 루트, IR 파일 경로 목록, 경로→내용(IR 파일, 최상위 `custom/*.ts`, `mmx.lock.json`), `uses` 대상 존재 목록으로 이루어진다. 결과는 `{ exitCode, report, outputs, lockfile, lockfileText }`이며 `exitCode`는 0(생성 성공)·2(검증 실패)·5(락파일 불일치) 중 하나다. `outputs`는 경로의 코드 포인트 순서로 정렬되고 줄바꿈은 LF다.
- **핵심이 하지 않는 일:** 파일 시스템, 프로세스·환경 변수, 시계, 난수, 외부 프로그램. 핵심에서 가져오는 모든 모듈(`src/core/index.ts`에서 출발하는 가져오기 그래프, 생성기 포함)에 `node:fs`·`node:path`·`node:os`·`node:child_process`·`bun`·`commander` 가져오기와 `Bun`·`process` 참조가 없음을 `tests/core/core.test.ts`가 TypeScript 구문 분석으로 검사한다. 생성 코드 문자열 안의 내용은 검사 대상이 아니다.
- **구동부:** `src/ir/loader.ts`(프로젝트 찾기·읽기), `src/transpiler/index.ts`(`generated/`·`mmx.lock.json` 쓰기, tsc·Biome 실행 → 종료 코드 3), `src/verifier/index.ts`·`git-changes.ts`(`--changed`의 git 조회), `src/cli/`(명령, 종료 코드 1·4).

## 2. L3 정적 의미 검증기 (`mmx verify`) 상세 명세

### 2.1 검증 파이프라인 실행 순서

* **구문·스키마 검사:** JSON 파싱 → `schema_version` 확인 → Zod 스키마 검증.

* **모듈 링크 및 순환 검사:** `uses` 경로 해석, 파일 간 순환 참조 탐지, 파일 내 중복 `node_id` 검사.

* **심볼 테이블 구축:** 모든 테이블·컬럼·타입·에러 코드·Capability·환경변수·Custom 함수 시그니처 인덱싱.

* **의미·보안 규칙 실행:** 아래 2.2절의 모든 규칙을 실행하여 오류를 누적 수집(Fail-fast 금지, 1회 실행에 모든 오류 보고).

* **의존성 영향 분석:** `--changed` 플래그 지정 시 `git diff` 또는 해시 비교로 변경된 파일/노드와 영향받는 하위 엔드포인트 목록 산출.

* **표현식 검사 (2026-12-12, [06 문서](06-self-hosting.md) S1.0):** 표현식마다 ① 금지 토큰·식별자(템플릿 보간 포함) ② 01 문서 2.2.1절 문법(`src/ir/expr-parser.ts`: 토큰화 상태 기계 + shunting-yard, 재귀 없음) — 어긋나면 `MMX-E007` ③ 후위식을 값 스택으로 평가하는 참조 해석·타입 추론(`MMX-E004`, `MMX-E011`) 순서로 검사한다. 소수 리터럴(`1.5`, `'1.50'`)은 식 전체일 때만 "소수가 관련된 식"으로 본다(정식화 전과 같은 판정).

### 2.2 표준 오류 코드 체계 (`MMX-E001` ~ `MMX-E015`)

| 코드 | 심각도 | 검증 내용 | 발생 예시 |
| :--- | :--- | :--- | :--- |
| `MMX-E001` | ERROR | 스키마 버전 불일치 또는 JSON Schema 구조 위반 | `schema_version` 누락, 허용되지 않은 `op` |
| `MMX-E002` | ERROR | 중복 Node ID 또는 명명 규칙 위반 | 동일 파일 내 `id: "step1"` 중복 |
| `MMX-E003` | ERROR | 미선언 참조(Undefined Symbol) | 존재하지 않는 `table`, `column`, `capability`, `error` 코드 참조 |
| `MMX-E004` | ERROR | 스텝 간 데이터 흐름 타입 불일치 | `decimal` 컬럼에 `string` 상수 대입, 미존재 `steps.<id>` 참조 |
| `MMX-E005` | ERROR | 평문 시크릿 의심 값 탐지 | `url`, `api_key`, `secret` 필드에 `{ "$env": ... }` 대신 문자열 리터럴 사용 |
| `MMX-E006` | ERROR | 미선언 환경변수 참조 | `model.env`에 등록되지 않은 `$env` 키 사용 |
| `MMX-E007` | ERROR | 금지된 표현식(Expr) 문법 사용 | `guard`/`set` 표현식에 `;`, `=`, `await`, `fetch`, `process`, `eval` 포함 |
| `MMX-E008` | ERROR | 중첩 제어흐름 컨테이너 위반 | `transaction` 내부에 `transaction` 또는 `parallel` 내부에 `parallel` 중첩 |
| `MMX-E009` | ERROR | 트랜잭션 내 외부 I/O 경고/차단 | `transaction` 블록 내부에 `http_call` 배치 (장시간 DB 락 유발 차단) |
| `MMX-E010` | ERROR | Row Lock 오용 | `transaction` 외부에서 `lock: "for_update"` 사용 |
| `MMX-E011` | ERROR | 금융/정산 부동소수점 사용 금지 | 금액 관련 `decimal` 컬럼을 `number` 타입과 직접 연산 |
| `MMX-E012` | ERROR | Escape Hatch 바인딩 불일치 | `custom/<module>.ts` 파일 미존재 또는 export 함수명 누락 |
| `MMX-E013` | ERROR | 순환 의존성 탐지 | `uses` 파일 참조 그래프에 사이클 발생 |
| `MMX-E014` | WARN | 복수 Row Lock 데드락 위험 | 동일 테이블 복수 `for_update` 락 시 PK 정렬 순서 미적용 안내 |
| `MMX-E015` | ERROR | 누락된 반환 스텝 | Endpoint의 마지막 스텝이 `return`이 아님 |

#### v0.4 범용 확장에 따른 규칙 확장 (신규 코드 없이 기존 코드 재사용)

| 코드 | 추가 검사 |
| --- | --- |
| `MMX-E003` | `call.fn` 대상 `fn` 미존재, `fs_*` 스텝이 `fs` 타입이 아닌 capability 참조 |
| `MMX-E004` | `call.args`의 필수 인자 누락·잉여 인자·타입 불일치, 타입 지정 `let`과 값의 불일치, `map`/`reduce` 식 안의 미정의 식별자 |
| `MMX-E013` | `uses` 순환에 더해 `fn` → `fn` 호출 그래프의 순환(직접·상호 재귀). M12부터 `map`/`reduce`의 `fn` 본문 참조도 이 그래프에 포함 |
| `MMX-E001` | (M12) `map`/`reduce` 본문이 `expr`·`fn` 중 정확히 하나가 아님, `fn` 없이 `args`만 있음 |
| `MMX-E001` | (M13) `type` 문서가 `fields`와 `tag`+`variants` 중 정확히 하나가 아님, 갈래 없음, 갈래가 태그 필드를 다시 선언, 모델 테이블 열이 `ref`·`json_any` |
| `MMX-E003` | (M13) `{ "type": "ref", "name" }`의 이름이 어떤 `type` 문서도 가리키지 않음 |
| `MMX-E013` | (M13) `type` 문서끼리의 `ref` 순환 (트리는 노드 표로 표현) |
| `MMX-E002` | (M13) 같은 `id`의 `type` 문서가 둘 |
| `MMX-E001` | (M14) 모델 테이블 열이 `map` |
| `MMX-E003` | (M15) `fs_exists`·`fs_delete`가 `fs`가 아닌 capability 참조, `fs_delete.not_found_error`가 연결된 모델에 선언되지 않음, `command.fs_roots` 키가 `fs` capability가 아님, `asset.text`가 `assets/`에 없는 파일을 가리킴, `export: false`인 `fn`·`type`을 다른 이름 공간에서 참조 |
| `MMX-E004` | (S1.R R7, 경고 `WARN`) `when`이 있는 단계(건너뛸 수 있음)의 결과 `steps.<id>`를 나중 단계가 읽음. 읽는 단계의 `when` 문자열이 같으면 제외. 오류가 아니므로 `mmx verify`는 통과(`ok: true`, 종료 코드 0) |
| `MMX-E004` | (M15) `asset.text`의 인자가 문자열 리터럴 하나가 아님, `command.fs_roots` 값이 선언된 문자열 플래그가 아님 |
| `MMX-E002` | (M15) 이름 공간 폴더 이름이 `^[a-z][a-z0-9_]{0,48}$`가 아님, 한정 이름이 같은 `fn` 또는 `type`이 둘 |
| `MMX-E015` | `endpoint`·`fn`·`command` 모두 마지막 최상위 스텝이 `return`인지, 문서 종류별 필수 필드 포함 |

### 2.3 구조화 진단 출력 포맷 (AI 피드백 최적화)

`mmx verify --format json` 실행 시 다음 초압축 JSON을 stdout으로 출력한다.

```json
{
  "ok": false,
  "diagnostics": [
    {
      "code": "MMX-E003",
      "severity": "ERROR",
      "file": "ir/endpoints/transfer_funds.mmx.json",
      "node_id": "check_balance",
      "message": "Error code 'LOW_BALANCE' is not defined in linked models.",
      "expected": ["ACCOUNT_NOT_FOUND", "INSUFFICIENT_FUNDS", "SAME_ACCOUNT_TRANSFER"],
      "actual": "LOW_BALANCE",
      "fix_scope": "ir/endpoints/transfer_funds.mmx.json#check_balance"
    }
  ],
  "impacted_endpoints": ["transfer_funds"]
}
```

### 2.4 `MMX-E001` 스키마 오류 문구 목록 (2026-12-12, [06 문서](06-self-hosting.md) S0.3)

스키마 검사(`MMX-E001`)의 오류 문구는 검증 라이브러리(Zod)의 기본 영어 문장이 아니라 **컴파일러가 정한 이 목록**에서 나온다(`src/ir/schema-messages.ts`, 로더가 `safeParse`에 넘김). 그래야 셀프 호스팅 컴파일러가 같은 문구를 바이트 단위로 만들 수 있다. 문구는 S0.3 이전에 출력하던 문장과 똑같이 정해, 기존 진단이 바뀌지 않았다. 진단 메시지는 `Schema error at '<경로>': <문구>` 형태다.

| 문제 종류 | 문구 |
| --- | --- |
| 필수 필드 없음 | `Required` |
| 타입이 다름 | `Expected <기대 타입>, received <받은 타입>` (정수 자리에 실수: `Expected integer, received float`) |
| 리터럴 값이 다름 | `Invalid literal value, expected <JSON 값>` |
| 모르는 키 | `Unrecognized key(s) in object: '<키>', '<키>'` |
| 여러 형태 중 어디에도 맞지 않음 | `Invalid input` |
| 구분 필드(`kind`·`op`) 값이 목록에 없음 | `Invalid discriminator value. Expected '<값>' \| '<값>' ...` |
| 열거 값이 목록에 없음 | `Invalid enum value. Expected '<값>' \| '<값>', received '<받은 값>'` |
| 정규식 불일치 (스키마가 따로 문구를 정하지 않은 경우) | `Invalid` |
| 문자열 길이 | `String must contain at least <n> character(s)` / `at most <n>` |
| 배열 길이 | `Array must contain at least <n> element(s)` / `at most <n>` |
| 숫자 범위 | `Number must be greater than <n>` / `greater than or equal to <n>` / `less than <n>` / `less than or equal to <n>` |

스키마가 직접 정한 문구(예: `ID must match ^[a-z][a-z0-9_]{1,48}$`)는 그대로 쓴다. `schema_version` 경로의 오류는 `Expected schema_version "0.1".`로 바꿔 보여준다.

**남은 실행 환경 의존:** JSON 문법 오류의 `Invalid JSON: <문구>` 뒤쪽 문구는 아직 실행 환경(Bun)의 JSON 파서가 만든다. 바꾸면 기존 진단이 달라지므로 S0에서는 두고, S1 전에 정한다 ([06 문서](06-self-hosting.md) S0.3).

## 3. L4 결정론적 트랜스파일러 (mmx build) 상세 명세

### 3.1 결정론 및 재현 가능 빌드 (mmx.lock.json)

- 객체 키 정렬(Canonical Key Ordering) 및 고정 포매터(`Biome`)를 거쳐 **동일한 IR 입력은 OS/시간에 무관하게 바이트 단위로 동일한** `.ts` **파일을 출력**한다.
- 타임스탬프, 랜덤 UUID를 생성 코드에 삽입하지 않는다.
- `mmx.lock.json`에는 다음 항목을 기록하고 빌드 시 검증한다:
  - `mmx_version`, `schema_version`, `template_hash` (트랜스파일러 템플릿 SHA-256)
  - `target_versions` (`bun`, `hono`, `drizzle-orm`, `zod`, `biome`)
  - `ir_hashes`: 각 `.mmx.json` 파일의 SHA-256 해시

### 3.2 IR → TypeScript 결정론적 매핑 테이블

| MMX-IR 요소 | 생성 대상 파일 (generated/) | 생성 코드 패턴 |
| --- | --- | --- |
| `model.env` | `env.ts` | `z.object({ ... }).parse(process.env)` 싱글톤 검증기 |
| `model.tables` | `db/schema.ts`, `db/migrations/*.sql`, `db/client.ts` | Drizzle `pgTable` (및 PoC용 `sqliteTable` 어댑터) + 인덱스/PK |
| `model.errors` | `errors.ts` | `MmxDomainError` 클래스 + HTTP 상태 코드 매핑 테이블 |
| `endpoint.input` | `validators/<id>.ts` | Zod 스키마 (`bodySchema`, `paramsSchema`, `querySchema`) |
| `endpoint.auth` | `middleware/auth.ts` | RBAC 역할 검사 Hono 미들웨어 |
| `endpoint.idempotency` | `middleware/idempotency.ts` | `Idempotency-Key` 헤더 기반 트랜잭션 결과 캐시/중복 차단 래퍼 |
| `endpoint.steps` | `endpoints/<id>.ts`, `app.ts` | Hono 핸들러 내부 순차 실행 + 각 스텝 상단 `// @mmx-node: <file>#<step_id>` 주석 |
| `op: "transaction"` | 스텝을 포함한 파일 | `await db.transaction(async (tx) => { ... })` + 복수 `for_update` 시 ID 오름차순 정렬 락 헬퍼 |
| `op: "parallel"` | 스텝을 포함한 파일 + `runtime.ts` | 세마포어 기반 `runWithConcurrency(max_concurrency, tasks, mode)` 런타임 헬퍼 |
| `op: "http_call"` | 스텝을 포함한 파일 + `runtime.ts` | `AbortSignal.timeout(timeout_ms)` + Exponential Backoff 재시도 + Zod 응답 파싱 + `fallback` 처리 |
| `endpoint.tests` | `tests/<id>.test.ts` | `bun:test` 기반 시드 주입·HTTP `app.request()` 호출·응답 단언 자동 생성 |
| `kind: "fn"` (v0.4) | `fns/<id>.ts`, `tests/fn_<id>.test.ts` | Zod 입력 검증 + `execute_<id>(deps)` 비동기 함수 + 계약 테스트. M16부터 `execute_<id>`는 입력 전체를 검증한 뒤 `run_<id>`(검증 없는 본문)를 부른다 |
| 내부 호출 검증 생략 (M16, [06 문서](06-self-hosting.md) G10) | `call`·`fn` 본문 `map`/`reduce`를 쓰는 파일 | 검사기가 호출 인자마다 정적 확인 여부를 기록한다. 확인된 인자 = 매개변수가 `min`·`max`·`pattern`·`default` 없는 `string`·`int`·`boolean`(또는 그 배열)이고 추론한 인자 타입이 같은 종류이며 null 허용이 맞는 것. `decimal`·`json`·`ref`·열거형 등은 확인하지 않는다. 확인된 인자가 하나 이상이고 선언된 매개변수를 모두 넘기는 호출만 `run_<id>`(가져오기 이름 `fnRun_<id>`)를 부르고, 확인 못 한 인자는 그 인자만 `argsSchema_<id>.shape.<p>.parse`로 검증한다. 그 밖의 호출은 전과 같이 `execute_<id>`. `command`·`endpoint`·`job`·테스트·`index.ts`의 `fns` 맵은 항상 `execute_<id>`(경계 검증) |
| `kind: "command"` (v0.4) | `commands/<id>.ts`, `cli.ts`, `tests/cmd_<id>.test.ts` | 인자·플래그 Zod 검증 + `run_<id>(deps)` → `{ exitCode, stdout, json? }`, Commander 기반 단독 CLI |
| 라이브러리 내보내기 (v0.4) | `index.ts` | `createApp`, `fns`, `commands`, `jobs`, `createSqliteDatabase`, `loadEnv`, 표준 라이브러리 재내보내기 |
| `op: "let"` + `type` (v0.4) | 스텝을 포함한 파일 | `const step_<id> = <Zod 스키마>.parse(<식>)` — 캐스트 없이 런타임 검증으로 타입 확정 |
| `op: "fs_*"` (v0.4) | 스텝을 포함한 파일 + `runtime.ts` | `fsHelpers.resolveJailedPath` 기반 루트 감옥 파일 입출력. M15의 `fs_exists`·`fs_delete`는 `fsHelpers.exists`·`fsHelpers.remove`를 쓴다(쓸 때만 생성) |
| `path.*` (M15) | `runtime.ts` | 문자열만 다루는 `path` 헬퍼(항상 `/`). 호출한 프로젝트에만 생성되어 기존 생성물은 바이트 단위로 같다 |
| `asset.text('<이름>')` (M15) | `assets.ts` + 쓰는 파일 | 식이 참조한 `assets/` 파일만 LF 정규화해 묶고 쓰는 파일이 import. 참조가 없으면 `assets.ts`를 만들지 않는다 |
| 이름 공간 폴더 (M15) | `fns/<폴더>.<id>.ts`, `types.ts`, `index.ts` | 파일 이름은 폴더를 `.`으로 이음(`fns/text.norm.ts`), TypeScript 식별자는 `$`로 이음(`execute_text$norm`, `type_text$word`), `index.ts`의 `fns` 맵 키는 한정 이름(`"text/norm"`). 출력은 평평한 폴더 |

### 3.3 generated/ vs custom/ 물리 격리 및 린트 가드레일

- `generated/` 최상단 주석: `// DO NOT EDIT. Auto-generated by mmx build.`
- `tsconfig.json` 강제 옵션:

```
"strict": true
"noUncheckedIndexedAccess": true
"exactOptionalPropertyTypes": true
"noImplicitReturns": true
"noFallthroughCasesInSwitch": true
```

- `biome.json`의 `overrides`에서 `custom/**` 폴더에 다음 규칙을 `error` 레벨로 강제한다:
  - `suspicious/noExplicitAny`: error
  - `style/noRestrictedGlobals`: `fetch`, `process`, `Bun` 금지
  - `style/noRestrictedImports`: `fs`, `node:fs`, `node:http`, `node:net`, `drizzle-orm`, `../generated/db/*` 임포트 차단
  - `@ts-ignore`, `@ts-expect-error`, `as` 타입 단언 차단 커스텀 검사(`runner/typecheck.ts`에서 추가 AST/정규식 체크 수행)

## 4. 소스 맵 역추적 및 테스트 러너 (mmx test)

### 4.1 @mmx-node 역매핑 알고리즘 (src/transpiler/sourcemap.ts)

1. 트랜스파일러는 모든 스텝 생성 코드 블록 시작점에 `// @mmx-node: <ir_file>#<node_id>` 마커를 삽입한다.
2. `tsc --noEmit`, `biome check`, `bun test` 실패 시 출력된 `(filePath, lineNumber)`를 파싱한다.
3. 해당 파일의 `lineNumber`에서 위쪽 방향으로 가장 가까운 `// @mmx-node:` 마커를 탐색한다.
4. 오류 메시지를 원본 IR 위치 `{ file, node_id, source_file, source_line, compiler_error }` 구조로 변환해 터미널에 출력한다.
5. `custom/` 폴더에서 발생한 오류는 `fix_scope: "custom/<module>.ts"`로 직접 매핑한다.

### 4.2 테스트 DB 어댑터 전략

- **기본 모드 (**`mmx test`**):** `bun:sqlite` 인메모리 DB에 Drizzle 스키마를 즉시 푸시하여 밀리초 단위로 계약 테스트 실행.
- **PostgreSQL 모드 (**`mmx test --pg`**):** Docker가 실행 중일 때 Testcontainers PostgreSQL 컨테이너를 기동하여 `FOR UPDATE` Row Lock 및 실제 동시성(10개 병렬 이체 요청 등) 테스트 수행.

## 5. mmx prompt 컨텍스트 번들러 명세 (Zero-API / Zero-MCP)

AI에게 API 호출 없이 최소 토큰으로 정확한 컨텍스트를 전달하기 위한 로컬 출력 도구다.

- **명령어:** `mmx prompt --scope ir/endpoints/transfer_funds.mmx.json [--error-log last_verify.json]`
- **출력 구성 (표준출력 stdout, 파이프/클립보드 복사 최적화):**
  1. 대상 `kind`(`model`·`endpoint`·`job`·`fn`·`command` 5종 모두)에 해당하는 **축약 JSON Schema** (전체 스키마를 넣지 않고 필요한 부분만 추출하여 LLM Attention 희석 방지). 종류는 파일의 `kind` 값으로, 아직 없는 새 파일이면 폴더(`ir/models/`·`ir/jobs/`·`ir/fns/`·`ir/commands/`·`ir/endpoints/`)로 정한다.
  2. 대상 `.mmx.json` 현재 내용 (신규 작성 시 생략).
  3. `uses`에 연결된 모델의 **테이블 컬럼·타입·에러 코드 요약표** (원본 모델 전체 JSON보다 50% 이상 압축).
  4. **호출 가능한 `fn` 목록 (v0.4):** 대상이 `model`이 아니면 프로젝트의 `fn` 이름·입력 타입·출력 타입을 한 줄씩 보여 준다(예: `validate_and_hash_spec(name: string, tags: array<string>) -> json`). 대상 자신은 뺀다(자기 호출은 재귀라 `MMX-E013`).
  5. `--error-log` 지정 시 직전 `mmx verify` 또는 `mmx test`의 구조화 진단 블록.
  6. `--with-examples` 지정 시 작성 규칙. 마지막 단계 규칙은 대상 종류에 맞춘다(`endpoint`는 `status`, `fn`은 `value`, `command`는 `exit_code`, `job`은 `return` 없음).
- **출력 토큰 추정치:** stderr에 추정 토큰 수를 표시하여 사용자가 프롬프트 비대화를 즉시 인지할 수 있게 한다.
- **사용 불가 연산자 제거 (v0.4):** 프로젝트에 `fs` capability가 없으면 `fs_read`/`fs_write`/`fs_list`/`fs_exists`/`fs_delete`(M15), 호출할 수 있는 `fn` 문서(대상 자신 제외)가 없으면 `call`과 `map`/`reduce`의 `fn`·`args` 필드(M12)를 축약 스키마에서 뺀다. 프로젝트에 `type` 문서가 없으면 TypeRef의 `ref` 갈래를, 대상이 `model`이면 `ref`·`json_any`·`map`을 뺀다(M13·M14). `Callable Fns` 목록은 한정 이름으로 적고 다른 이름 공간의 `export: false` `fn`은 뺀다(M15). 토큰 예산은 5,700(M12에서 `select`·`stop_when` 추가로 5,500→5,600, M14에서 모든 문서에서 쓰는 `map` 타입 추가로 5,600→5,700). 범용 확장으로 커진 스키마가 백엔드 전용 프로젝트의 토큰 비용을 늘리지 않게 하기 위함이다. 뺄 때 위치로 가리키는 참조(`#/definitions/LeafStep/anyOf/16` 등)도 함께 고친다: 남은 참조는 번호를 다시 매기고, 뺀 갈래를 가리키던 참조는 지운다(2026-12-12 고침 — 그전에는 없는 위치나 다른 연산을 가리켰다. 골든 변경 목록 `tests/golden/changes/fix-pruned-schema-refs.tsv`).

## 6. CLI 종료 코드 규약 (Exit Codes)

자동화 스크립트 및 AI 코딩 에이전트(도구 무관)가 실행 결과를 결정론적으로 판별할 수 있도록 종료 코드를 고정한다.

| 종료 코드 | 의미 |
| --- | --- |
| `0` | 성공 (검증·빌드·테스트 모두 통과). `mmx exec`는 command가 반환한 `exit_code`를 그대로 사용 — command 자체의 실패는 도메인 에러·잘못된 입력 데이터·작업 폴더 밖 경로 `1`, 잘못된 인자 `2` (01 문서 3.5) |
| `1` | 일반 실행 오류 (파일 없음, 설정 오류, CLI 인자 오류) |
| `2` | L3 정적 의미 검증 실패 (`mmx verify` 오류 존재) |
| `3` | L4 타입체크(`tsc`) 또는 린트(`Biome`) 실패 |
| `4` | L5 테스트(`bun test`) 실패 |
| `5` | `mmx.lock.json` 재현성 불일치 (환경/버전 드리프트) |
