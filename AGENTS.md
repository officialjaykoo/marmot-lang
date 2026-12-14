# AGENTS.md — MarmotLang (`marmot`) 작업 규칙

MarmotLang은 **"AI가 짠 코드를 실행 전에 보장하는 언어"**다: TS처럼 쉽게 쓰고, Rust만큼 믿을 수 있고, Go 정도로 빠르다.

- **목표 (소유자 결정 2026-12-14):** (1) AI 에이전트가 코드를 쓰는 언어, (2) AI 소프트웨어를 만드는 데 쓰는 언어. 부딪치면 (1)이 이긴다. 자리는 "TypeScript를 위한 Mojo"(네이티브·검증·AI용; Bun·Deno 복제 아님 — 이벤트 루프·`Promise`·npm 없음). 자세히는 08 맨 위.

- **현재 상태 (2026-12-13):** 1단계 진행 중. 흐름은 하나다: **TS 문법(`.marmot.ts`, oxc로 읽음) → Rust 컴파일러(`marmot`, 검증기) → 네이티브 실행 파일(Cranelift + 런타임 `crates/marmot-rt`, Perceus 참조 카운트)**. `marmot check`·`fix`·`ir`·`build`·`run`·`test`가 여러 파일(import)·사용자 제네릭·표준 라이브러리·정규식·능력 `Fs`·`Rand`·`Clock`·`Net`·`Db`·`Log`·`Ffi`·`Workers`, 상속 없는 `class`, 공유 없는 워커를 다룬다. `marmot lsp`(표준 입출력 언어 서버)와 VS Code 확장(`editors/vscode`, 로컬 .vsix)이 있다. TS 출력(TS 뒷단)과 옛 TS 구현은 소유자 결정(2026-12-13)으로 지웠고(태그 `legacy-ts`), TS 때문에 두었던 제약을 풀었다: `int`는 64비트에 저장하되 값은 TS 수가 정확히 담는 것만(사용자 지시 2026-12-13), 문자열 `.length`는 TS와 같은 UTF-16 길이. HTTP 서버 진입점 `handle`·`http.match`는 `tiny_http`로 네이티브(첫 실제 프로그램 `apps/todo-api`). 묶음 2a(2026-12-15)로 TS 문법·타입을 열었다: `number`(JS 수)·`null`/`undefined`·`?.`·`??`·`interface`·`enum`·튜플·구조 분해 등 — 받는 TS 문법은 Node와 같은 결과, 다르게 돌 것은 고치기가 달린 오류(표 `docs/ts-syntax.md`, Node 대조 시험 `tests/diff/`). 남은 일은 `docs/HANDOFF.md`와 `docs/spec/08-redesign.md` 8장에 있다.
- **기준 문서:** `docs/spec/08-redesign.md` (설계, 결정 Q1~Q18과 소유자 결정). 언어 규칙 한 장 요약은 `docs/marmot-rules.md`. 옛 설계(JSON IR + TS 트랜스파일러, v0.4) 문서는 `docs/archive/`에 기록으로만 둔다.

## 0. Agent-Neutral Principle (도구 중립)

- 이 파일이 모든 AI 코딩 도구와 사람이 따르는 **유일한 규칙 원천**이다. 규칙은 여기에만 쓴다.
- `CLAUDE.md`는 이 파일을 가져오는 한 줄(`@AGENTS.md`)만 둔다. 다른 도구는 이 파일을 직접 읽는다. 도구별 안내 파일을 새로 만들지 않는다.
- 특정 AI 제품 이름을 규칙·명세 본문에 쓰지 않는다.
- 완료는 에이전트의 보고가 아니라 도구가 판정한다: 아래 검증 명령 하나 (하드 제약 8).

## 1. Hard Constraints (하드 제약 — 어기지 말 것)

1. **Zero-API / Zero-MCP:** LLM API 클라이언트(`@google/genai`, `openai`, `@anthropic-ai/sdk` 등), API 키 입력, HTTP 에이전트 데몬, MCP 서버(`@modelcontextprotocol/sdk`)를 설치하거나 구현하지 않는다. `marmot`는 100% 오프라인 도구다.
2. **개발 스택:**
   - 컴파일러(`marmot`)는 **Rust**(cargo 작업 공간 `crates/`)로 만든다. TS 파서는 **oxc**를 쓰고 파서를 직접 만들지 않는다 (08 Q1).
   - 출력은 **네이티브 실행 파일 하나**다(Windows gnu·Linux·macOS, README "지원 대상"; CI가 5개 대상에서 검증 명령을 돌림): Cranelift가 만든 목적 파일을 C 링커로 런타임 정적 라이브러리(`crates/marmot-rt`)와 묶는다. TS 출력·Bun·Node는 쓰지 않는다(Node·npm은 VS Code 확장 `editors/vscode`를 만들 때만).
   - 런타임은 Rust 표준 라이브러리 위에 얇게 만든다. 자료구조·알고리즘을 직접 만들지 않고 표준이나 검증된 크레이트를 쓴다: 정규식 `regress`(ECMAScript, Rust `regex`·`fancy-regex` 금지), HTTP 클라이언트 `ureq`+`rustls`(OpenSSL 금지), DB `rusqlite`(bundled), JSON `serde_json`. HTTP 서버 `tiny_http`(동기, 요청 스레드 여럿; 요청 하나의 DB 일은 트랜잭션 하나), UUID `uuid`.
