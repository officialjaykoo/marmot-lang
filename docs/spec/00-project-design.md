# MarmotLang (mmx) 프로젝트 방향성 및 상세 설계 명세서 v0.4

- **프로젝트 / 저장소명:** `marmot-lang` (문서 표기: **MarmotLang**)
- **CLI 명령어 / 파일 확장자:** `mmx` / `.mmx.json` (향후 독자 포맷 확장 시 `.mmx`)
- **중간 표현(IR) 명칭:** `MMX-IR`
- **문서 상태:** 단일 기준 설계 명세서(SSOT) v0.4 — v0.3(백엔드·ETL 특화)에 범용 언어 확장(M11)을 반영한 개정판
- **작성일:** 2026-12-06 (KST) / **개정일:** 2026-12-11 (KST, v0.4)
- **라이선스:** MIT License
- **타겟 도메인:** 범용 애플리케이션 개발 — 백엔드 API·데이터 파이프라인(ETL, 최초 검증 영역) + CLI 도구·재사용 함수 라이브러리·파일 처리 도구·단독 실행 파일(v0.4 확장)
- **1차 타겟 스택:** TypeScript (`Bun` + `Hono` + `Drizzle ORM` + `Zod` + `Biome`)
- **AI 연동 원칙:** **Zero-API / Zero-MCP** (독립형 로컬 CLI·파일·표준입출력 기반 워크플로우)

## 1. 프로젝트 정의 및 진화 요약 (v0.1 → v0.4)

### 1.1 프로젝트 정의

**MarmotLang(`mmx`)**은 인공지능이 소프트웨어의 구조, 데이터 모델, 제약조건, 실행 흐름을 최소한의 오류와 수정 루프로 표현할 수 있도록 설계하는 **범용 선언형 언어**다. 언어의 본체는 의미 중간 표현(`MMX-IR`)이고, 결정론적 TypeScript 트랜스파일러가 이를 실행 가능한 코드로 바꾼다.

- **v0.3까지:** 백엔드 HTTP API(`endpoint`)와 배치 데이터 파이프라인(`job`) 전용 언어로 출발해 4자 비교 벤치마크로 효과를 검증했다.
- **v0.4부터:** 같은 원칙(선언형·정적 검증·결정론적 생성)을 유지한 채 재사용 함수(`fn`), 명령줄 프로그램(`command`), 파일 입출력, 표준 라이브러리, 라이브러리 내보내기, 단독 실행 파일 컴파일을 추가해 **일반 소프트웨어 개발 언어**로 확장한다. 상세는 [05. 범용 언어 확장 명세](05-general-purpose-extension.md) 참조.
- **장기 목표 — 셀프 호스팅 (2026-12-11 확정):** `mmx` 컴파일러의 핵심 로직(읽기·검증·코드 생성)을 MarmotLang 자체로 작성하고, 그 컴파일러가 자기 자신을 다시 컴파일해 같은 결과를 내는 것까지 간다. 출력 대상(TypeScript + Bun)은 바꾸지 않는다. 상세 계획과 결정 D1~D7은 [06. 셀프 호스팅 계획서](06-self-hosting.md) 참조.

### 1.2 버전별 진화 요약

