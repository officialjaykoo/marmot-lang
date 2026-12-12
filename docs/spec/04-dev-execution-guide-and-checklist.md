# [MarmotLang] 04. AI 코딩 에이전트 개발 실행 지침서 및 태스크 체크리스트

> **⚠ 08 문서·`AGENTS.md`로 대체됨 (2026-12-12) — 이전 설계 기록.** 1~2장(에이전트 규칙·작업 루프)은 루트 [`AGENTS.md`](../../AGENTS.md)가 대체한다(하드 제약이 새 방향으로 바뀜). 3~4장은 v0.4 마일스톤 M0~M16·S0~S1 진행 기록으로, 5장은 기존 TS 구현용 작업 지시 틀로 남긴다. 4장 끝의 "다음: VM 설계(07 문서)"는 취소됐다 — 다음 작업은 [08 문서](08-redesign.md) 8장 1단계다.

| 항목 | 내용 |
| --- | --- |
| **적용 대상** | `marmot-lang (mmx)` 프로젝트를 개발하는 모든 AI 코딩 에이전트 및 인간 개발자 (특정 도구·벤더 비종속) |
| **작성일** | 2026-12-06 (KST) |
| **기반 문서** | • MarmotLang (mmx) 프로젝트 방향성 및 상세 설계 명세서 v0.3<br>• [MarmotLang] 01. MMX-IR v0.1 JSON Schema 및 참조 샘플 명세서<br>• [MarmotLang] 02. mmx CLI·정적 검증기·트랜스파일러 상세 구현 설계서<br>• [MarmotLang] 03. 4-Way 선행 벤치마크(Go/Pivot) 실행 프로토콜 및 테스트 명세서 |
| **운영 가이드** | 본 문서의 1~2장을 저장소 루트의 `AGENTS.md`로 구성하고, 3장의 마일스톤(M0~M5)을 순차적으로 실행·검증한다. 이후 진행(M6~M11)과 다음 작업 방식은 4~5장을 따른다. |
| **개정일** | 2026-12-11 (KST) — 범용 언어 확장(v0.4) 진행 기록 및 단일 검증 명령 `bun run check` 반영 |

## 1. 에이전트 절대 준수 규칙 (Hard Constraints — 위반 시 즉시 롤백)

에이전트는 어떤 구현 편의를 위해서도 아래 8가지 제약을 위반해서는 안 된다.

- **Zero-API / Zero-MCP 엄수:** 프로젝트 내 어떠한 소스 파일에도 LLM API 클라이언트(`@google/genai`, `openai`, `@anthropic-ai/sdk` 등), API 키 요청, HTTP 에이전트 데몬, MCP 서버(`@modelcontextprotocol/sdk`)를 설치하거나 구현하지 말라. `mmx`는 100% 오프라인 CLI 도구다.
- **타겟 및 개발 스택 고정:** 런타임과 패키지 매니저는 `Bun`만 사용한다. 트랜스파일러 출력 스택은 `Hono + Drizzle ORM + Zod + Biome`로 고정한다. Express, Prisma, Jest, ESLint, Prettier를 도입하지 말라.
- **타입 안전성 우회 금지:** `tsconfig.json`의 `strict`, `noUncheckedIndexedAccess`, `exactOptionalPropertyTypes`, `noImplicitReturns`를 완화하지 말라. 소스 코드와 생성 코드 모두에 `any`, `as unknown as`, `@ts-ignore`, `@ts-expect-error`를 사용하지 말라.
- **과설계 금지 (Scope Creep 차단):**
  - LLVM/MLIR 백엔드나 자체 바이트코드 VM을 만들지 말라.
  - `MMX-IR` 스키마에 중첩 `Branch`/`Loop` 제어흐름 노드를 추가하지 말라. 단, 본문을 별도 `fn` 문서로 **참조**하는 `map`/`reduce`는 다른 문서에 대한 참조이지 중첩 노드가 아니므로 허용한다(순환 참조는 `MMX-E013`으로 계속 금지, [06 문서](06-self-hosting.md) 결정 D2).
  - TypeScript 호스트 코드 내부의 데이터흐름을 추적하는 정적 순수성 분석기를 작성하지 말라(`custom/`은 컨텍스트 미주입 + `Biome` 린트 규칙으로만 격리한다).
  - 분산 SAGA 보상 트랜잭션을 구현하지 말라.