3. **No Type Safety Bypass (타입 우회 금지):** marmot 언어에는 `any`·`unknown`·타입 단언(`as`)·`@ts-ignore`가 없고, 검증기는 이것을 거부한다(E100·E114). 검증기를 통과한 프로그램이 런타임에서 타입이 어긋나면 **컴파일러 버그**다. 런타임·컴파일러의 Rust 코드에서 `unsafe`는 값 표현(포인터 ↔ `Rc`) 경계에만 쓴다.
4. **범위 제한 (No Scope Creep):**
   - **언어 표면은 TS 문법의 부분집합이다.** 새 키워드·기호를 만들지 않는다. TS처럼 보이는데 다르게 실행되는 것은 금지(거부는 허용). 다른 점은 다른 이름으로 드러낸다. **검증기가 판단할 수 있는 것만** 추가한다 (08 3.1절).
   - **뒷단:** 네이티브(**Cranelift**) 하나. 동작 기준은 TS 출력을 지우기 직전에 저장한 golden 파일(`tests/native/`)과 ECMAScript 명세(TS 내장 함수와 같은 이름이면 같은 동작)다. LLVM은 Cranelift로 목표 속도가 안 나올 때만 검토한다. **자체 바이트코드 VM이나 IR 해석기는 만들지 않는다.**
   - **메모리:** Perceus 참조 카운트(08 5장). Rust식 소유권·빌림 검사와 GC는 넣지 않는다.
   - **부작용:** 능력 매개변수(`db: Db`, `fs: Fs` 등)로만. 전역 I/O(`fetch`, `process`, `Date.now`, `Math.random`)는 없다 (08 3.3.6절).
   - **1단계에 넣지 않는 것:** 서로 부르는 재귀(상호 재귀), 공유 가변 값(`mut`), `async`, 스레드 간 공유 메모리, `custom/` 탈출구, npm 패키지 `import` (08 Q3·Q4·Q10·Q11).
   - **소유자 결정 (2026-12-13) — 넣는 것:** C 함수 부르기(`declare function` + 능력 `ffi: Ffi`), git 기반 패키지 관리(`marmot.json`·`marmot.lock`), 상속 없는 `class`, 공유 없는 메시지 주고받기(Web Worker식 `postMessage`, 값은 복사), 그다음 VS Code 지원. 그 뒤 소유자 결정으로 **줄어드는 자기 재귀**를 넣었다: 모든 자기 호출에서 인자 하나가 줄어듦을 검사기가 보이거나 작성자가 본문 첫 문장 `decreases(식);`으로 적는다(Dafny식, 증명 없음; E405). 상속·`async`/`await`·공유 메모리는 넣지 않는다 (08 8장 *기능 확장*). 사용자 지시(2026-12-13)로 **지역 변수의 값 바꾸기**(`push`·`sort`·`p.f = v`·`m.set` …)를 넣었다: 바뀌는 것은 그 변수 하나(Swift식 값 의미)이고, 같은 값을 다른 이름도 붙잡아 TS와 결과가 달라질 수 있으면 검사기가 거부한다(E217). 숫자가 TS와 조용히 다르면 안 된다: `int`는 TS 수가 정확히 담는 값만(08 8장 *TS와 다르게 도는 마찰 줄이기*).
   - **소유자 결정 (2026-12-14) — `while`과 경고:** `while`·`do...while`·`while (true)`(`break`/`continue`)를 TS와 똑같이 돌린다. 작성자가 무언가를 보여야 하는 규칙(끝남)은 **경고**이고 `--strict`에서만 오류다: 검사기가 줄어드는 값을 찾거나 작성자가 반복문 본문 첫 문장 `decreases(식);`으로 적으면 "끝남"(LSP hover에 표시), 못 보이면 경고 E400. `break`·`return`이 있는 `while (true)`와 일부러 끝없는 `while (true)`(서버)는 경고 없이 받는다. 줄어드는 인자를 못 보인 재귀(E405)도 경고이고, 모든 경로가 자기를 다시 불러 끝날 수 없는 재귀만 기본으로 오류다. 경고는 `check`·`build`를 실패시키지 않는다 (08 8장 *반복문 `while`과 경고*).
   - 분산 SAGA 보상 트랜잭션을 만들지 않는다. 셀프 호스팅은 보류다 (08 Q13).