| 구분 | v0.1 (초기 비전) | v0.2 (1차 현실화) | v0.3 (최종 확정 명세) | v0.4 (범용 확장) |
| --- | --- | --- | --- | --- |
| **프로젝트 성격** | 신규 범용 언어 + LLVM 컴파일러 + 자체 런타임 | 백엔드/ETL 특화 JSON DSL + 트랜스파일러 | **독립 의미 모델(**`MMX-IR`**) + 결정론적 TS 트랜스파일러 + 오프라인 CLI(**`mmx`**)** | **범용 선언형 언어**: 같은 IR·검증기·트랜스파일러로 API·배치·CLI·라이브러리·단독 실행 파일 생성 |
| **IR과 JSON 관계** | 독자 텍스트 문법 | JSON Schema 기반 표현 (IR과 혼용) | **계층 분리:** `MMX-IR`(의미 모델) vs JSON/Schema(직렬화·검증 레이어) | v0.3과 동일 (하위 호환 확장, `schema_version: "0.1"` 유지) |
| **제어흐름 범위** | 범용 알고리즘 자동 결정 | DAG 기반 파이프라인 | **거시적 오케스트레이션만 그래프화**, 미세 분기/연산은 제한된 TS 표현식 및 격리 블록 위임 | 평탄한 단계 목록 유지. 반복·집계는 유한 선언형 `map`/`reduce`, 중간값은 `let`, 조건은 단계별 `when` |
| **국소 수정 방식** | 미정 | RFC 6902 JSON Patch 의존 | **멀티 파일 모듈화 + Node ID 의존성 영향 분석 + 엔드포인트 단위 재생성** | v0.3과 동일 (`fn` 파일도 `uses`로 연결해 영향 분석 대상에 포함, `fn` 간 순환 호출은 `MMX-E013`으로 차단) |
| **AI 연동 구조** | Gemini 중심 내장 에이전트 | 모델 독립 어댑터 (API 호출 전제) | **Zero-API / Zero-MCP:** LLM API·MCP 완전 배제, 로컬 파일·표준입출력(stdout) 기반 독립 도구 | v0.3과 동일 (특정 AI 도구 비종속) |
| **벤치마크 기준** | Python/Go/Rust 대비 비교 | 생(Raw) 코드 대비 30% 절감 목표 | **4-Way 검증(고수준 TS 프레임워크 대조군 A2 필수 포함)** 및 기준선 선측정 후 Go/Pivot 판정 | 백엔드 영역은 4-Way 결과 유지, 범용 영역은 시나리오 6 4-Way (Step 0 기준선 측정 완료, AI 시행 대기) |

## 2. 핵심 설계 원칙 (6대 원칙)

- **1. 의미 모델과 직렬화의 분리 (Semantic IR ≠ JSON)**
`MMX-IR`은 타입·데이터 모델·부작용·트랜잭션·에러 경로를 정의하는 독립적인 의미 체계다. JSON은 현재 버전의 직렬화 수단이며, JSON Schema는 구조적 유효성을 검사하는 규격일 뿐이다. 업무 규칙과 실행 정확성은 반드시 정적 의미 검증기(L3)와 자동 테스트(L5)가 보장한다.
- **2. 거시적 오케스트레이션과 미세 로직의 경계 (80/20 Boundary)**
JSON으로 `if`/`for`/`try-catch` 중첩 제어흐름을 표현하는 안티패턴(Step Functions류 복잡성 폭발 및 재귀 스키마 제약)을 금지한다. `MMX-IR`은 평탄한 단계 목록으로 라우팅, 입력 검증, DB 스키마·트랜잭션 경계, 병렬 팬아웃, 재시도·타임아웃 정책과 함수·명령 단위의 처리 흐름을 선언한다. 미세 조건/변환은 **제한된 TypeScript 단일 표현식**으로 쓴다. **여러 단계가 필요한 로직(컴파일러 수준 로직 포함)도 IR 안에서 표현한다:** 반복 본문을 별도 `fn` 문서로 분리해 참조하는 유한 반복과, 트리를 번호로 가리키는 노드 표 방식을 쓴다 (2026-12-11 개정, [06 문서](06-self-hosting.md) 결정 D1·D2). `custom/` **격리 Escape Hatch**는 입출력 없는 순수 보조 함수로 한정한다. 중첩 제어흐름 금지는 그대로 유지한다.
- **3. Zero-API / Zero-MCP 로컬 우선주의 (Standalone Offline Toolchain)**
`mmx` 바이너리 내부에 어떠한 LLM API 키, SDK 호출, 네트워크 데몬, MCP 서버도 포함하지 않는다. `mmx`는 순수 오프라인 결정론적 컴파일러·검증기다. 사용자는 웹 채팅(Gemini, ChatGPT, Claude 등)에 복사·붙여넣기하거나 로컬 에디터에서 파일을 편집하는 등 원하는 어떤 AI 작업 방식과도 프로토콜 종속 없이 즉시 결합할 수 있다.
- **4. 구조적 격리를 통한 실용적 안전성 (No Heavy Static Purity Analyzer)**
호스트 언어(TypeScript) 내부 코드를 정적 분석하여 순수성을 증명하는 과설계를 배제한다. 대신 Escape Hatch 함수에 DB·HTTP·FS 컨텍스트 핸들 자체를 주입하지 않고, `import` 화이트리스트와 타입 우회(`any`, `as`, `@ts-ignore`) 차단 린트 규칙으로 안전 경계를 강제한다.
- **5. 재현 가능한 결정론적 빌드 (Reproducible Builds)**
동일한 `MMX-IR`과 락파일(`mmx.lock.json`)은 항상 100% 동일한 TypeScript 코드를 생성한다. 트랜스파일러 버전, 스키마 버전, 코드 생성 템플릿 버전, 타겟 런타임 및 라이브러리 버전을 락파일에 고정한다. **정렬 규칙 (2026-12-12, [06 문서](06-self-hosting.md) S0.2):** 컴파일러가 출력 순서를 정하는 모든 정렬은 유니코드 코드 포인트 순서(= UTF-8 바이트 순서, `src/ir/ordering.ts`의 `compareCodePoints`)를 쓰며, 실행 환경의 언어 설정에 따라 순서가 바뀌는 비교(`localeCompare`)는 쓰지 않는다. 컴파일 경로에서는 현재 시각·난수를 쓰지 않는다.
- **6. 가독성과 소유권의 물리적 분리 (Transparent & Auditable Output)**
생성된 TypeScript 코드는 난독화하지 않으며, 인간 개발자가 표준 도구(`Bun`, VS Code 디버거)로 직접 읽고 감사할 수 있어야 한다. 자동 생성 영역(`generated/`)과 수동/AI 편집 영역(`custom/`)을 폴더 단위로 물리 분리하고, 모든 생성 블록에 `MMX-IR` 노드 ID 소스 맵 주석을 부여한다.