- **결정론적 코드 생성 보장:** `mmx build` 출력 파일에 생성 시각, 랜덤 ID, OS별 경로 구분자(`\`)가 들어가면 안 된다. 동일 IR로 `mmx build`를 두 번 실행했을 때 `git diff`는 0바이트여야 한다.
- **금융/정밀 연산 규칙:** `decimal` 타입을 JavaScript `number` 부동소수점으로 변환하지 말라.
- **MIT 라이선스 및 네이밍 준수:** 저장소명 `marmot-lang`, CLI `mmx`, 확장자 `.mmx.json`, IR명 `MMX-IR`, 라이선스 `MIT`를 일관 유지하라.
- **검증 없는 완료 보고 금지:** 모든 마일스톤은 지정된 터미널 검증 명령어(`bun run check` = `bunx tsc --noEmit && bunx biome check . && bun test`)가 종료 코드 `0`으로 통과한 실제 실행 로그가 있어야만 완료로 간주한다.

## 2. 에이전트 표준 작업 루프 (Standard Execution Loop)

각 태스크를 수행할 때 에이전트는 다음 5단계 결정론적 루프를 반복한다.

1. **명세 확인:** 해당 태스크와 연결된 문서(01~03)의 섹션을 확인하고 변경할 파일 목록을 먼저 계획한다.
2. **테스트 선작성(TDD):** 구현 코드보다 실패하는 단위/통합 테스트(`tests/*.test.ts`)를 먼저 작성한다.
3. **최소 구현:** 명세에 정의된 범위만 정확히 구현한다(불필요한 추상화·미사용 유틸 금지).
4. **3중 자동 검증 실행:**

```
bun run check   # bunx tsc --noEmit && bunx biome check . && bun test
```

5. **실패 시 국소 수정 및 재검증:** 오류 로그를 기반으로 원인을 수정하고 3중 검증이 모두 `exit 0`이 될 때까지 반복한 뒤, 마일스톤 단위로 명확한 커밋을 남긴다.

## 3. 단계별 마일스톤 및 태스크 체크리스트 (M0 ~ M5)

### Milestone 0. 저장소 부트스트랩 및 가드레일 구축

- **목표:** 실행 가능한 빈 `marmot-lang` Bun 프로젝트와 엄격한 린트·타입체크 기반 구축.
- **태스크 체크리스트:**
  - `git init -b main`, `LICENSE`(MIT), `.gitignore`, `README.md`, `AGENTS.md` 생성
  - `package.json` 작성 (`bin: { "mmx": "./src/cli/index.ts" }`, 의존성: `zod`, `zod-to-json-schema`, `commander`, `hono`, `drizzle-orm`, `decimal.js`, 개발 의존성: `@biomejs/biome`, `typescript`, `@types/bun`)
  - 엄격 `tsconfig.json` 및 `biome.json`(`custom/**` 보안 린트 오버라이드 포함) 작성
  - `src/cli/index.ts` 스켈레톤 및 `mmx --version` 동작 확인
- **완료 조건 (DoD):** `bun run src/cli/index.ts --version`, `bunx tsc --noEmit`, `bunx biome check .` 모두 `exit 0`.

### Milestone 1. MMX-IR v0.1 Zod 스키마, JSON Schema 추출 및 참조 픽스처

- **목표:** 문서 01의 `MMX-IR` v0.1 규격을 코드로 확정하고 픽스처 2종이 스키마를 통과하게 함.
- **태스크 체크리스트:**
  - `src/ir/schema.ts`: `model`, `endpoint`, `job` 파일 및 10종 `op` 연산자, 내장 타입(`decimal`, `uuid`, `timestamp`, `enum` 등), `$env` 참조 Zod 스키마 구현
  - `scripts/export-schema.ts`: `schemas/mmx-ir-v0.1.schema.json` 자동 생성 스크립트 구현
  - `src/ir/loader.ts`: 멀티 파일 `.mmx.json` 로더 및 `uses` 의존 파일 해결기 구현
  - `src/ir/expr-guard.ts`: 제한된 TypeScript 표현식 금지 토큰(`;`, `=`, `await`, `fetch`, `process`, `eval` 등) 차단기 구현
  - `fixtures/scenario1_transfer/` (`banking.mmx.json`, `transfer_funds.mmx.json`) 및 `fixtures/scenario3_dashboard/` (`dashboard.mmx.json`, `get_user_dashboard.mmx.json`) 작성
  - 정상 픽스처 통과 및 의도적 오류 픽스처 거부 단위 테스트 작성
- **완료 조건 (DoD):** `bun run schema:export` 성공 + `bun test tests/ir/` 100% 통과.

### Milestone 2. L3 정적 의미 검증기(mmx verify) 및 mmx prompt 구현

- **목표:** 문서 02의 15개 오류 코드(`MMX-E001`~`MMX-E015`), 의존성 영향 분석, Zero-API 컨텍스트 번들러 완성.
- **태스크 체크리스트:**
  - `src/verifier/dep-graph.ts`: 파일·테이블·노드 간 의존성 그래프 및 변경 영향 엔드포인트 산출 구현
  - `src/verifier/rules/`: `MMX-E001` ~ `MMX-E015` 개별 규칙 구현 (평문 시크릿 차단, 미선언 에러 코드·컬럼, 트랜잭션 내 `http_call` 금지, `for_update` 오용 차단, 중첩 제어흐름 차단 등)
  - `src/verifier/diagnostics.ts`: 초압축 JSON 진단 및 터미널 요약 출력 포매터 구현
  - `src/cli/commands/verify.ts`: `mmx verify [--changed] [--format json]` 연동 (오류 시 종료 코드 `2`)
  - `src/cli/commands/prompt.ts`: `mmx prompt --scope <file> [--error-log <file>]` 최소 스키마 + 의존 모델 요약 stdout 출력 구현
  - `MMX-E001`~`MMX-E015` 각 오류 코드별 최소 1개 이상의 네거티브 테스트 케이스 작성
- **완료 조건 (DoD):** 15개 오류 코드 단위 테스트 + 정상 픽스처 `mmx verify` 통과(`exit 0`) + 오류 픽스처 `exit 2` 확인.

### Milestone 3. L4 최소 트랜스파일러(mmx build) — 시나리오 1, 3 우선 구현

- **목표:** 4-Way 선행 벤치마크 1단계를 실행할 수 있도록 시나리오 1(계좌 이체)과 시나리오 3(병렬 집계)을 100% 작동하는 TypeScript 코드로 변환.
- **태스크 체크리스트:**
  - `src/transpiler/lockfile.ts`: `mmx.lock.json` 생성 및 결정론적 해시 검증 구현
  - `src/transpiler/emit-drizzle.ts`: `model.tables` → Drizzle 스키마(PostgreSQL + SQLite 어댑터) 생성
  - `src/transpiler/emit-zod.ts`: `env.ts`, `validators/*.ts`, `errors.ts` 생성
  - `src/transpiler/emit-hono.ts`: `guard`, `transaction`, `db_get`(Canonical PK 정렬 `for_update` 포함), `db_update`, `db_insert`, `parallel`(동시성 제한 + `all_settled`), `http_call`(타임아웃·재시도·Fallback), `return`, `idempotency` 미들웨어 코드 생성
  - `src/transpiler/sourcemap.ts`: `// @mmx-node: <file>#<id>` 주석 삽입 및 `tsc`/`biome`/`bun test` 오류 라인 역매핑 파서 구현
  - `src/transpiler/emit-tests.ts`: IR의 `tests` 명세 → `generated/tests/*.test.ts` 생성
  - `src/runner/typecheck.ts` 및 `src/cli/commands/build.ts`, `test.ts` 연동 (`mmx build`, `mmx test`)
  - 결정론 테스트: `mmx build` 연속 2회 실행 후 출력 파일 SHA-256 해시 100% 일치 확인
- **완료 조건 (DoD):** 시나리오 1, 3 픽스처에서 `mmx verify && mmx build && mmx test` 전체 `exit 0` 통과.

### Milestone 4. 4-Way 선행 벤치마크(1단계) 하네스 구축 및 Go/Pivot 검증

- **목표:** 문서 03의 프로토콜에 따라 **A2(Bun+Hono+Drizzle+Zod) vs C(MMX-IR)**를 시나리오 1, 3에 대해 공정 비교할 수 있는 블랙박스 테스트 스위트와 측정 하네스 구축.
- **태스크 체크리스트:**
  - `benchmarks/suites/scenario1_transfer.test.ts`: 정상 이체, 부동소수점 정밀도, 5개 동시 이체 요청 Race Condition 검증, 멱등성 중복 요청 검증, Step 1~3 변경 테스트 작성
  - `benchmarks/suites/scenario3_dashboard.test.ts`: 로컬 Mock 외부 서버(지연/500 에러/동시 요청 카운터 포함) 기반 병렬 집계·타임아웃·Fallback·재시도 테스트 작성
  - `benchmarks/baselines/a2_framework/`: A2 비교군용 공정 스타터(표준 `Hono` + `Drizzle` + `Zod` + 엄격 `tsconfig` + 공용 에러 핸들러) 세팅
  - `benchmarks/score.ts`: M1~M8 지표 집계 및 결과 JSON/Markdown 리포트 생성 스크립트 구현
- **완료 조건 (DoD):** C(생성 코드)와 A2(참조 구현)가 동일한 블랙박스 테스트 스위트에서 실행 가능하며, Go/Pivot 판정 리포트 초안 생성 완료.

| 단계 통과 가드레일 (Human Checkpoint) |
| --- |
| **Milestone 4 완료 시 에이전트는 작업을 일시 정지하고 사용자에게 A2 vs C 벤치마크 결과 리포트를 보고한다.**사용자가 **GO**를 승인한 경우에만 Milestone 5로 진행한다. |

### Milestone 5. 전체 MVP 확장 (시나리오 2, 4, 5 및 mmx init·PostgreSQL 테스트)

- **목표:** GO 승인 후 나머지 연산자(`db_query`, `custom_call`, `job` ETL 스트리밍·DLQ)와 PostgreSQL 동시성 테스트를 완성해 v0.1 릴리스 준비.
- **태스크 체크리스트:**
  - `mmx init` 명령어 완성 (신규 프로젝트 디렉토리·설정·`custom/` 샘플 자동 생성)
  - `db_query`(커서 페이징·복합 필터), `custom_call`(Escape Hatch 바인딩 및 `Biome` 린트 격리 검증) 트랜스파일 구현
  - `kind: "job"` (CSV/JSON 스트리밍 검증, 청크 업서트, Exponential Backoff, DLQ 분리) 트랜스파일 구현
  - `mmx test --pg`: Testcontainers PostgreSQL 기반 실제 `FOR UPDATE` 동시성 테스트 검증
  - 시나리오 2, 4, 5 픽스처 및 블랙박스 테스트 100% 통과
  - `bun build --compile src/cli/index.ts --outfile dist/mmx` 단일 실행 바이너리 빌드 검증
- **완료 조건 (DoD):** 시나리오 1~5 전체 `mmx verify && mmx build && mmx test` 통과 및 단일 바이너리 실행 확인.

## 4. 확장 마일스톤 진행 기록 (M6 ~ M11)

M5 이후에는 실제 프로젝트 요구(참조 픽스처 시나리오 6~11)를 기준으로 언어를 확장했다. 각 단계는 해당 `tests/m*/` 테스트와 3중 검증으로 완료를 판정했다.

| 마일스톤 | 내용 | 참조 픽스처 | 검증 테스트 |
| --- | --- | --- | --- |
| M6 | AI 작성 흐름(`mmx prompt` 확장, `AGENTS.md`·작성 가이드 생성), OpenAPI 3.1, `mmx dev` | 시나리오 6 (AI 게이트웨이) | `tests/m6/` |
| M7 | bigint 연산, 여러 줄 CSV·`db_cursor`, SHA-256 실행 기록, `mmx run` | 시나리오 7 (퀀트 거래 원장) | `tests/m7/` |
| M8 | `custom_call` 중첩 JSON 타입, `db_update` 충돌 검사, 배열 타입, 정적 파일 호스팅 | 시나리오 8 (맞고 엔진) | `tests/m8/` |
| M9 | 선택적 본문 필드, CORS, 바이너리·원시 응답 | 시나리오 9 (픽셀 스튜디오) | `tests/m9/` |
| M10 | 릴리스 서명, semver, MIME 처리 | 시나리오 10 (릴리스 제어) | `tests/m10/` |
| M11 | **범용 언어 확장 (v0.4):** `fn`, `command`, `fs` capability, `let`/`map`/`reduce`/`call`/`db_delete`/`fs_*`, 표준 라이브러리, `mmx exec`, `mmx compile` — 상세는 [05 문서](05-general-purpose-extension.md) | 시나리오 11 (범용 도구) | `tests/m11/` |
| 개발 환경 정비 | AI 도구 중립화: 규칙은 `AGENTS.md` 한 곳(`CLAUDE.md`·`GEMINI.md`는 가져오기만), 완료 판정 단일 명령 `bun run check`, `mmx init`이 만드는 안내 문서의 도구 중립화, 벤치마크 트라이얼 기록에 선택 항목 `agent` 추가, 명세 `.docx` → `docs/spec/` Markdown 전환 | — | `tests/agent-env/` |
| M11 후속 | `mmx prompt`의 `fn`/`command` 지원, `command` 실패 처리 규칙(종료 코드 1·2 + 표준에러 JSON), 범용 영역 4자 비교 시나리오 6 (Step 0 기준선) | 시나리오 11 + 벤치마크 시나리오 6 | `tests/verifier/prompt-kinds.test.ts`, `tests/m11/command-errors.test.ts`, `benchmarks/suites/scenario6_general_tool.test.ts` |
| 셀프 호스팅 계획 | [06 문서](06-self-hosting.md) 작성, 결정 D1~D7 확정 및 관련 명세(00·01·03·04·05, `AGENTS.md`) 반영 | — | 문서 검사 `tests/agent-env/` |
| S0.4 기준 출력 고정 (2026-12-12) | 모든 픽스처의 검증 보고서·빌드 결과·`mmx prompt` 묶음·망가뜨린 입력의 진단을 해시 목록(`tests/golden/manifest.json`, 349개)으로 고정. 갱신은 `bun run golden:update` | 픽스처 1~11 | `tests/golden/golden.test.ts` |
| S0.2 정렬 결정론 (2026-12-12) | 컴파일러의 정렬 60곳(`localeCompare` 48곳 + 기본 `.sort()` 12곳)을 코드 포인트 순서 `compareCodePoints`로 통일. 출력 차이는 시나리오 9의 응답 헤더 순서 1곳뿐(순서만 바뀜, 골든 갱신). 생성 프로그램 안의 정렬 4곳은 그대로 둠 | 픽스처 1~11 | `tests/ir/ordering.test.ts`, `tests/golden/` |
| S0.3 스키마 오류 문구 자체화 (2026-12-12) | `MMX-E001` 문구를 Zod 기본 문장 대신 컴파일러 소유 목록(02 문서 2.4절)에서 생성. 문장은 기존과 동일 — 출력 차이 없음 | 픽스처 1~11 | `tests/ir/schema-messages.test.ts`, `tests/golden/` |
| S0.1 핵심·구동부 분리 (2026-12-12) | 순수 함수 `compileProject`(`src/core/`)가 프로젝트 텍스트에서 검증 보고서·생성 파일·락파일을 만들고, 파일 읽기·쓰기·git·tsc·Biome는 구동부가 맡음. 핵심의 가져오기 그래프에 파일 시스템·프로세스·Bun API가 없음을 테스트로 고정. 출력 차이 없음 | 픽스처 1~11 | `tests/core/core.test.ts`, `tests/golden/` |
| S1.0 표현식 문법 정식화 (2026-12-12) | 01 문서 2.2.1절 문법, 비재귀 파서(`src/ir/expr-parser.ts`), 후위식 스택 타입 추론. 잘못된 식은 `MMX-E007`. 정상 픽스처 출력 불변(`schema_version` 0.1 유지), 골든은 망가뜨린 입력 335건만 갱신(`tests/golden/changes/s1.0-expression-grammar.tsv`) | 픽스처 1~11 | `tests/ir/expr-parser.test.ts`, `tests/golden/` |
| M12 `fn` 참조 반복·`select` (2026-12-12) | `map`/`reduce`의 본문을 다른 `fn`으로 참조(`fn` + `args`), `reduce.stop_when`, `select` 연산. `fn` 참조 순환은 `MMX-E013`. 시나리오 12(JSON 토큰화기). 기존 픽스처의 검증·빌드 출력 불변, 골든은 `prompt` 묶음과 `op` 오류 문구만 갱신(`tests/golden/changes/m12-fn-iteration-select.tsv`). 프롬프트 예산 5,600 | 픽스처 1~12 | `tests/m12/fn-iteration.test.ts`, `tests/golden/` |
| M13 이름 있는 타입·`json_any` (2026-12-12) | `type` 문서 종류(레코드 `fields`, 태그 합 타입 `tag` + `variants`), `ref`·`json_any` 타입, `generated/types.ts`, `json.tryParse`·`kind`·`get`·`has`·`flatten`(쓸 때만 생성). 모양 오류 `MMX-E001`, 없는 타입 `MMX-E003`, 타입 순환 `MMX-E013`. 시나리오 13(검증 전 JSON 문서 검사기). 기존 픽스처의 검증·빌드 출력 불변, 골든은 `prompt` 묶음과 문서 종류 오류 문구만 갱신(`tests/golden/changes/m13-types-json.tsv`) | 픽스처 1~13 | `tests/m13/types-json.test.ts`, `tests/golden/` |
| M14 문자열·정규식·사전·집합 (2026-12-12) | `str`·`arr` 추가 함수, `re`·`map`·`set`, `map` 타입(모델 열 금지 `MMX-E001`). 쓸 때만 생성, 새 정렬은 코드 포인트 순서. 템플릿 리터럴 안의 `steps.`·`env.` 변환 고침. 시나리오 14(텍스트 템플릿 생성기). 기존 픽스처의 검증·빌드 출력 불변, 골든은 `prompt` 묶음만 갱신(`tests/golden/changes/m14-stdlib.tsv`). 프롬프트 예산 5,700 | 픽스처 1~14 | `tests/m14/stdlib.test.ts`, `tests/golden/` |
| M15 파일·경로·자산·이름 공간 (2026-12-12) | `fs_exists`·`fs_delete` 연산(연산 21개), `path.*`, 내장 텍스트 자산(`assets/` + `asset.text('<이름>')` → `generated/assets.ts`), `command.fs_roots`(플래그로 fs 루트 지정). 폴더 이름 공간(`ir/fns/text/norm.mmx.json` = `text/norm`, 참조는 항상 한정 이름), `fn`·`type`의 `export: false`(다른 이름 공간에서 참조하면 `MMX-E003`), 잘못된 폴더 이름·같은 한정 이름의 `fn` 둘은 `MMX-E002`. 새 오류 코드 없음. 쓸 때만 생성. 시나리오 15(여러 모듈로 나뉜 파일 도구). 기존 픽스처의 검증·빌드 출력 불변, 골든은 `prompt` 묶음 42개와 `op` 오류 문구(허용 목록에 두 연산 추가) 32개만 갱신(`tests/golden/changes/m15-files-namespaces.tsv`). 프롬프트 예산 5,700 유지 | 픽스처 1~15 | `tests/m15/`, `tests/golden/` |
| M16 내부 호출 검증 생략 (2026-12-12) | 검사기가 호출 인자마다 정적 확인 여부를 기록하고, 확인된 인자는 Zod 검증 없이 `run_<id>`로 넘김(확인 못 한 인자만 검증). 경계(`command`·`endpoint`·`job`·테스트)는 그대로 전체 검증. 누적값 제자리 추가는 미룸. 골든은 시나리오 11~15 빌드 출력 17개만 갱신(`tests/golden/changes/m16-internal-calls.tsv`). 스캐너 16 KB 2,433→54 ms(`benchmarks/results/m16_perf_*.md`) | 픽스처 1~15 | `tests/m16/internal-calls.test.ts`, `tests/golden/`, `benchmarks/m16-perf.ts` |
| AI 작성 강점 벤치마크 (2026-12-12) | 같은 모델(Sonnet)이 같은 요구사항 7개를 marmot과 TS로 작성, 같은 판정 테스트로 채점. 첫 시도 통과 marmot 2/7 대 TS 7/7, 최종 6/7 대 7/7, 실행 전 오류 14 대 0, 실행 후 실패 테스트 14 대 0, 소스 토큰 1.57배. 03 문서 5.2절 기준 PIVOT 조건(회귀율 M4는 미측정). 결과 `benchmarks/results/ai_authoring_report.md`, 재실행 `benchmarks/ai-authoring/README.md` | 과제 t1~t7 | `benchmarks/ai-authoring/harness/check-references.ts` |

**현재 상태 (2026-12-12):** M0~M11 완료, `bun run check` 종료 코드 0. 셀프 호스팅 S0 완료 (S0.4·S0.2·S0.3·S0.1, `main`에 병합). S0.5(표현식 문법)는 S1.0으로 옮김. S1 진행 중 (`s1` 브랜치): S1.0·M12·M13·M14·M15·M16 완료. S1.R 진행 중: 점검 목록은 06 문서 5.2절(R1~R11). R2~R6 **완료** (실행 테스트 `tests/s1r/`, 문서 갱신). R1(정렬 4곳 → 코드 포인트)·R7(건너뛴 단계 읽기 경고, `MMX-E004` WARN) **완료**, R9(파일럿) **보류** — VM 설계 문서(07) 뒤에 다시 정함. 미룸 R8·R10·R11. 다음: 새 세션에서 VM 설계(07 문서). 주의: `AGENTS.md` 하드 제약 4가 "custom bytecode VM 금지"라 VM 설계 전에 이 제약을 고칠지 결정이 필요함. 버그 2건 수정(계약 테스트의 파일 여러 개, 프롬프트 스키마의 위치 참조).

**M16 진행 기록 (이어받기용):** 결정(2026-12-12, 사용자 승인) — ① 기준 출력은 시나리오 11~15 빌드 출력에 한해 바뀌어도 되고 변경 목록을 남긴다 ② 내부 호출 검증 생략은 **정적으로 확인된 인자만**(인자 단위; 확인 못 한 인자는 그 인자만 검증) ③ 누적값 제자리 추가는 미루고 ① 뒤 측정으로 다시 판단. 하위 항목: M16.1 기준선 측정 — **완료**: `bun run benchmarks/m16-perf.ts <label>` → `benchmarks/results/m16_perf_<label>.{json,md}`, 변경 전 `before` 기록(스캐너 16 KB 2.4초, 입력 4배에 시간 약 13~15배 = 제곱). M16.2 내부 호출 검증 생략 — **완료**: 검사기가 호출 인자마다 정적 확인 여부를 기록(`runSemanticRules`의 두 번째 인자, 규칙은 `isStaticallyConfirmed`: 제약·기본값 없는 string/int/boolean과 그 배열, 같은 종류, null 허용 일치). 생성 코드는 `execute_X`(전체 검증) → `run_X`(검증 없는 본문), 확인된 인자가 있고 모든 매개변수를 넘기는 호출만 `fnRun_X`로 부르고 확인 못 한 인자만 `.shape.<p>.parse`. 골든은 시나리오 11~15 빌드 출력 17개만 바뀜(`tests/golden/changes/m16-internal-calls.tsv`). 변경 후 측정 `after`: 스캐너 16 KB 2,433→54 ms. M16.3 다시 측정·누적값 판단 — **완료**: 재측정에서 스캐너 약 52 ms로 재현, 시나리오 15 차이는 오차. ②는 미룸(06 문서 M16 행). M16.4 문서·전체 검사 — **완료**.

## 5. 에이전트 작업 지시 프롬프트 템플릿 (복사·사용)

어떤 AI 코딩 에이전트든 이 저장소에서 다음 작업을 지시할 때 아래 프롬프트를 사용한다.

`docs/spec/`의 문서(00 설계서 v0.4, 01~04 상세 문서, 05 범용 확장 명세)와 루트 `AGENTS.md`를 기준으로 `marmot-lang (mmx)` 작업을 이어서 진행하라.

1. 작업 전에 `bun run check`로 현재 상태를 확인하고, 실패가 있으면 원인부터 보고하라.

2. 새 기능은 반드시 실패하는 테스트를 먼저 작성하고(`tests/m<번호>/`), 필요하면 참조 픽스처(`fixtures/scenario<번호>_*`)를 추가하라.

3. Zero-API / Zero-MCP 원칙과 `AGENTS.md`의 하드 제약(특히 중첩 제어흐름 금지, 결정론적 생성, `decimal` 부동소수점 변환 금지)을 절대 위반하지 마라.

4. 언어 표면(문서 종류·연산자·CLI 명령)을 바꾸면 `docs/spec/`과 `docs/*-reference.md`도 함께 고쳐라. `tests/agent-env/spec-sync.test.ts`가 불일치를 잡는다.

5. 단계마다 `bun run check`가 종료 코드 0임을 확인한 뒤 결과를 요약 보고하라. 기준 출력 테스트(`tests/golden/`)가 깨지면 출력이 바뀐 것이다 — 의도한 변경이 아니면 되돌리고, 의도한 변경이면 이유를 남기고 `bun run golden:update`로 갱신하라.

<details>
<summary>최초 개발 착수용 프롬프트 (M0부터 시작할 때, 기록 보존용)</summary>

`docs/spec/`의 문서를 기준으로 `marmot-lang (mmx)` 프로젝트를 개발하라.

1. 먼저 문서 04의 1장(Hard Constraints)과 2장(Execution Loop)을 반영해 루트에 `AGENTS.md`를 생성하고, Milestone 0(저장소 부트스트랩)부터 Milestone 3(시나리오 1, 3 대상 verify/build/test 통과)까지 순차적으로 실행하라.
2. Zero-API / Zero-MCP 원칙을 절대 위반하지 마라. LLM API SDK나 MCP 서버를 일절 추가하지 마라.
3. 각 마일스톤 종료 시 반드시 `bun run check`를 실행해 exit 0임을 확인한 뒤 다음 마일스톤으로 넘어가라.
4. Milestone 4(A2 vs C 1단계 벤치마크 하네스 및 리포트 생성)까지 완료하면 멈추고, Go/Pivot 판정을 위해 결과를 요약 보고하라.

</details>