5. **Deterministic Code Generation (결정론):** 같은 입력은 바이트 단위로 같은 출력을 낸다(목적 파일, Marmot IR JSON 덤프, 진단). 생성물에 시각·난수·OS별 경로 구분자(`\`)를 넣지 않는다. 컴파일러가 정하는 모든 정렬은 유니코드 코드 포인트 순서다. 같은 입력으로 두 번 빌드하면 `git diff`가 0바이트여야 한다.
6. **Financial / Precision Arithmetic:** `decimal` 값을 부동소수점(`float`)으로 바꾸지 않는다.
7. **이름과 라이선스:** 저장소 `marmot-lang`, CLI `marmot`, 소스 확장자 **`.marmot.ts`**, 내부 표현 이름 `Marmot IR`(JSON 덤프 확장자 `.marmot.json`), MIT 라이선스. 새 언어의 오류 코드는 `MARMOT-E100`부터(부분집합 E1xx, 타입 E2xx, 부작용 E3xx, 종료 E4xx). 옛 JSON IR의 `MMX-E001`~`E015`는 그 번호(E001~E015)를 다시 쓰지 않는다 (08 Q15). 이름은 소유자 결정(2026-12-14)으로 `mmx`에서 `marmot`으로 바꿨다: 크레이트 `marmot`·`marmot-cli`·`marmot-rt`, `marmot.json`·`marmot.lock`, 환경 변수 `MARMOT_*`, 런타임 기호 `marmot_*`. **진단·CLI 출력·런타임 메시지는 영어**(AI 에이전트가 읽음): 짧고 구체적으로, 고정 코드·소스 범위를 갖고, 되는 곳은 기계가 적용할 수 있는 고치기(`edit`)를 준다. 에이전트가 읽는 문서(`docs/marmot-rules.md`, `docs/reference/`)도 영어다.
8. **No Unverified Completion Reports (검증 없는 완료 보고 금지):** 작업은 아래 검증 명령이 종료 코드 `0`으로 끝난 실제 출력이 있어야 완료다.
   - 검증 명령 = `cargo fmt --check && cargo clippy --all-targets -q -- -D warnings && cargo build -q && cargo test -q` (서식, lint, 런타임 라이브러리까지 빌드, 테스트 — golden 비교 `crates/marmot-cli/tests/golden.rs` 포함). 완료 판정 명령은 이것 하나다.
   - 네이티브 출력이 golden과 다르거나 남은 힙 값이 있거나(`MARMOT_LEAK_CHECK=1`) 검사 모드(`MARMOT_RC_CHECK=1`)가 메모리 오류로 멈추면 **컴파일러 버그**다.
9. **단계 관문:** 다음 단계는 앞 단계의 성공 기준을 넘었을 때만 시작하고, 중단 기준에 걸리면 멈추고 보고한다 (08 8장). 1단계 예산은 실작업 4주다.

## 2. Standard Execution Loop (작업 순서)

모든 작업에서 다음 5단계를 반복한다.

1. **명세 확인:** `docs/spec/08-redesign.md`의 해당 절을 읽고 바꿀 파일을 먼저 정한다. 언어 규칙(문법·검증 규칙·표준 함수·오류 코드)이 바뀌면 08 문서와 한 장 규칙 요약(`docs/marmot-rules.md`, 1단계에서 만듦)을 **같은 작업에서** 고친다. 한 장 요약에 없는 규칙은 검증기에도 넣지 않는다.
2. **실패하는 테스트 먼저:** 구현보다 테스트를 먼저 쓴다 (`cargo test`; 프로그램 단위 동작은 `tests/native/<이름>/`의 golden).
3. **최소 구현:** 명세가 정한 것만 구현한다. 쓰지 않는 추상화·도구를 만들지 않는다.
4. **검증 (단일 명령, 모든 도구·사람 공통):**
   ```bash
   cargo fmt --check && cargo clippy --all-targets -q -- -D warnings && cargo build -q && cargo test -q
   ```
5. **고치고 다시 검증:** 오류 원인을 고쳐 종료 코드 0이 될 때까지 반복한 뒤, 작업 단위로 커밋한다.