## 3. 시스템 아키텍처 (Zero-API / Zero-MCP 5계층)

[L1] AI / 인간 작성 (웹 채팅·에디터 → .mmx.json 파일) → [L2] MMX-IR 멀티 파일 모듈 → [L3] mmx verify (정적 의미 검증·영향 분석) → [L4] mmx build (결정론적 TS 트랜스파일) → [L5] mmx test (Bun/Drizzle/Zod 실행 및 소스 맵 역추적)

### L1. 외부 AI 및 인간 작성 계층 (도구 비종속)

- `mmx`는 AI 호출을 직접 수행하지 않는다.
- `mmx prompt --scope <module>` 명령어가 필요한 최소 JSON Schema와 대상 모듈의 IR 컨텍스트만 추려 표준출력(stdout) 또는 파일로 생성한다.
- 사용자는 이 컨텍스트를 원하는 AI(웹 채팅 등)에 전달해 `.mmx.json`을 생성·수정하고 로컬 파일에 반영한다.

### L2. MMX-IR (멀티 파일 모듈형 의미 모델)

- 프로젝트 전체를 거대한 단일 파일에 넣지 않고 도메인·엔드포인트 단위로 분리한다.
- 루트 필드 `"schema_version": "0.1"`을 모든 `.mmx.json` 파일에 필수 포함한다.
- **핵심 구성 요소:**
  - **Models & DB Schema:** 엔티티 정의, DB 테이블·인덱스·제약조건(DDL 생성 원천), 내장 도메인 타입(`Decimal`, `UUID`, `Timestamp`, `Enum`), 표준 도메인 에러 코드.
  - **Capabilities & Env:** DB 커넥션, 외부 HTTP 클라이언트, 큐 등 외부 부작용 선언. 모든 시크릿·접속 정보는 평문 금지, `env("KEY")` 참조 문법 강제.
  - **Endpoints & Jobs:** 입력/출력 스키마, 인증·권한(RBAC), 거시적 오케스트레이션(단일 RDB 트랜잭션 `tx: true`, 멱등성 키, 동시성 제한 병렬 실행, 재시도·타임아웃·DLQ 정책), 제한된 TypeScript 단일 표현식.
  - **Contracts & Test Specs:** 사전/사후 조건, 불변식, 통합 테스트 시나리오 명세.
  - **Escape Hatch Bindings:** `custom/` 폴더 내 순수 TypeScript 함수의 입출력 타입 시그니처 바인딩.
  - **Functions (v0.4):** HTTP·CLI와 무관하게 여러 곳에서 호출하는 강타입 재사용 함수(`kind: "fn"`).
  - **Commands (v0.4):** 인자·플래그·종료 코드·표준출력을 가진 명령줄 프로그램(`kind: "command"`).
  - **Sandboxed File I/O (v0.4):** 선언된 루트 폴더 밖으로 나갈 수 없는 파일 읽기·쓰기·목록 조회(`type: "fs"` capability).

### L3. 정적 의미 검증기 및 영향 분석기 (mmx verify)

- JSON Schema 구조 검사를 통과한 뒤, 프로그램의 의미적 정합성을 결정론적으로 검사한다.
- **검증 항목:** 모델-쿼리 간 타입 불일치, 선언되지 않은 Capability 접근, 누락된 도메인 에러 매핑, 순환 `$ref` 참조, 평문 시크릿 포함 여부, 미선언 `env()` 변수, 트랜잭션 내 부적절한 외부 HTTP 호출 경고.
- **의존성 영향 분석(Impact Analysis):** 특정 모델이나 노드 ID가 변경되면 이를 참조하는 모든 엔드포인트/잡 목록을 산출하고 재검증한다.
- **진단 출력:** 오류 시 AI가 즉시 수정할 수 있도록 초압축 구조화 진단(`{file, node_id, error_code, expected, actual, fix_scope}`)을 터미널 표준출력으로 반환한다.

### L4. 결정론적 트랜스파일러 (mmx build)

- 검증을 통과한 `MMX-IR`을 엔드포인트·모듈 단위로 결정론적 TypeScript 코드(`generated/`)로 변환한다.
- **자동 생성 산출물:**
  - Drizzle ORM 스키마 및 SQL 마이그레이션 파일
  - Zod 런타임 경계 검증기 (HTTP 요청, 환경변수, 외부 API 응답 100% 자동 생성)
  - Hono 라우터, RBAC 미들웨어, 표준 에러 핸들러, OpenAPI 스펙
  - 트랜잭션(`db.transaction`) 및 Row Lock(`FOR UPDATE`), 병렬 동시성 제한, 재시도/타임아웃 래퍼
  - 각 생성 코드 블록 상단의 `// @mmx-node: <file>#<node_id>` 소스 맵 주석
- 변환 직후 `tsc --noEmit`과 `Biome` 린트 검사를 자동 실행한다.

### L5. 테스트 러너 및 역추적 계층 (mmx test)

- `Contracts & Test Specs`에서 생성된 자동 통합 테스트를 `Bun` 테스트 러너로 실행한다.
- **테스트 DB 격리 전략:**
  - **초기 PoC 및 단순 CRUD:** In-memory SQLite (`bun:sqlite`)로 초고속 피드백
  - **동시성·Row Lock·실전 검증:** Docker / Testcontainers 기반 PostgreSQL 필수 적용
- `tsc`, `Biome`, 또는 테스트 실행 중 발생한 오류는 소스 맵(`@mmx-node`)을 통해 원본 `MMX-IR` 파일과 `node_id`로 역매핑하여 구조화 진단 형태로 출력한다.

## 4. MMX-IR 및 타겟 스택 상세 규격

### 4.1 확정 기술 스택 및 4대 TypeScript 가드레일

| 계층 | 확정 기술 | 선정 이유 |
| --- | --- | --- |
| **런타임·테스트·번들러** | **Bun** | TypeScript 네이티브 실행 및 초고속 테스트 루프 |
| **HTTP 프레임워크** | **Hono** | 경량·표준 Web API 기반·선언적 미들웨어 조합 용이 |
| **DB ORM / 쿼리 빌더** | **Drizzle ORM** | SQL 직관성, 명시적 트랜잭션 및 Row Lock(`FOR UPDATE`) 제어 우수 |
| **런타임 스키마 검증** | **Zod** | LLM 사전학습 정확도 최상위, TS 타입 자동 추론 연동 |
| **린터·포매터** | **Biome** | ESLint+Prettier 대비 압도적 속도, Escape Hatch 규칙 강제 |

**TypeScript 안전성 4대 강제 가드레일:**

- **1. 극단적 엄격 컴파일:** `strict: true`, `noUncheckedIndexedAccess: true`, `exactOptionalPropertyTypes: true`, `noImplicitReturns: true` 강제.
- **2. 런타임 경계 100% 검증:** 외부 입력(HTTP/Webhook/CSV), 환경변수(`env()`), 외부 API 응답에 Zod 파서를 자동 삽입.
- **3. 타입 우회 원천 차단:** `custom/` Escape Hatch 내부에서 `any`, `as` 타입 단언, `@ts-ignore`, `@ts-expect-error` 및 비허용 I/O `import` 사용 시 `Biome` 단계에서 즉시 빌드 실패.
- **4. 금융·정밀 연산 내장 타입:** `Decimal` 타입은 부동소수점(`number`) 사용을 금지하고 정수 최소단위(`bigint`) 또는 정밀 Decimal 라이브러리로 일관 매핑.

### 4.2 프로젝트 디렉토리 구조 및 코드 소유권

| 경로 | 소유권 | 편집 정책 | Git 커밋 | 역할 |
| --- | --- | --- | --- | --- |
| `marmot.config.json` | 사람 | 직접 편집 | 커밋 | 프로젝트 전역 설정, 타겟 스택 옵션 |
| `mmx.lock.json` | `mmx` | 직접 편집 금지 (`mmx build`가 갱신) | 커밋 | 스키마·트랜스파일러·템플릿 버전 고정 (재현 빌드) |
| `ir/models/*.mmx.json` | AI·사람 | 직접 편집 | 커밋 | 데이터 모델, DB 스키마(DDL), 도메인 에러, capability·환경변수 선언 |
| `ir/endpoints/*.mmx.json` | AI·사람 | 직접 편집 | 커밋 | HTTP API 엔드포인트 및 거시적 오케스트레이션 선언 |
| `ir/jobs/*.mmx.json` | AI·사람 | 직접 편집 | 커밋 | ETL 배치, 비동기 워커, 재시도/DLQ 선언 |
| `ir/fns/*.mmx.json` (v0.4) | AI·사람 | 직접 편집 | 커밋 | 재사용 함수 모듈 |
| `ir/commands/*.mmx.json` (v0.4) | AI·사람 | 직접 편집 | 커밋 | 명령줄 프로그램 선언 |
| `generated/**` | `mmx` | 직접 편집 금지 (재생성 시 덮어씀) | 커밋 권장 | 결정론적 생성 TS 코드 (감사·디버깅·기존 프로젝트 공존용, 라이브러리 진입점 `generated/index.ts` 포함) |
| `custom/**` | AI·사람 | 직접 편집 (I/O 금지 린트 적용) | 커밋 | 순수 함수 Escape Hatch 및 특수 도메인 로직 |

### 4.3 mmx CLI 명령어 명세 (Zero-API / Zero-MCP)

| 명령어 | 동작 | 주요 출력 |
| --- | --- | --- |
| `mmx init` | 디렉토리 구조, `marmot.config.json`, `mmx.lock.json`, 엄격 `tsconfig`/Biome 설정 생성 | 초기화 완료 로그 |
| `mmx prompt [--scope <target>]` | AI에게 붙여넣을 최소 JSON Schema + 대상 모듈 IR + 의존 모델 시그니처 번들 생성 | 복사 가능한 텍스트(stdout/파일) |
| `mmx verify [--changed]` | 구조·의미 검증, 보안(`env`) 검사, 의존성 영향 분석 수행 | 통과 여부 또는 구조화 진단 JSON/텍스트 |
| `mmx build [--scope <target>]` | 검증 통과 IR을 `generated/`로 트랜스파일 + `tsc` + `Biome` 검사 실행 | 빌드 결과 및 소스 맵 역추적 오류 |
| `mmx test [--pg]` | 생성된 계약·통합 테스트 실행 (`--pg` 시 Testcontainers PostgreSQL 기동) | 테스트 리포트 및 실패 노드 ID 매핑 |
| `mmx dev` | 빌드 후 생성된 HTTP 앱과 `/openapi.json`을 로컬에서 실행 | 로컬 서버 |
| `mmx run <job_id>` | 선언된 배치 잡을 명령줄에서 실행 | 처리 건수·SHA-256 요약 JSON |
| `mmx exec <command_id>` (v0.4) | 선언된 `command`를 빌드 후 실행 | 표준출력 및 종료 코드 |
| `mmx compile` (v0.4) | 생성된 CLI 또는 서버를 단일 실행 파일로 컴파일 (`bun build --compile`) | 단독 실행 파일 |

## 5. 선행 검증 벤치마크 (4-Way Go / No-Go 실험)

트랜스파일러 본 개발에 착수하기 전, **2주간의 선행 비교 실험**으로 `MarmotLang`의 실효성을 먼저 검증한다.

> **v0.4 주석:** 이 벤치마크는 최초 검증 영역(백엔드 API·ETL)에 대한 것이다. 범용 확장 기능은 시나리오 6(범용 도구)으로 4자 비교를 시작했다. Step 0 기준선에서는 C가 작성 분량·속도 이점이 없었고(03 문서 2장), 범용 영역의 Go/Pivot 판정은 실제 AI 시행 지표(M1·M2)가 나온 뒤에 한다.

### 5.1 벤치마크 시나리오 (실무형 5종 × 각 3단계 연속 기능 변경)

- **1. 계좌 이체 API:** 잔액 검증 + PostgreSQL 트랜잭션 + Row Lock(`FOR UPDATE`) + 멱등성 키 + 동시성 충돌 테스트
- **2. 결제 Webhook 수신기:** 서명 검증 + 비동기 재시도(Exponential Backoff) + Dead-Letter Queue 분리
- **3. 다중 외부 API 병렬 집계:** Fan-out/Fan-in + 동시성 제한 + 부분 실패 Fallback + 타임아웃
- **4. 대용량 CSV/JSON ETL 배치:** 스트리밍 스키마 검증 + 정상/오류 행 분리 + 배치 업서트
- **5. 주문 CRUD API:** 역할 기반 권한(RBAC) + 커서 페이징 + 복합 필터링

### 5.2 4개 비교군 (동일 AI 모델, 동일 요구사항, 동일 통합 테스트 스위트)

| 비교군 | 구현 방식 | 검증 목적 |
| --- | --- | --- |
| **A1. Raw TypeScript** | 표준/Express 수준으로 AI가 직접 구현 | 최하위 기준선(Baseline) |
| **A2. Opinionated Framework** | **Bun + Hono + Drizzle + Zod + 고정 컨벤션**으로 AI가 직접 구현 | **핵심 현실 경쟁자 (반드시 넘어야 할 대조군)** |
| **B. Naive JSON Spec** | 일반 JSON 명세 생성 → 단순 코드 변환 | 단순 JSON 직렬화 효과 분리 측정 |
| **C. MarmotLang (**`MMX-IR`**)** | `MMX-IR` 생성 → `mmx verify` → 결정론적 트랜스파일 | 핵심 가설(의미 추상화 + 정적 검증) 검증 |

### 5.3 측정 지표 (기준선 선측정 원칙)

임의의 목표 수치를 선제 가정하지 않고, 4개 비교군의 기준선을 측정한다.

- **Pass@1 테스트 통과율:** 컴파일뿐 아니라 통합 테스트 스위트 1차 통과율
- **오류 수정 반복 횟수 및 인간 개입 횟수:** 요구사항 완성까지 필요한 AI 왕복 횟수 및 수동 개입 빈도
- **연속 변경 시 회귀 오류율 및 변경 영향 범위(Diff/Blast Radius):** 3단계 기능 추가·변경 시 기존 테스트 파괴율 및 재작성 범위
- **스키마 복잡도 대비 의미 정확도(Semantic Accuracy) 곡선:** IR 스키마 크기가 커질 때 AI 추론 품질 저하 여부
- **총 입출력 토큰 및 작업 완료 시간(End-to-End Latency):** 프롬프트·스키마 입력 비용 포함 (Prompt Caching 유무 병기)

### 5.4 Go / Pivot 의사결정 기준

- **Go (트랜스파일러 본격 개발):** `C(MMX-IR)`가 **A2(고수준 TS 프레임워크)** **대비** Pass@1 통과율, 수정 반복 횟수, 또는 연속 변경 회귀율에서 통계적으로 명확한 우위를 입증할 것.
- **Pivot (내부 DSL/프레임워크 전환):** `C`가 `A1`만 이기고 `A2`**와 동등하거나 열위**일 경우, 외부 JSON IR 및 트랜스파일러 개발을 즉시 중단하고 **"AI 생성에 최적화된 TypeScript 내부 DSL 및 프로젝트 템플릿(`marmot-kit`)"**으로 피벗한다.

## 6. 단계별 개발 로드맵

### Phase 1. MMX-IR 스키마 v0.1 정의 및 수동 검증 (2주)

- Models(DDL 포함), `Endpoints`, `Jobs`, `Env`, `Escape Hatch`용 최소 JSON Schema v0.1 작성.
- 5.1절의 5개 시나리오 중 핵심 2종(계좌 이체 API, 다중 API 병렬 집계)을 수작업 `.mmx.json`으로 작성하여 표현력과 간결성 점검.

### Phase 2. 4-Way 선행 벤치마크 실행 및 Go/Pivot 판정 (2~3주)

- 트랜스파일러 구현 전, 최소 프로토타입 검증 스크립트만으로 A1 / A2 / B / C 비교 실험 수행.
- 스키마 크기에 따른 AI 추론 품질 저하 및 A2 대비 우위 여부 판정. (미달 시 즉시 스키마 재설계 또는 피벗)

### Phase 3. mmx CLI, 정적 검증기 및 트랜스파일러 MVP 구현 (5~7주)

- 오프라인 `mmx` CLI (`init`, `prompt`, `verify`, `build`, `test`) 구현.
- L3 정적 의미 검증기(타입·Capability·에러 경로·시크릿·의존성 영향 분석) 구현.
- L4 결정론적 트랜스파일러(`Bun + Hono + Drizzle + Zod + Biome` 출력 및 `@mmx-node` 소스 맵 생성) 구현.
- `mmx.lock.json` 기반 재현 가능 빌드 및 테스트 러너(SQLite/PostgreSQL) 연동.

### Phase 4. 실전 파일럿 및 v0.1 공개 준비 (3~4주)

- 실제 운용 가능한 소규모 백엔드 API 및 ETL 배치 프로젝트 2종을 `marmot-lang`으로 구축·운영.
- 최종 벤치마크 리포트 작성, MIT 라이선스 저장소 정리 및 문서화 완료.

### 실제 진행 기록 (2026-12-11 기준)

| 단계 | 상태 | 내용 |
| --- | --- | --- |
| Phase 1~4 (마일스톤 M0~M5) | 완료 | 스키마·검증기·트랜스파일러·CLI, 시나리오 1~5, 4-Way 벤치마크 리포트 |
| 확장 Phase 5~9 (M6~M10) | 완료 | AI 작성 흐름·OpenAPI·`mmx dev`, bigint·CSV·`mmx run`, 중첩 JSON·CAS 갱신, 바이너리 응답·CORS, 릴리스 서명·semver (시나리오 6~10) |
| `fn` 참조 반복·`select` (M12, 셀프 호스팅 S1) | 완료 (2026-12-12) | `map`/`reduce`의 `fn` 본문, `reduce.stop_when`, `select` 연산 (시나리오 12 JSON 토큰화기) |
| 이름 있는 타입·`json_any` (M13, 셀프 호스팅 S1) | 완료 (2026-12-12) | `type` 문서 종류(레코드·태그 합 타입), `ref`·`json_any` 타입, `json.tryParse`·`kind`·`get`·`has`·`flatten` (시나리오 13 검증 전 JSON 문서 검사기) |
| 문자열·정규식·사전·집합 (M14, 셀프 호스팅 S1) | 완료 (2026-12-12) | `str`·`arr` 추가 함수, `re`·`map`·`set` 네임스페이스, `map` 타입, 새 정렬은 모두 코드 포인트 순서 (시나리오 14 텍스트 템플릿 생성기) |
| 범용 확장 (M11, v0.4) | 완료 | `fn`·`command`·`fs` capability·`let`/`map`/`reduce`/`call`/`db_delete`/`fs_*`·표준 라이브러리·`mmx exec`/`mmx compile` (시나리오 11) |
| `mmx prompt` 범용화 | 완료 | `fn`·`command` 전용 축약 스키마, 호출 가능한 `fn` 목록, 종류별 마지막 단계 규칙 |
| `command` 실패 처리 규칙 | 완료 | 크래시 대신 종료 코드 1(도메인 에러·잘못된 입력 데이터·작업 폴더 밖 경로)·2(잘못된 인자) + 표준에러 JSON |
| 범용 영역 4자 비교 (시나리오 6) | Step 0 기준선 완료 | 4개 비교군 8/8 통과. C는 작성 분량·속도 이점 없음 → AI 시행(M1·M2)으로 판정 필요 |
| 셀프 호스팅 계획 | 계획 확정 (2026-12-11), S0 완료 (2026-12-12), S1 진행 중 | [06 문서](06-self-hosting.md): 부트스트랩 단계 S0~S5, 결정 D1~D7 확정. 전환 뒤 지금의 TS 컴파일러(`src/`)는 동결해 부트스트랩 씨앗으로 보존 (D5) |
| 다음 후보 | 미정 | 시나리오 6 실제 AI 시행 기록(Step 0~3), 셀프 호스팅 S0 (준비) |

## 7. 범용의 범위와 한계 (v0.4)

"범용"은 **일반 소프트웨어를 이 언어로 만들 수 있다**는 뜻이지, 어떤 알고리즘이든 직접 표현하는 튜링 완전 언어가 된다는 뜻이 아니다. AI가 실수 없이 다루게 하려는 설계 원칙(2장)이 우선한다.

**만들 수 있는 것**

- HTTP API 서버 (`endpoint`) 및 배치·ETL 작업 (`job`)
- 명령줄 도구 (`command`) — 인자·플래그·종료 코드·표준출력, `mmx compile`로 단독 실행 파일 생성
- 재사용 함수 라이브러리 (`fn`) — 다른 TypeScript/Bun 프로젝트가 `generated/index.ts`에서 직접 가져다 씀
- 파일 기반 도구 — 문서·코드 생성기, 파일 변환기 (선언된 루트 폴더 안에서만 읽기·쓰기)

**의도적으로 남겨 둔 한계**

- **중첩 제어흐름 없음:** `if`/`for` 블록을 중첩하지 않는다. 조건은 단계별 `when`, 반복은 유한한 `map`/`reduce`, 중간값은 `let`으로 표현한다. 반복 본문에 여러 단계가 필요하면 그 본문을 별도 `fn` 문서로 분리해 **참조**한다 — 이것은 다른 문서에 대한 참조이지 중첩 노드가 아니다 ([06 문서](06-self-hosting.md) 결정 D1·D2, M12에서 도입: `map`/`reduce`의 `fn` 본문, `reduce.stop_when`, `select`). 이 틀에 맞지 않는 로직은 `custom/`의 순수 TypeScript 함수로 위임한다.
- **재귀 없음:** `fn`끼리의 순환 호출(반복 본문으로 참조하는 경우 포함)은 검증기가 차단한다(`MMX-E013`). 트리 같은 재귀 구조는 번호로 서로 가리키는 노드 표로, 깊이 탐색은 명시적 스택·작업 목록으로 표현한다 ([06 문서](06-self-hosting.md) 2장 G1·G2).
- **실행 기반 고정:** 출력은 항상 TypeScript + Bun이다. 자체 런타임·가상머신·네이티브 컴파일러를 만들지 않는다. 셀프 호스팅 뒤에도 마찬가지다 ([06 문서](06-self-hosting.md) 3장).
- **입출력은 선언으로만:** 파일·DB·HTTP 접근은 IR에 선언된 capability를 통해서만 가능하며, `custom/` 코드는 여전히 입출력이 금지된다. 외부 프로그램 실행 capability는 없다 — `mmx` 자신이 `tsc`·`biome`·`bun test` 등을 실행하는 일은 얇은 TypeScript 구동부가 맡는다 ([06 문서](06-self-hosting.md) 결정 D3).

## 8. 명시적 비목표 (Explicit Non-Goals)

범위 팽창과 과설계를 차단하기 위해 다음 항목은 영구 또는 명시적으로 제외한다 (v0.4에서도 유지).

- **LLM API 연동 및 MCP 서버 내장:** `mmx` 내부에 API 호출, 키 관리, MCP 프로토콜 서버를 일절 넣지 않는다.
- **자체 LLVM/MLIR 백엔드 및 독자 런타임 개발:** 실행·최적화·생태계는 `Bun`/TypeScript에 전적으로 위임한다.
- **호스트 언어 정적 순수성 분석기:** Escape Hatch 내부 AST 데이터흐름 분석 대신 컨텍스트 미주입 + 린트 화이트리스트로 격리한다.
- **분산 SAGA 보상 트랜잭션 및 중첩 JSON 제어흐름:** 단일 RDB 트랜잭션과 멱등성 키까지만 IR에서 지원한다.
- **AST 미세 증분 코드 패치 엔진:** 멀티 파일 모듈화와 엔드포인트 단위 재생성으로 국소 수정을 해결한다.
- **초기 단계 LLM 파인튜닝(SFT/RL):** 기존 상용/오픈소스 모델의 기본 능력만으로 즉시 작동해야 한다.
- **프론트엔드 UI, 실시간 게임 엔진, 시스템/임베디드 개발 및 레거시 코드 역변환.** (게임·도구의 서버 쪽 로직과 명령줄 도구는 v0.4 범위에 포함)
- **JSON 외 텍스트 표면 문법:** 사람이 읽기 위한 별도 텍스트 문법은 셀프 호스팅 계획에서도 도입하지 않는다. 셀프 호스팅 파일럿(S1)에서 작성 분량을 측정한 뒤 다시 판단한다 ([06 문서](06-self-hosting.md) 결정 D4).
