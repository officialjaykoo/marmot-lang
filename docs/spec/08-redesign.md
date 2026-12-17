# [MarmotLang] 08. 새 설계 계획 — TS 문법을 빌리고, 검증으로 차별화한다

> **상태:** **설계 확정 (2026-12-12), 1단계 구현 중 (2026-12-13).** 구현 기록과 설계에서 달라진 점은 8장 1단계 끝의 "구현 기록"에 있다. 9장의 Q1~Q18을 모두 확정했다. 이 문서가 MarmotLang의 **기준 설계**이고, 00~06(지금은 `docs/archive/spec/`)은 이전 설계 기록이다(다르면 이 문서가 우선). 확정에 따라 `AGENTS.md`·`README.md`·00~06 문서를 고친 내역은 10장에 있다.
>
> **소유자 결정 (owner decision 2026-12-13) — TS 뒷단 제거:** 흐름은 이제 하나다: **TS 문법(`.marmot.ts`, oxc) → Rust 컴파일러(검증) → 네이티브 실행 파일(Cranelift + 런타임 `marmot-rt`)**. TS 출력(1·2단계의 "오라클"), Bun, 옛 TS 구현(`src/`)을 지웠다(태그 `legacy-ts`). 지우기 직전의 출력을 golden 파일(`tests/native/`)로 저장해 동작 기준으로 삼는다. 이에 따라 TS와 결과를 맞추려고 두었던 제약을 풀었다: `int`는 진짜 64비트(Q6; 뒤에 사용자 지시 2026-12-13로 "값은 TS 수가 정확히 담는 것만"으로 좁힘 — 8장 *TS와 다르게 도는 마찰 줄이기*), 문자열 `.length` 허용(Q7). HTTP 서버 진입점 `handle`·`http.match`는 네이티브 HTTP 서버(`tiny_http` 후보)가 생길 때까지 뺀다(`MARMOT-E216`). 아래 본문에서 "TS 뒷단·오라클·Bun"을 말하는 곳은 그때의 계획 기록이며, 이 결정이 우선한다. 자세한 기록은 8장 *TS 뒷단 제거*.
>
> **소유자 결정 (2026-12-14) — 목표와 자리:** MarmotLang의 목표는 둘이다. (1) **AI 에이전트가 코드를 쓰는 언어**, (2) **AI 소프트웨어를 만드는 데 쓰는 언어**. 둘이 부딪치면 (1)이 이긴다. 자리는 **"TypeScript를 위한 Mojo"**다: 네이티브로 돌고, 실행 전에 검증하고, AI를 위해 만든다. Bun·Deno를 따라 만드는 것이 아니다 — 이벤트 루프·`Promise`·npm은 없다(TS 문법만 빌리고, 실행 모델은 동기 네이티브 실행 파일).
>
> **소유자 결정 (2026-12-14, 2026-12-15 반영) — 이름 `mmx` → `marmot`, 영어 진단:** `mmx`는 Intel MMX(SIMD 명령어)와 겹쳐서 모든 이름을 `marmot`으로 바꿨다: CLI `marmot`, 크레이트 `marmot`·`marmot-cli`·`marmot-rt`, `marmot.json`·`marmot.lock`, 환경 변수 `MARMOT_*`, 런타임 기호 `marmot_*`, VS Code 확장(언어 id `marmot`, 파일 `*.marmot.ts`). 오류 코드는 `MARMOT-E100`~`MARMOT-E405`(번호 그대로; 맨 `E100`은 pycodestyle·flake8 코드와 겹쳐서 앞에 이름을 붙임). 진단은 AI 에이전트가 읽으므로 **영어**로, tsc처럼 짧고 구체적으로 쓰고 고치는 법을 함께 준다. 모든 진단은 고정 코드·소스 범위(`--format json`의 `line`·`column`·`end_line`·`end_column`)를 갖고, 되는 곳은 기계가 적용할 수 있는 고치기(`edit`, `applicability`: `machine-applicable` 또는 `changes-ts-behavior`; rustc `--error-format=json`·rustfix를 본뜸)를 갖는다. 문서 언어: 에이전트가 읽는 `docs/marmot-rules.md`와 `docs/reference/`는 영어, 소유자가 읽는 `AGENTS.md`·이 문서·`docs/HANDOFF.md`·`README.md`·`docs/builtins.md`는 한국어 그대로. 이 문서의 옛 기록 안의 `mmx` 이름도 `marmot`으로 바꿔 적었다(옛 JSON IR 오류 코드 `MMX-E001`~`E015`와 지운 옛 파일 이름은 기록이라 그대로; `docs/archive/`는 손대지 않음).
>
> **소유자 결정 (2026-12-14, 2026-12-15 반영) — `while`과 경고:** 목표 (1)을 위해 AI가 늘 쓰는 `while`·`do...while`·`while (true)`(`break`/`continue`)를 TS와 똑같이 돌린다. 작성자가 무언가를 보여야 하는 규칙은 **경고**이고, 오류는 `--strict`에서만이다. 반복문 끝남(E400)과 줄어드는 인자를 못 보인 재귀(E405)가 경고다. 다만 모든 경로가 자기를 다시 불러 끝날 수 없는 재귀는 기본으로 오류다. 8장 *반복문 `while`과 경고*.
>
> **사용자 지시 (2026-12-15) — 묶음 2a, TS 문법·타입 열기:** "marmot이 받는 TS 문법은 TS/Node와 같은 결과를 낸다. 다르게 돌 것은 고치기(`marmot fix` 또는 한 줄 바꾸기)가 달린 컴파일 오류다. 같은 문법에 다른 결과는 절대 없다." 이에 따라 `null`·`undefined`·`?.`·`??`·`number`(JS 수)·`interface`·튜플·`enum`·`as`(넓히기만)·비트 연산·구조 분해·문자열+수·참거짓 조건·안쪽 함수(바깥 변수를 붙잡지 않을 때)를 열었다. 표는 `docs/ts-syntax.md`, 기록은 8장 *TS 문법·타입 열기*.
>
> **번호:** 07은 06 문서(5.2절 R9)와 04 문서(4장 현재 상태)가 "VM 설계 문서"로 예약해 둔 번호라서 이 문서는 08을 쓴다. 3단계 Cranelift 네이티브 출력이 그 자리를 대신하므로 VM 설계 문서(07)는 쓰지 않는다(Q14 확정). 07 번호는 비워 둔다.
>
> **읽는 법:** 바뀌는 점은 "**기존 → 새**"로 적는다. "기존"은 v0.4 명세(00~06)와 지금 코드(`src/`)를 말한다.

---

## 0. 요약

1. AI 작성 벤치마크에서 marmot(JSON IR)은 첫 시도 통과 **2/7**, TypeScript는 **7/7**이었다. 실패 원인은 대부분 언어의 "검증"이 아니라 **낯선 문법·문서에 없는 규칙·생성된 TS를 가리키는 오류**였다 (1장).
2. 그래서 **문법은 TypeScript의 부분집합을 그대로 빌리고**, 차별점은 **실행 전 검증**(빠짐없는 분기, null·예외 없음, 부작용 확인, 종료 보장)에 둔다 (3장).
3. 컴파일러는 **Rust**로 새로 만든다: 기존 TS 파서(oxc, Q1) → 작은 내부 IR(Marmot IR) → 검증 → 뒷단(처음엔 TS, 최종은 Cranelift 네이티브) (4장).
4. 메모리는 **Perceus 참조 카운트**로 관리한다. 값은 등 뒤에서 바뀌지 않는다(지역 변수를 바꿔도 그 변수만 바뀌고 같은 값을 붙잡은 다른 곳은 그대로) — 그래서 순환이 생기지 않는다 (5장).
5. 단계는 3개이고 단계마다 **중단 기준**이 있다. 1단계의 목표는 "TS만큼 쓰기 쉽다"를 벤치마크로 다시 확인하는 것이다 (8장).
6. **솔직히:** 프로젝트를 접었던 이유("쓸 곳이 없다")는 문법을 바꿔도 풀리지 않는다. 그건 2단계(쓸 곳 하나에 붙여 보기)에서만 답할 수 있다 (1.4절, 7장).

### 0.1 한눈에 보는 기존 → 새

| 항목 | 기존 (v0.4) | 새 방향 |
|------|-------------|---------|
| 소스 | JSON 문서 `.marmot.json` (단계 목록 + 문자열 속 식) | TS 문법의 부분집합 (확장자 `.marmot.ts`, Q2) |
| Marmot IR | 사람·AI가 직접 쓰는 소스 = IR | 컴파일러 **내부 표현**. 사람은 안 씀. 디버깅용 JSON 덤프만 남김 |
| 제어흐름 | 평탄한 단계 목록, 중첩 `if`/`for` 금지, 재귀 금지 (하드 제약 4, 결정 D1·D2) | `if`·`switch`·`for` 중첩 허용. 재귀·`while`은 검사기가 줄어드는 값을 찾거나 `decreases(식);`으로 적으면 "끝남", 못 보이면 경고(`--strict`에선 오류), 서로 부르는 재귀는 금지 (Q4) |
| 오류 처리 | `guard`가 도메인 오류를 던짐 | `Result` 값으로 돌려줌. `throw` 없음 |
| 컴파일러 | TypeScript + Bun (`src/`, 14,082줄) | Rust (cargo 작업 공간) |
| 출력 | TS 고정 (Bun + Hono + Drizzle + Zod) | Cranelift 네이티브 실행 파일 하나 (처음 계획은 1·2단계 TS 오라클 → 3단계 네이티브; 소유자 결정 2026-12-13으로 TS 출력 제거) |
| 진단 | `MMX-E001`~`E015`, 일부 오류는 생성 TS의 tsc·Biome가 냄 | 모든 오류를 검증기가 소스 위치로 냄 + 고치는 법. 생성 TS 오류는 컴파일러 버그로 취급 |
| 부작용 | 모델의 `capabilities` 선언 + 단계 연산(`db_*`, `fs_*`, `http_call`) | 함수가 받는 **능력 매개변수**(`db: Db`)로 시그니처에 드러남, 검증기가 확인 |
| 탈출구 | `custom/*.ts` (순수 TS 함수) | 1단계엔 없음 (Q11) |
| 장기 목표 | 셀프 호스팅 (06 문서) | 보류. 목표는 "AI가 쓴 코드를 실행 전에 보장" |
| 텍스트 문법 | 비목표 (00 문서 8장, 결정 D4) | 핵심 |

---

## 1. 배경

### 1.1 벤치마크 결과

출처: `benchmarks/results/ai_authoring_report.md` — `benchmarks/`는 소유자 결정(2026-12-13)으로 지웠고 태그 `legacy-ts`에 남아 있다 (2026-12-12, 과제 7개, 같은 AI 모델·같은 지시·같은 판정 테스트).

| | marmot (JSON IR) | TypeScript |
|---|---|---|
| 첫 시도 통과 | **2/7** | **7/7** |
| 최종 통과 (수정 최대 3번) | 6/7 | 7/7 |
| 최종 소스 분량 (토큰) | 7,314 | 4,655 → marmot이 **1.57배** |
| 작성 전에 읽은 자료 | 약 7,400토큰 | 약 2,200토큰 |

03 문서 5.2절 기준으로는 **PIVOT 조건**에 해당한다.

### 1.2 원인과 새 설계에서 없어지는 방식

보고서 4장의 오류를 원인별로 묶으면 세 갈래다. 셋 다 "검증이 약해서"가 아니다.

| 원인 | 실제로 일어난 일 (보고서 4장) | 새 설계에서 |
|------|-------------------------------|-------------|
| **낯선 문법** | 분기는 `select` 단계, 반복 본문은 별도 `fn` 문서, 작은 객체 하나 만들려고 문서를 하나 더 씀 → 분량 1.57배. 예비 측정에선 스키마 오류 16개·4개 | AI가 이미 아는 TS 문법. `if`, `switch`, 객체 리터럴, 화살표 함수를 그대로 씀 |
| **문서에 없는 규칙** | `re.test(패턴, 문자열)` 인자 순서가 문서에 없음 → 실행 후 실패 테스트 14개, 과제 1개 최종 실패. 단계 id 2자 이상 규칙 | 규칙은 **한 장 요약에 전부** 적고(8장 1단계), 요약에 없는 규칙은 만들지 않는다. 정규식은 TS의 정규식 리터럴 `/\d+/.test(s)`라 인자 순서를 틀릴 수 없음 |
| **생성된 TS를 가리키는 오류** | `arr.first`·`map.get`·`[i]`가 `undefined`일 수 있는데 검사기는 통과, 생성 코드의 tsc가 거부(6개). 문자열 `+`가 생성 코드 Biome에 걸림(2개). 피드백이 `generated/fns/top_words.ts`를 가리켜 AI가 원인을 추측 | 값이 없을 수 있는 접근은 **검증기가** `Option`으로 잡는다. 사용자에게는 소스 위치의 오류만 보인다. 생성 TS가 tsc에 걸리면 그건 **컴파일러 버그**다 (4.4절) |

### 1.3 결론

> 신생 언어가 AI용이 되려면 **문법은 빌리고, 차별점은 검증에 둔다.**

AI는 TS를 대량으로 학습했다. 새 문법은 그 자체로 비용이다(자료 3.4배, 분량 1.57배). 반면 "실행 전에 무엇을 보장하느냐"는 문법과 상관없이 언어가 더할 수 있는 가치다.

### 1.4 솔직하게: 이 재설계로 풀리지 않는 것

- 프로젝트를 접었던 이유는 **"쓸 곳이 없다"**였다 (J의 판단, 저장소 문서에는 기록되지 않았음). 문법을 TS로 바꾸면 **쓰기 쉬워질 뿐**, 쓸 곳이 생기지는 않는다.
- 1단계가 성공해도 증명되는 것은 "TS보다 나쁘지 않다"까지다. "TS + 엄격한 린트 + 테스트보다 낫다"는 2단계에서 실제 쓸 곳에 붙여 봐야 안다.
- 3장의 검증 항목 하나하나는 TS 생태계에도 비슷한 것이 있다(`never`를 쓴 빠짐없는 `switch`, ESLint 규칙, Effect-TS). marmot의 가치는 이것들을 **설정 없이 언어 규칙으로 강제하고, 한 명령으로, AI가 바로 고칠 수 있는 오류로** 준다는 데 있다. 이 차이가 실제로 버그를 줄이는지는 아직 근거가 없다.
- 2단계에서 근거가 안 나오면, 기존 00 문서 5.4절의 피벗안("TS 내부 DSL·템플릿 킷 `marmot-kit`")처럼 **검증 규칙만 TS 린트 묶음으로 남기고 언어는 멈추는 것**이 정직한 결말이다 (8장).

---

## 2. 한 줄 정의

> **"AI가 짠 코드를 실행 전에 보장하는 언어: TS처럼 쉽게 쓰고, Rust만큼 믿을 수 있고, Go 정도로 빠르다."**

- **TS처럼 쉽게:** TS 문법의 부분집합. 처음 보는 AI도 한 장 요약만 읽고 쓴다.
- **Rust만큼 믿을 수 있게:** null·예외·빠뜨린 분기·숨은 부작용이 실행 전에 잡힌다. 단, Rust의 소유권·빌림 검사는 **가져오지 않는다**(메모리는 5장의 참조 카운트로 해결).
- **Go 정도로 빠르게:** 3단계 네이티브 출력의 목표. **속도로 Rust와 겨루지 않는다.**

**보장하는 것 (검증기가 확인):** 타입이 맞음, `null`/`undefined` 없음, 처리 안 한 오류 없음(`Result`), 빠진 `switch` 갈래 없음, 함수가 쓰는 부작용이 시그니처에 드러남, 끝남: `for`는 범위가 정해짐, 재귀·`while`은 줄어드는 값이 보일 때 끝남이 보장되고(Dafny식 `decreases`, 증명은 적지 않음), 못 보이면 경고(E400·E405) — `--strict`를 통과한 프로그램은 끝난다(일부러 끝없는 `while (true)` 서버 반복은 예외). 모든 경로가 자기를 다시 부르는 재귀는 언제나 오류.

**보장하지 않는 것 (실행 중에 멈출 수 있음):** 정수 넘침, 메모리 부족, 0으로 나누기(결과를 `Option`으로 주는 함수를 쓰지 않은 경우), 논리가 요구사항과 다른 것(이건 테스트 몫). 이 목록도 한 장 요약에 적는다.

---

## 3. 문법

### 3.1 원칙

1. **TS 문법의 부분집합이다.** 새 키워드·새 기호를 만들지 않는다. 그래서 기존 TS 파서를 그대로 쓸 수 있다.
2. **거부는 해도 되지만, 다르게 실행하는 것은 금지.** marmot이 받아들인 프로그램은 TS로 실행해도 결과가 같아야 한다. TS에선 되는 코드를 marmot이 오류로 거부하는 것은 괜찮다. TS처럼 보이는데 **다르게 동작**하는 것은 금지다. (예: `===`를 값 비교로 바꾸지 않는다 → 3.3.5절.) 1·2단계의 TS 출력이 "오라클"이 될 수 있었던 이유가 이 원칙이다. TS 출력을 지운 뒤(2026-12-13)에도 원칙은 그대로다: TS 내장 함수와 같은 이름이면 ECMAScript 명세와 같은 동작이고, 다른 동작은 다른 이름으로 드러낸다.
3. **다른 점은 문법에서 보이게.** TS와 의미가 갈리는 곳은 다른 이름을 쓴다. 예: TS의 `parseInt`(실패하면 `NaN`)는 없고, 대신 `toInt(s)`가 `Option<int>`를 돌려준다. 같은 이름에 다른 의미를 붙이지 않는다.
4. **검증기가 판단할 수 있는 것만 추가한다.** 다른 언어에서 기능을 빌려올 때 조건은 셋 다 맞아야 한다: ① TS 문법으로 표현된다 ② 검증기가 정적으로 확인할 수 있다 ③ "실행 전 보장"이라는 핵심에 도움이 된다. 하나라도 안 맞으면 넣지 않는다.

### 3.2 파서: oxc와 swc 비교

둘 다 Rust로 된 TS 파서다. 직접 파서를 만들지 않는다.

| | oxc (`oxc_parser` 등) | swc (`swc_ecma_parser` 등) |
|---|---|---|
| 라이선스 | MIT (marmot과 같음) | Apache-2.0 (MIT 프로젝트에서 쓸 수 있으나 고지 의무) |
| 속도 | 더 빠르다고 알려짐 (아레나 할당 AST) | 빠름, 오래 검증됨 |
| 이름·범위 분석 | `oxc_semantic`이 변수 범위·심볼 표를 줌 → 검증기가 바로 씀 | 별도 구현 필요 |
| 오류 위치·문구 | 소스 위치가 붙은 진단 구조가 갖춰져 있음 | 있음 |
| 성숙도 | 비교적 새로움, 0.x 버전이라 API가 자주 바뀜 | 큰 프로젝트들이 오래 써 옴, 역시 자주 바뀜 |
| 다루기 | AST가 아레나 수명(`'a`)에 묶여 Rust 코드가 조금 번거로움 | AST를 소유 값으로 다뤄 쉬움 |

**결정: oxc (Q1).** 라이선스가 같고, 범위·심볼 분석을 공짜로 얻으며, 속도(4.4절의 "몇 초 안에")에 유리하다. 아레나 수명 문제는 파싱 직후 곧바로 Marmot IR로 옮기고 AST를 버리면 작아진다. 버전은 `Cargo.lock`으로 고정하고 올릴 때만 맞춘다.

### 3.3 빌려오는 것

각 항목은 3.1절 원칙 4의 세 조건을 통과한 것만 적었다.

#### 3.3.1 Result·Option (Rust)

`std`에 판별 유니온으로 정의한다. 생성 TS에도 같은 모양으로 나가므로 TS 의미와 어긋나지 않는다.

```ts
// std (모든 파일에 자동으로 보임)
type Option<T> = { kind: "some"; value: T } | { kind: "none" };
type Result<T, E> = { kind: "ok"; value: T } | { kind: "err"; error: E };
// some(v), none(), ok(v), err(e) 도우미 함수
```

```ts
type PortError = "NOT_A_NUMBER" | "OUT_OF_RANGE";

function parsePort(text: string): Result<int, PortError> {
  const n = toInt(text);                    // Option<int>
  if (n.kind === "none") return err("NOT_A_NUMBER");
  if (n.value < 1 || n.value > 65535) return err("OUT_OF_RANGE");
  return ok(n.value);
}
```

- `Result`를 돌려주는 함수를 부르고 결과를 버리면 오류다.
- Rust의 `?` 같은 줄임 문법은 TS에 없으므로 넣지 않는다. 오류 전달은 `if (r.kind === "err") return r;`로 쓴다 (원칙 1).

#### 3.3.2 빠짐없는 match (Rust) → `switch` + 판별 유니온

TS에는 `match`가 없으므로 `switch`를 쓴다. 검증기가 모든 갈래를 처리했는지 확인한다.

```ts
type Event =
  | { kind: "pay" }
  | { kind: "ship"; carrier: string }
  | { kind: "cancel"; reason: string };

function next(state: State, e: Event): Result<State, "INVALID_TRANSITION"> {
  switch (e.kind) {
    case "pay":
      return state === "PENDING" ? ok("PAID") : err("INVALID_TRANSITION");
    case "ship":
      return state === "PAID" ? ok("SHIPPED") : err("INVALID_TRANSITION");
    // "cancel"을 빠뜨리면 → 오류: switch가 'cancel'을 처리하지 않습니다
  }
}
```

- `case` 아래로 흘러 내려가기(fallthrough) 금지. 각 `case`는 `return`이나 `break`로 끝난다.
- 닫힌 유니온에는 `default`를 쓰지 않는다(새 갈래를 추가했을 때 놓치지 않도록).

#### 3.3.3 기본 불변 (Rust) — 지금은 "값은 등 뒤에서 바뀌지 않음"

값(레코드·배열·사전)은 만들어진 뒤 바뀌지 않는다. 지역 변수는 `let`이면 **다시 묶을 수** 있다. (사용자 지시 2026-12-13로 바뀜: 지역 변수는 TS처럼 `push`·`p.f = v`로 바꿀 수 있고 바뀌는 것은 그 변수 하나다 — Swift식 값 의미, 8장 *TS와 다르게 도는 마찰 줄이기*. 값 자체는 여전히 공유되는 동안 바뀌지 않는다.)

```ts
function f(a: int[], note: Note) {
  a.push(3);                     // 오류: 매개변수는 바꿀 수 없습니다 → const b = [...a]; b.push(3);
  note.title = "새 제목";         // 오류 → const updated = { ...note, title: "새 제목" };
}

let total = 0;
for (const item of items) {
  total = total + item.qty;      // 허용: 지역 변수를 다시 묶는 것
}
```

- TS에서 `[...a, 3]`은 복사지만, marmot은 `a`를 다른 곳에서 안 쓰면 **제자리에서 고친다**(5장 Perceus). 쓰는 사람은 복사처럼 쓰고, 비용은 컴파일러가 없앤다.
- 생성 TS에는 `readonly` 타입을 붙여 TS 쪽에서도 같은 규칙이 지켜지게 한다.
- `mut`(여러 곳에서 공유하는 바꿀 수 있는 값)는 1단계에 넣지 않는다 (Q3, 5.3절).

#### 3.3.4 null 안전 (Kotlin) → `null`·`undefined` 대신 `Option`

없는 값을 돌려줄 수 있는 연산은 모두 `Option`을 돌려준다. 벤치마크에서 생성 TS의 tsc가 잡던 오류 6개가 여기서 **검증기 오류**가 된다.

```ts
const first = words[0];               // Option<string>
const count = counts.get(word);       // Option<int>
const n = first.kind === "some" ? str.charCount(first.value) : 0;   // 문자열 .length는 Q7 참고
```

#### 3.3.5 sealed·값 비교 (Kotlin)

- **sealed** → TS의 판별 유니온 타입이 이미 닫힌 집합이다. 상속이 없으므로 밖에서 갈래를 추가할 수 없다.
- **값 기반 비교:** Kotlin의 `data class ==`처럼 값으로 비교하되, **`===`의 뜻을 바꾸지 않는다**(원칙 2). TS에서 레코드끼리 `===`는 참조 비교라서 marmot이 이것을 값 비교로 실행하면 "TS처럼 보이는데 다르게 동작"이 된다. 그래서:

```ts
if (p1 === p2) { }        // 오류: 레코드·배열에 ===를 쓸 수 없습니다 (TS에선 참조 비교)
                          //       값이 같은지 보려면 equals(p1, p2)
if (equals(p1, p2)) { }   // 허용: 값 비교
if (p1.id === p2.id) { }  // 허용: 기본값(문자열·수·불리언)끼리
```

#### 3.3.6 시그니처의 부작용 표시 (Koka·Effect-TS)

부작용은 **능력(capability) 매개변수**로 시그니처에 드러난다. `Db`, `DbRead`, `Fs`, `Net`, `Clock`, `Rand` 같은 능력 값을 받지 않은 함수는 그 일을 **할 방법이 없다**. 전역 `fetch`·`process`·`Date.now()`·`Math.random()`은 없다.

```ts
// 시그니처가 곧 부작용 목록: uses db(쓰기), clock
export function createNote(db: Db, clock: Clock, input: NewNote): Result<Note, NoteError> {
  const now = clock.now();
  return db.insert(notes, { ...input, created_at: now, version: 1 });
}

// 능력을 하나도 받지 않음 → 순수 함수. 안에서 DB·파일·네트워크를 쓸 수 없다
function slugify(title: string): string { ... }
```

`marmot check --effects`는 함수별 부작용을 보여 준다:

```
createNote   uses db.write, clock
listNotes    uses db.read
slugify      (순수)
```

검증기 규칙:
- 능력 값은 레코드·배열·모듈 전역에 담을 수 없고 돌려줄 수도 없다 → 함수가 몰래 능력을 들고 다니지 못한다. 그래서 시그니처만 보면 부작용이 다 보인다.
- 백엔드 규칙 예: `GET` 처리 함수가 `Db`(쓰기)를 받으면 오류(`DbRead`면 충분). 트랜잭션 안에서 `Net` 호출 금지(기존 `MMX-E009`의 생각을 이어받음).

**2026-12-15 묶음 3에서 바뀜:** 효과는 이제 컴파일러가 추론한다(8장 *효과 추론과 패키지 권한*). 능력 매개변수는 그대로 할 수 있는 권한이고, 화살표 함수는 능력을 붙잡을 수 있으며, 함수가 실제로 하는 일은 `marmot check --effects`가 보여 준다. 패키지별 권한(`marmot.json`)이 그것을 묶는다.

**왜 `uses db, net, fs` 키워드가 아닌가:** 새 키워드는 TS 파서가 읽지 못한다(원칙 1). `/** @uses db */` 같은 주석은 빠뜨려도 문법상 아무 문제가 없어 약하다. 능력 매개변수는 TS 문법 그대로이고, 빠뜨리면 **그 일을 아예 할 수 없으므로** 검증이 단단하다. Koka의 효과 타입처럼 "시그니처에 부작용이 보인다"는 목표는 같다. (Q9 확정.)

#### 3.3.7 고치는 법까지 알려주는 오류 (Elm·Gleam)

모든 진단은 **소스 위치 + TS 습관 + 여기서 쓰는 법 + 고친 코드**를 담는다. TS를 아는 AI가 가장 많이 하는 실수가 "TS에선 되는 것"이기 때문이다.

```
오류[MARMOT-E104]: 이 언어에는 null이 없습니다
  --> src/notes.marmot.ts:12:30
   |
12 |   const found = byId.get(id) ?? null;
   |                                 ^^^^
   = TS에선: 값이 없으면 null을 씁니다.
   = 여기선: 없을 수 있는 값은 Option<T>입니다. byId.get(id)는 이미 Option<Note>를 돌려줍니다.
   = 고치기: const found = byId.get(id);
```

`--format json`이면 같은 내용을 기계가 읽는 모양으로 낸다. 기존 02 문서 2.3절의 형식(`code`, `severity`, `file`, `expected`, `actual`, `fix_scope`)을 잇고, `node_id` 대신 `line`·`column`, 새로 `ts_habit`·`hint`·`fix`를 더한다.

#### 3.3.8 한 명령, 실행 파일 하나 (Go)

`marmot` 실행 파일 하나가 다 한다: `marmot check`(검증만, 빠름) · `marmot test` · `marmot build` · `marmot run` · `marmot fmt`(나중). 설정 파일 없이 동작한다. 동시성(Go의 고루틴 같은 것)은 **나중**이다 (Q10).

### 3.4 빼는 것

| 뺄 것 | TS에선 | 여기선 (오류의 "고치기"에 나오는 것) |
|-------|--------|--------------------------------------|
| `any`, `unknown`으로 숨기기 | 타입 검사를 끔 | 정확한 타입. 검증 전 JSON은 `Json` 타입 + `json.get(v, "a.b")` → `Option` |
| `null`, `undefined`, `?.`, `??` | 값 없음 표현 | `Option<T>` (3.3.4) |
| `throw`, `try`/`catch` | 예외 | `Result<T, E>` (3.3.1) |
| `class`, `this`, `new` | 객체 | `type` 레코드 + 함수 |
| 상속 `extends` | 계층 | 판별 유니온 |
| 매크로·데코레이터 `@x` | 코드 생성 | 없음 |
| 복잡한 제네릭 (조건부·매핑 타입, `infer`, `keyof` 조합) | 타입 계산 | 단순 제네릭만 (Q5) |
| 암묵적 형변환 (`"a" + 1`, `==`, `if (str)`) | 자동 변환 | 템플릿 `` `a${n}` ``, `===`, 조건은 `boolean`만 |
| `parseInt`, `JSON.parse`, `Math.random`, `Date.now` 등 TS 전역 | 실패 시 `NaN`·예외, 숨은 부작용 | `toInt`→`Option`, `json.fromStr`→`Result`, `rand.int`·`clock.now`는 능력으로 |
| `async`/`await`, `Promise` | 비동기 | 1단계엔 없음. I/O는 동기처럼 쓴다 (Q10) |
| `number` 타입 | 정수·실수 구분 없음 | `int`·`float`·`decimal` 중 하나 (Q6) |
| npm 패키지 `import` | 외부 코드 | `std`와 프로젝트 안 파일만 |

### 3.5 파일과 모듈

- 소스 파일: `.marmot.ts` (Q2). 편집기가 TS로 알아보므로 문법 색칠·괄호 맞추기를 공짜로 얻는다.
- 모듈: TS의 `import { x } from "./notes.marmot.ts"` / `export` 그대로. 기존 M15의 폴더 이름 공간·`export: false`는 TS 모듈로 대체된다.
- 프로그램 진입점: CLI는 `export function main(args: Args, fs: Fs): Exit`, HTTP는 `export const routes = { "GET /notes/:id": getNote, ... }` 같은 약속(1단계에서 벤치마크 어댑터와 함께 확정).

---

## 4. 컴파일러 구조

### 4.1 흐름

```
.marmot.ts 파일들
   │  파싱 (oxc)                         ── 문법 오류
   ▼
TS AST ──► 부분집합 검사 + 내리기(lowering) ── "TS에선 되지만 여기선" 오류
   │
   ▼
Marmot IR (작은 내부 표현, 노드마다 소스 위치)
   │  검증: 이름·타입 → Option/Result → switch 빠짐 → 불변 → 부작용(능력) → 종료
   ▼
검증된 Marmot IR ──► Cranelift → 목적 파일 ──(C 링커 + 런타임 libmarmot_rt.a)──► 네이티브 실행 파일
                    (LLVM은 필요해지면; TS 출력은 2026-12-13에 지움)
```

**기존 → 새:** 기존 계층 L1~L5(00 문서 3장) 중 L3 검증·L4 생성·L5 테스트의 역할은 그대로다. L2(사람이 쓰는 IR)가 "TS 부분집합 소스 + 내부 Marmot IR"로 나뉜다.

### 4.2 Marmot IR (작게 시작)

**기존 → 새:** Marmot IR은 지금까지 **사람·AI가 쓰는 JSON 소스**였다. 새 설계에서는 **컴파일러 안의 표현**이다. 이름은 이어 쓰고(하드 제약 7), `marmot ir --json`으로 JSON 덤프를 낼 수 있게 해 기준 출력(골든) 테스트에 쓴다.

1단계 범위 — 함수·변수·`if`·`switch`·반복·호출부터:

```rust
// 개념 스케치 (실제 이름은 구현 때 정함)
enum Item { Fn(FnDef), Type(TypeDef), Const(ConstDef) }
struct FnDef { name: Name, params: Vec<Param>, ret: Ty, body: Block, span: Span }
enum Stmt {
    Let { name: Name, rebindable: bool, ty: Ty, value: Expr },
    Assign { name: Name, value: Expr },          // let 변수 다시 묶기만
    If { cond: Expr, then: Block, els: Option<Block> },
    Switch { on: Expr, arms: Vec<Arm> },          // 판별 유니온 갈래
    For { var: Name, iter: Expr, body: Block },   // 유한한 것만: 배열·사전·range
    Return(Expr),
    Expr(Expr),
}
enum Expr { Lit, Var, Call, Field, Record, Array, Template, Binary, Unary, Lambda, Cond }
```

- **기존 → 새:** "평탄한 단계 목록·중첩 금지"(하드 제약 4, 결정 D1·D2)는 **없어진다**. 블록 중첩을 허용한다. 그 제약은 JSON으로 제어흐름을 쓸 때의 복잡성 때문이었는데, 이제 소스가 JSON이 아니다.
- 노드 id(`node_id`) 대신 모든 노드에 소스 위치(`파일:줄:열`)가 붙는다.

### 4.3 검증 단계

검증은 **독립된 단계**다. 뒷단을 하나도 거치지 않고 `marmot check` 단독으로 실행된다.

| 순서 | 검사 | 예 |
|------|------|----|
| 1 | 부분집합 | `class`, `null`, `throw`, `any` 등 3.4절 목록 |
| 2 | 이름·타입 | 없는 이름, 타입 불일치, `int`와 `float` 섞기, `decimal`에 `+` 대신 `dec.add`(기존 `MMX-E011`의 생각) |
| 3 | 없을 수 있는 값·오류 | `Option`을 열지 않고 `.value` 사용, `Result` 무시 |
| 4 | 빠짐없는 `switch` | 갈래 누락, 흘러 내려가기 |
| 5 | 불변 | 매개변수·공유된 값 고치기(지역 변수 바꾸기는 값 의미, E217), `const` 다시 묶기 |
| 6 | 부작용 | 능력 없이 I/O, 능력 유출(레코드·전역·반환), 백엔드 규칙(GET에서 쓰기, 트랜잭션 안 네트워크), 평문 비밀값(기존 `MMX-E005`) |
| 7 | 종료 | 서로 부르는 재귀 금지(기존 `MMX-E013`의 생각), 자기 재귀·`while`은 줄어드는 측정값을 못 보이면 경고(E405·E400, 8장 *줄어드는 재귀*·*반복문 `while`과 경고*), `for`는 유한한 대상만, 모든 경로가 `return` (기존 `MMX-E015`의 생각) |

**속도 목표:** 파일 수십 개 규모에서 `marmot check` 1초 이내. AI가 빌드 없이 고치고 다시 검사하는 고리를 빠르게 돌리기 위함이다.

### 4.4 뒷단

- **TS 뒷단 (1·2단계 계획, 2026-12-13 지움):** 검증된 Marmot IR을 TS로 내보내고 Bun으로 실행한다. 두 가지 역할이 있다. ① 빨리 실행 가능한 결과를 얻음 ② 3단계 네이티브 출력이 맞는지 비교하는 **오라클**(같은 입력 → 같은 출력, 차등 테스트). 원칙 2 덕분에 TS 실행 결과가 곧 "정답 의미"다.
  - 생성 TS는 우리 테스트 묶음 전체에 대해 엄격 tsc를 통과해야 한다. 통과하지 못하면 **컴파일러 버그**이고, 사용자에게는 "컴파일러 내부 오류(우리 잘못)"로만 알린다. 벤치마크처럼 AI가 생성 파일을 보고 원인을 추측하는 일은 없어야 한다.
  - 기존 결정론 규칙(하드 제약 5, 원칙 5: 코드 포인트 정렬, 시간·난수 금지)은 그대로 지킨다.
- **Cranelift 뒷단 (유일한 뒷단):** 네이티브 실행 파일. 동작 기준은 TS 출력을 지우기 직전에 저장한 golden(`tests/native/`, `crates/marmot-cli/tests/golden.rs`)이다. Cranelift는 Rust로 된 코드 생성기로 LLVM보다 최적화는 덜하지만 컴파일이 빠르고 Rust에서 붙이기 쉽다. 목표 속도는 "Go 정도"(2장)라 충분하다고 본다 — 3단계에서 측정으로 확인한다.
- **LLVM:** 측정해서 Cranelift로 목표 속도가 안 나올 때만 검토한다.

### 4.5 저장소 구성 (crate 이름은 구현 때 조정할 수 있음)

> **구현 (2026-12-12):** 처음에는 crate를 둘로만 나눴다 — `crates/marmot`(라이브러리: 모듈 `syntax`·`ir`·`check`·`diag`·`ts`가 아래 표의 `marmot-syntax`·`marmot-ir`·`marmot-check`·`marmot-diag`·`marmot-ts` 역할)와 `crates/marmot-cli`(실행 파일 `marmot`). crate 사이 공개 API를 맞추는 비용 없이 빨리 바꾸기 위해서다. 3단계에서 `marmot-native`·`marmot-rt`를 만들 때 필요하면 나눈다. TS 뒷단 런타임은 `std/ts/rt.ts`.

```
Cargo.toml                (작업 공간)
crates/
  marmot-cli/      marmot check | test | build | run
  marmot-syntax/   oxc 파싱 → 부분집합 검사 → Marmot IR로 내리기
  marmot-ir/       Marmot IR 자료 구조, JSON 덤프
  marmot-check/    4.3절의 검증
  marmot-diag/     진단과 "고치기" 문구, 텍스트·JSON 출력
  marmot-ts/       TS 뒷단
  marmot-native/   (3단계) Cranelift 뒷단
  marmot-rt/       (3단계) 런타임: 참조 카운트, 문자열, decimal, 정규식
std/            prelude.marmot.ts (Option, Result, 도우미), TS 뒷단용 런타임
docs/marmot-rules.md   한 장 규칙 요약 (8장 1단계)
```

지금의 TS 구현(`src/`)은 1단계가 끝날 때까지 그대로 두고, 그 시점에 태그(예: `v0.4-json-ir`)를 붙인 뒤 지운다 (Q12).

> **지금 (2026-12-13):** crate는 셋이다 — `crates/marmot`(라이브러리: `syntax`·`ir`·`check`·`diag`·`std`·`program`·`native`), `crates/marmot-cli`(실행 파일 `marmot`, golden 통합 테스트), `crates/marmot-rt`(런타임 정적 라이브러리). `marmot-ts`·`std/ts/rt.ts`와 옛 TS 구현은 지웠다(태그 `legacy-ts`, Q12의 태그 이름 대신 씀).

### 4.6 기존 코드: 다시 쓸 것과 버릴 것

새 컴파일러는 Rust라 TS 코드를 **그대로** 가져갈 수는 없다. "다시 씀"은 그 코드의 **규칙·의미를 Rust로 옮긴다**는 뜻이고, "그대로 씀"은 TS 파일을 그대로 쓴다는 뜻이다. 줄 수는 2026-12-12 기준.

**그대로 씀**

| 파일 | 이유 |
|------|------|
| `benchmarks/ai-authoring/tasks/*` (과제 원문·`cases.ts`), `harness/*` (`adapter-marmot.ts`만 새로 씀), `prompts/*` | 1단계 재실행에 같은 과제·같은 판정 테스트·같은 절차가 필요 |
| `benchmarks/ai-authoring/reference/ts/*` | TS 쪽 비교 기준 그대로 |
| `fixtures/scenario1~15`의 **요구사항** (IR 자체는 아님) | 새 문법으로 다시 쓸 시험 재료 |

**의미를 Rust로 옮김**

| 파일 (줄 수) | 옮길 것 |
|--------------|---------|
| `src/verifier/diagnostics.ts` (85) | 진단 구조(`MmxDiagnostic`, `VerifyReport`)와 출력 형식 → `marmot-diag` (3.3.7절처럼 확장) |
| `src/verifier/rules/semantic-rules.ts` (2,374) 중 일부 | `decimal` 안전 규칙(`MMX-E011`), `isTypeCompatible`의 타입 호환 생각, 건너뛸 수 있는 값을 읽는 경고(`warnSkippedStepReads`) → `Option` 검사로 일반화 |
| `src/verifier/rules/structure-and-security.ts` (449) 중 일부 | 평문 비밀값 탐지(`scanPlaintextSecrets`, `MMX-E005`), 호출 순환 탐지(`scanFnCallCycles`, `MMX-E013`) → 재귀 금지 검사 |
| `src/ir/ordering.ts` (22) | 코드 포인트 정렬 규칙 (Rust 문자열 기본 정렬이 이미 같은 순서) |
| `src/core/compile.ts` (298), `src/core/lockfile.ts` (118) | "핵심은 순수 함수, 입출력은 구동부"라는 구조(06 문서 S0.1)와 재현 빌드 |
| `src/transpiler/runtime-extras.ts` (524), `emit-hono.ts` 안의 런타임 부분 | `str`·`arr`·`map`·`set`·`path`·`dec` 표준 함수의 의미 → `std`와 TS 뒷단 런타임의 출발점. 단, `re.test(패턴, 문자열)`처럼 인자 순서가 헷갈리는 것은 정규식 리터럴 메서드로 바꿈 |
| `tests/golden/`, `scripts/golden.ts` | 기준 출력 해시로 비교하는 방식 → Rust 스냅숏 테스트 |
| `src/transpiler/emit-hono.ts` (2,587), `emit-drizzle.ts` (407), `emit-zod.ts` (464) 중 일부 | **2단계에서 백엔드 API를 고를 때만**: 잠금 순서(`for_update`), 멱등성 키, 경계 검증 패턴을 참고 |

**버림**

| 파일 (줄 수) | 이유 |
|--------------|------|
| `src/ir/schema.ts` (934), `json-schema.ts` (351), `schema-messages.ts` (81), `loader.ts` (142), `type-docs.ts` (93), `assets.ts` (47), `namespaces.ts` (38) | JSON 소스와 그 스키마가 없어짐. 이름 공간은 TS 모듈로 대체 |
| `src/ir/expr-parser.ts` (669), `expr-guard.ts` (168) | 문자열 속 식이 없어짐. 파싱은 oxc가 함 |
| `src/verifier/rules/type-rules.ts` (149), `namespace-rules.ts` (106), `asset-rules.ts` (68), 그리고 `semantic-rules.ts`의 나머지(단계 연산별 검사, 후위식 타입 추론) | JSON 단계 연산 전용 |
| `src/verifier/rules/structure-and-security.ts`의 `scanNestedContainers` | 중첩 금지 규칙이 없어짐 |
| `src/transpiler/emit-programs.ts` (485), `emit-jobs.ts` (474), `emit-tests.ts` (368), `emit-openapi.ts` (264), `sourcemap.ts` (129) | JSON 문서 종류별 생성기. 소스 맵 역추적은 "생성 TS 오류 = 컴파일러 버그" 원칙으로 필요가 줄어듦 (내부 디버깅용 위치 주석만 남김) |
| `src/cli/` (`prompt.ts` 275, `init.ts` 262 등), `src/runner/` | 명령 구성이 바뀜. `marmot prompt` 묶음은 한 장 규칙 요약으로 대체 |
| `src/verifier/dep-graph.ts` (142), `git-changes.ts` (27) | `--changed` 영향 분석은 나중에 필요해지면 다시 |
| `benchmarks/ai-authoring/context/marmot/*`, `reference/marmot/*` | 새 문법으로 다시 씀 |

---

## 5. 메모리

### 5.1 Perceus 참조 카운트

- 모든 값(레코드·배열·문자열·클로저)에 참조 수를 둔다. **컴파일러가** 늘리기·줄이기 코드를 넣고, 필요 없는 쌍은 지운다. 마지막 사용 지점에서 바로 해제하므로 쓰레기 수집기(GC)가 없고 멈춤도 없다.
- **재사용:** 참조 수가 1이면(나만 가리키면) 새로 만들지 않고 **제자리에서 고친다**. 3.3.3절의 `[...a, 3]`, `{ ...note, title }`이 실제로는 복사 없이 실행되는 이유다.
- 쓰는 곳: Koka, Roc, Lean 4.

### 5.2 순환이 없는 이유

참조 카운트의 약점은 서로 가리키는 값(순환)을 해제하지 못하는 것이다. marmot은 **기본 불변**이라 값은 자신보다 먼저 만들어진 값만 가리킬 수 있다 → 순환이 생길 수 없다. 1단계에는 공유 가변 값(`mut`)이 없으므로 이 성질이 그대로 성립한다. (지역 변수 바꾸기(사용자 지시 2026-12-13)도 이 성질을 지킨다: `xs.push(v)`·`p.f = v`는 그 변수에 새 값을 묶는 것이고, 제자리에서 고치는 것은 아무도 붙잡지 않은 값뿐이라 새 값은 여전히 그 전에 있던 값만 가리킨다.)

### 5.3 `mut`을 허용하게 되면

`mut`(여러 곳이 함께 보는 바꿀 수 있는 칸)을 넣으면 순환이 생길 수 있다. 그때는 검증기에 다음 규칙을 넣는다:

> **바꿀 수 있는 값끼리 서로 가리키지 못한다.** — `mut` 칸의 내용 타입은 (몇 단계를 거치든) 다른 `mut` 칸 타입을 담을 수 없다.

타입만 보고 판단할 수 있으므로 원칙 4(검증기가 판단할 수 있는 것만)를 지킨다. Q3 확정: 1단계에는 `mut`이 없고, 나중에 넣을 때 이 규칙을 함께 넣는다.

### 5.4 참고 자료와 라이선스

| 자료 | 내용 | 라이선스 (코드 차용 전 저장소에서 다시 확인) |
|------|------|------------------------|
| "Perceus: Garbage Free Reference Counting with Reuse" (Reinking, Xie, de Moura, Leijen, PLDI 2021) | 알고리즘 원문 | 논문 |
| "Counting Immutable Beans" (Ullrich, de Moura, 2019) | Lean 4의 참조 카운트·제자리 갱신 | 논문 |
| Koka 컴파일러 | Perceus 구현 | Apache-2.0으로 알고 있음 |
| Lean 4 런타임 | 참조 카운트 런타임(C) | Apache-2.0으로 알고 있음 |
| Roc | 참조 카운트·제자리 갱신 | UPL-1.0으로 알고 있음 |

**코드를 그대로 가져올 때는** 해당 저장소의 `LICENSE`를 다시 확인하고, Apache-2.0이면 고지(NOTICE)를 남긴다. 알고리즘만 논문 보고 새로 구현하는 것이 기본이다.

### 5.5 나중 옵션: 요청 단위 아레나

HTTP 요청 하나 동안 만든 값을 한 덩어리(아레나)에 모으고 요청이 끝나면 한꺼번에 해제한다. 전역 가변 상태가 없으므로 요청 밖으로 새는 값이 없어 안전하다. 백엔드를 쓸 곳으로 고르고 측정해서 필요할 때만 넣는다.

**기존 → 새:** 06 문서 5.2절 R8(`reduce` 누적값 제자리 추가, S3 실측으로 미룸)은 5.1절의 재사용(참조 수 1이면 제자리)으로 언어 차원에서 풀린다. 아레나도 요청 안에서는 같은 효과를 낸다.

---

## 6. 비슷한 언어

| 언어 | 닮은 점 | 다른 점 |
|------|---------|---------|
| **Starlark** (가장 가까움) | 설정·빌드 규칙용 언어. 부작용은 주어진 내장 함수로만, 재귀·`while` 금지로 **항상 끝남**, 결정론적 | Python 문법, 정적 타입 없음, 일반 프로그램용 아님 |
| **AssemblyScript** | TS 문법을 컴파일(WebAssembly로) | TS와 비슷해 보이지만 숫자 타입·의미가 달라 TS 코드를 그대로 못 쓴다는 점이 자주 지적됨 → marmot 원칙 2("다르게 실행 금지")의 반면교사 |
| **Mojo** | 익숙한 문법(Python) + 빠른 네이티브 | 속도가 1순위. marmot은 속도로 겨루지 않음 |
| **Effect-TS** | 부작용·오류를 타입에 드러냄 | TS 라이브러리라 강제가 아니라 약속. 타입이 무거움 |
| **Dafny** | 실행 전 보장(증명) | 사전·사후 조건을 사람이 써야 해 무거움. marmot은 증명 없이 판단 가능한 것만 |

> **marmot = Starlark의 안전(부작용 통제·항상 끝남) + AssemblyScript의 문법 접근(TS) + Effect-TS의 부작용 추적, AI가 쓰는 것을 전제로.**

---

## 7. 첫 쓸 곳 (Q16: 1단계 결과를 본 뒤 고른다)

| 후보 | 내용 | 검증기가 잡을 것 | 시험 방법 |
|------|------|------------------|-----------|
| **K-DL 모델 정의** | J의 K-DL 프로젝트의 모델 정의를 marmot으로 (이 저장소에는 K-DL 자료가 없어 자세한 요구는 정해야 함) | 모양(차원) 불일치, 빠진 갈래, 숨은 부작용 없는 정의 | 기존 정의 몇 개를 옮겨 보고, 일부러 넣은 실수를 잡는지 |
| **K-DL + 파이썬 문법 앞단 (나중)** | Marmot IR이 문법과 분리돼 있으므로 파이썬 문법 파서를 하나 더 붙일 수 있음 (Rust로 된 파이썬 파서 재사용, 예: Ruff의 파서 — MIT로 알고 있음, 확인 필요) | 위와 같음 | K-DL 사용자가 파이썬에 익숙할 때만 |
| **백엔드 API** | 처리 함수가 무엇을 건드리는지(DB 읽기·쓰기, 네트워크, 파일)를 **배포 전에** 검증 | GET에서 쓰기, 트랜잭션 안 네트워크, 처리 안 한 오류, 평문 비밀값 | 작은 CRUD(벤치마크 t7 메모 API, 기존 시나리오 5 주문 API 수준)로 |

**고르는 기준 (둘 다 만족해야 함)**
1. 검증기가 **실제 버그**를 잡는가 — 일부러 심은 것이 아니라, AI가 실제로 쓴 코드에서.
2. **TS(또는 Go) + 테스트보다 나은가** — 같은 기능을 TS+테스트로 만들었을 때 놓친 것을 marmot이 잡는가, 작성 비용은 비슷한가.

---

## 8. 단계

전제: **1인 개발, 토큰·시간이 빠듯하다.** 그래서 단계마다 범위를 최소로 잡고, 다음 단계는 앞 단계의 성공 기준을 넘었을 때만 시작한다. 1단계 예산은 실작업 4주다 (Q17).

### 1단계 — "TS만큼 쓰기 쉽다"를 다시 잰다

| 작업 | 내용 |
|------|------|
| 1-1 한 장 규칙 요약 | `docs/marmot-rules.md`. 3장의 모든 규칙, 빼는 것 표, 표준 함수 목록(인자 순서 포함), "보장하지 않는 것". **약 2,000토큰 이하**(벤치마크의 TS 자료 약 2,200토큰과 비슷하게). 여기에 없는 규칙은 검증기에도 없어야 한다 — 요약의 오류 코드 목록과 검증기 코드를 맞대는 테스트를 둠(기존 `spec-sync.test.ts`와 같은 생각) |
| 1-2 `std` | `Option`, `Result`, 도우미, t1~t7에 필요한 만큼의 문자열·배열·사전·정규식·`decimal`·JSON·파일·SQLite·HTTP 라우트 |
| 1-3 최소 컴파일러 | `marmot check`(4.3절 1~7), `marmot build --target ts`, `marmot test` |
| 1-4 벤치마크 준비 | `adapter-marmot.ts`, 예제(`e0_example`) 풀이, 참고 풀이 7개를 새 문법으로 다시 씀. 참고 풀이가 판정 테스트를 100% 통과하는지 확인 |
| 1-5 재실행 | 같은 과제 7개, 같은 모델, 같은 지시 틀, 같은 수정 규칙(최대 3번), 결과는 새 보고서로 |

**성공 기준**
- 첫 시도 통과 **6/7 이상** (TS 7/7), 최종 7/7.
- 소스 분량이 TS의 **1.2배 이하** (지금 1.57배).
- 피드백이 생성 TS를 가리킨 경우 **0건**, "문서에 없는 규칙" 때문에 생긴 오류 **0건**.
- 보조 측정(통과 여부에는 안 씀): 참고 풀이에 흔한 실수 10개(빠진 갈래, 없는 값 처리 안 함, `Result` 무시, 숨은 I/O 등)를 심고 `marmot check`와 엄격 `tsc`가 각각 몇 개를 잡는지.

**중단 기준**
- 첫 시도 통과 **4/7 이하** → 규칙 요약을 **한 번만** 고쳐 재실행 → 그래도 4/7 이하면 멈추고 다시 판단.
- 1-3까지 예산(실작업 4주, Q17)을 넘기면 범위를 더 줄이거나(예: HTTP 과제 t7 제외) 멈춘다.

**주의:** 1단계 성공이 증명하는 것은 "TS보다 나쁘지 않다"뿐이다 (1.4절).

**구현 기록 (2026-12-13)**

| 작업 | 상태 |
|------|------|
| 1-1 | 됨. `docs/marmot-rules.md`, 오류 코드 목록과 검증기를 맞대는 테스트 `crates/marmot/tests/rules_sync.rs` |
| 1-2 | 됨 (t1~t7에 필요한 만큼). 런타임 `std/ts/rt.ts` |
| 1-3 | `marmot check`(부분집합 E1xx, 타입 E2xx, 부작용 E3xx, 종료 E4xx, `--effects`), `marmot ir`, `marmot build`, `marmot run`, `marmot test`(2026-12-13 추가, 아래 언어 기능 기록) 됨 |
| 1-4 | 참고 풀이 7개를 `examples/t1~t7*.marmot.ts`로 다시 씀. 새 어댑터 `harness/adapter-mmx.ts`로 판정 테스트 **88/88 통과** (`tests/mmx/examples.test.ts`, 생성 TS는 엄격 `tsc` 통과). **`e0_example` 풀이는 아직 없음** |
| 1-5 | 하지 않음 (벤치마크 재실행은 따로 정한다) |

설계와 달라진 점 (구현하면서 정함):
- `marmot build`는 지금 TS만 내므로 `--target` 옵션이 없다. 출력은 `<이름>.ts`, 실행기 `<이름>.run.ts`, 런타임 `marmot_rt.ts` 세 파일이다.
- 1-4의 어댑터는 v0.4용 `adapter-marmot.ts`를 고치지 않고 `adapter-mmx.ts`를 새로 만들었다 (v0.4 비교용으로 남김).
- (해결됨, 아래 "언어 기능 기록") ~~사용자 제네릭(Q5)은 미룸~~.
- (해결됨, 아래 "언어 기능 기록") ~~`import`는 아직 없다~~. (해결됨, 아래 "최소 표준 라이브러리") ~~`Net` 능력은 타입만 있고 연산이 없다.~~ `fs.writeString`는 `Result<int, FsError>`(쓴 글자 수)를 돌려준다 (버리면 `MARMOT-E207`).
- crate는 둘(4.5절 메모).

**언어 기능 기록 (2026-12-13~)** — 벤치마크·예제와 별도로 언어 기능을 넣으며 정한 것.

*import/export*
- 형태: `import { a, B } from "./x.marmot.ts";`만. 경로는 `./`·`../`로 시작하고 `.marmot.ts`로 끝남(오류 E111). `as` 이름 바꾸기·default·`* as`·부작용 import·`export { }` 목록은 없다(E111). `import type`은 받아들이되 뜻은 같다.
- `export`한 맨 위 `type`·`function`·`const`만 가져온다. 없는 파일·없는 이름·export 안 된 이름은 E118, 가져온 이름이 그 파일의 이름과 겹치면 E214.
- **순환 import는 오류(E117)**, 경로를 `a.marmot.ts → b.marmot.ts → a.marmot.ts`로 보여 준다. 그래서 함수 호출의 고리는 파일 하나 안에서만 생길 수 있고, 재귀 검사(E401)는 프로그램 전체 호출 그래프에서 한다.
- 구현: 프로그램 = 진입 파일과 그 파일이 (이어서) 가져오는 모든 파일. 모듈 id는 모든 파일을 담는 가장 깊은 폴더 기준의 상대 경로(`lib/a.marmot.ts`). 연결 단계에서 사용자 타입·함수 이름을 `모듈id#이름`으로 바꿔 한 이름 공간에서 검사한다 — 다른 파일의 같은 이름 타입은 다른 타입이다. 오류 메시지에는 원래 이름만 보인다. 모듈 const는 가져온 파일을 먼저 검사해 타입을 넘긴다.
- (이어서) TS 출력: 모듈마다 `lib/a.ts`(폴더 구조 유지), 공용 `marmot_rt.ts`·`marmot_types.ts`(프로그램 전체 타입 설명표), 진입 파일 옆 `<이름>.run.ts`. 가져온 값은 `import { f }`, 다른 파일의 타입은 `import type * as __mK`로 쓴다. 생성 파일 머리말에는 절대 경로 대신 모듈 id를 쓴다(결정론).

*`marmot test`* (1-3의 남은 명령)
- 테스트 파일은 `*.test.marmot.ts`, 테스트는 그 파일에서 이름이 `test`로 시작하는 맨 위 함수 `function testName(): Check[]`(매개변수 없음, 다르면 E215). 다른 이름의 함수는 도우미다. 테스트 파일도 보통 파일처럼 import 한다.
- 검사는 예외가 아니라 **값**이다: `assertEqual(실제, 기대)`(같은 타입, `equals`로 비교), `assertTrue(조건)`이 `Check = { ok; message; at }`를 돌려주고, 테스트는 그 배열을 돌려준다. 컴파일러가 각 assert 호출의 위치(모듈 id:줄:열)를 넣는다. 그래서 테스트도 순수 함수이고, 한 테스트의 검사가 하나 실패해도 나머지를 모두 본다. 능력이 필요한 테스트는 아직 없다.
- `marmot test [파일·폴더...]`(기본 현재 폴더): 숨김·`node_modules`·`target` 폴더를 빼고 `*.test.marmot.ts`를 코드 포인트 순으로 찾아, 파일마다 TS로 빌드해 Bun으로 실행한다. 출력 형식:
  ```
  math.test.marmot.ts
    통과  testAdd
    실패  testWrong
          math.test.marmot.ts:6:38  assertEqual: 기대 5, 실제 4
    실패  testStop
          실행 중 멈춤: marmot: int overflow (beyond ±(2^53-1))
  결과: 통과 1 · 실패 2 · 컴파일 실패 파일 0
  ```
  종료 코드: 모두 통과 0, 실패나 컴파일 오류가 있으면 1, 테스트 파일이 없거나 사용법 오류면 2. 실행기와 `marmot` 사이는 한 줄 형식(`PASS`/`FAIL`/`AT` + 탭)으로 주고받는다.

*사용자 제네릭* (Q5 범위 그대로, E116 해제)
- 맨 위 `type Name<T, U> = ...`(레코드·유니온·그 밖의 모든 타입 모양)과 `function f<T>(...)`. 타입 매개변수는 이름만: 제약(`extends`)·기본값·`in`/`out`/`const`, 제네릭 화살표 함수는 E116. 타입 인자 개수가 틀리면 E212.
- 함수 안의 `T`는 **속을 모르는 고정 타입**: 넘기기·담기·돌려주기·`equals`만 된다(필드·연산은 오류). 호출마다 타입 인자를 추론하거나(인자·기대 타입·화살표 함수 결과에서) `f<int>(x)`로 준다. 표준 함수에도 타입 인자를 줄 수 있다(`map.empty<string, int>()`, `none<int>()`).
- 검사기는 사용자 제네릭 함수를 표준 함수와 같은 방식(타입 변수 대입)으로 실체화하고, 찾은 타입 인자를 IR 호출 노드(`targs`)에 적는다 — TS 출력은 이것을 `f<number>(...)`로 쓰고, 네이티브 뒷단은 나중에 단형화에 쓴다.
- 경계: `json.encode`·`table`에는 `T`가 든 타입을 쓸 수 없다(E201). export된 제네릭 함수는 `marmot run`/어댑터의 진입 목록(`__mmx`)에서 빠진다. 런타임 타입 설명에는 제네릭 별칭을 `{ t: "gen", ps, b }`로, 적용을 `{ t: "ref", n, a }`로 넣고 쓸 때 대입한다.

*최소 표준 라이브러리* (요약은 `docs/marmot-rules.md` 4·5절)
- 문자열: 있던 `trim()`·`split()`·`join()`(string[])에 더해 `str.sliceChars(s, a, b)`. JS `s.slice`는 UTF-16 위치라 뜻이 달라 **계속 금지**하고, 이름공간 함수로 코드 포인트 위치를 쓴다(범위 밖은 잘라 맞춤, 오류 없음). `.length`도 계속 금지(`str.charCount`).
- 숫자 변환: 있던 `toInt(s)`·`toFloat(n)`·`floatToInt(x)`에 더해 `str.toFloat(s): Option<float>`(`-1.5`·`2e3` 꼴만, JS `parseFloat`처럼 앞부분만 읽지 않음), `str.fromInt(n)`·`str.fromFloat(x)`(템플릿과 같은 글).
- 불변 리스트·Map은 새 이름공간 함수로: `list.map/filter/fold/get/set`, `map.get/map/filter/fold`(Map은 넣은 순서). 바꾸는 함수는 새 값을 돌려준다. `list.set`은 범위 밖이면 `none()`(멈추지 않음). 배열 메서드 `xs.map` 등은 그대로 둔다 — 같은 뜻의 두 표기지만 `list.fold`처럼 메서드로 없는 연산(`reduce`는 TS와 인자 순서·초기값 규칙이 달라 넣지 않음)을 한 곳에 모은다.
- 이름공간 이름은 사용자 함수 이름으로도 쓸 수 있다(t7 예제의 `function list`). `list.map(...)`은 언제나 표준 함수이고(함수 값에는 멤버가 없으므로 모호하지 않음), 지역 변수는 이름공간을 가린다.
- Fs는 이미 있던 `readToString`·`writeString`·`listFiles` 그대로.
- `Net`: `net.get(url): Result<NetResponse, NetError>` 하나. 상태 코드와 상관없이 응답이 오면 `ok({ status, body })`, `NetError = "INVALID_URL" | "NETWORK_ERROR" | "TIMEOUT"`(http·https만, 10초). I/O는 동기라는 원칙(Q10, `async` 없음)에 맞춰 TS 런타임은 자식 Bun 프로세스로 한 번 요청하고 기다린다 — 느리지만 뜻이 단순하고, 네이티브 뒷단은 나중에 동기 HTTP로 같은 뜻을 낸다. 시험은 로컬 서버로 한다(오프라인 원칙: 컴파일러는 네트워크를 쓰지 않고, 프로그램이 `net` 능력을 받을 때만 쓴다).

*네이티브 출력 (첫 조각, 2026-12-13 소유자 결정으로 3단계 앞당김)*
- `marmot build --target native f.marmot.ts [--out 폴더]` → `<폴더>/<이름>.o`(Cranelift 0.138, 같은 입력이면 같은 바이트)와 실행 파일 `<폴더>/<이름>(.exe)`. 링크는 처음엔 `rustc`가 런타임 소스와 함께 했고, 지금은 C 링커가 미리 만든 런타임 정적 라이브러리와 함께 한다(아래 *네이티브 출력 넓히기* (7)·(8)).
- 다루는 것: `int`(i64, ±(2^53−1) 넘침 검사는 TS와 같게: `+`·`-`·`*` 뒤 범위 검사, `*`는 i64 넘침도), `boolean`, 레코드(별칭 포함, 필드 62개까지), 제네릭이 아닌 맨 위 함수와 `const`(인자 없는 함수로 컴파일, 다른 파일에서 가져온 것 포함), `let`·재대입·`if`·`for (let i = a; i < b; i++)`(끝 식은 TS처럼 매번 계산)·`break`·`continue`·`return`·`?:`·`&&`·`||`·`intDiv`·`%`. **진입점은 `export function main(): int | boolean`**(이 작업에서 추가, TS 출력에서도 같은 뜻: 값을 한 줄로 찍음). 진입 함수에서 닿는 함수만 컴파일하므로 쓰지 않는 문자열 함수가 있어도 된다. 그 밖의 것은 `파일:줄:열: 네이티브 출력은 아직 ...을(를) 다루지 않습니다`로 거부(오류 코드 없음: 언어 규칙이 아니라 뒷단의 아직 못 하는 일).
- 메모리(5.1절): 레코드는 `[참조 수, 필드 수, 레코드 필드 표시 비트, 필드...]` 블록, 필드는 이름의 코드 포인트 순. 모든 지역 변수가 참조 하나를 가진다. 사용이 그 변수의 마지막 사용(문장 안에 한 번만 나오고, 문장 뒤에 죽고, `?:` 갈래나 `&&`/`||` 오른쪽이 아님)이면 소유권을 넘기고, 아니면 늘린다(`dup`). 변수는 죽는 즉시 줄인다(`drop`): 문장 뒤, 그 변수를 쓰지 않는 갈래·반복 몸통의 시작, `return`·`break`·`continue` 앞. 살아 있음은 이름을 모두 고유하게 바꾼 뒤 구조화된 IR에서 거꾸로 계산하고, 반복은 되돌아가는 간선에 대해 고정점을 낸다. 필드 읽기는 빌린다. **재사용(참조 수 1이면 제자리 고치기)은 아직 안 함.** `dup`/`drop`은 런타임 호출(인라인은 나중).
- 멈춤은 TS와 같은 메시지를 stderr에 쓰고 종료 코드 101. 이에 맞춰 TS의 `runEntry`도 멈춤을 잡아 `marmot: <이유>`와 101로 끝낸다. 또 TS `intDiv`를 `(a - a % b) / b`로 바꿨다 — `a / b`를 먼저 반올림하면 2^52 근처에서 다음 정수가 될 수 있어, 네이티브의 정확한 나눗셈과 어긋난다(TS 런타임이 기준이므로 기준 쪽을 정확하게 고침).
- 시험: `tests/mmx/native.test.ts`가 프로그램마다 TS 출력과 네이티브 실행 파일을 돌려 stdout·종료 코드가 같은지, 정상 종료 때 `MARMOT_LEAK_CHECK=1`로 남은 레코드가 0인지 본다(레코드·`break`/`return` 중 해제·넘침·0으로 나누기·여러 파일과 레코드 const).
- 의존성: `cranelift-codegen`·`-frontend`·`-module`·`-native`·`-object` (Apache-2.0 WITH LLVM-exception, MIT 프로젝트에서 쓸 수 있음).

*네이티브 출력 넓히기 (2026-12-13~, 소유자 결정)* — TS 출력과 같은 범위를 목표로 넓힌다. 시험은 `tests/mmx/native.test.ts`(TS 출력과 stdout·종료 코드 비교, 정상 종료 때 남은 힙 값 0; TS 뒷단 제거 뒤에는 golden `tests/native/`).
- 값 표현: `int`·`boolean`은 정수, `float`는 비트 그대로, 나머지는 참조 카운트가 붙은 힙 값의 포인터. 힙 값은 모두 `[참조 수, 종류]`로 시작한다(레코드·문자열·배열·Map·decimal). 레코드는 `[참조 수, 종류|필드 수, 힙 필드 표시, 모양, 필드...]`이고 **모양**은 정렬된 필드 이름의 FNV-1a 해시다 — 그래서 유니온 값이 어느 갈래인지 스스로 알고, 갈래마다 필드 위치가 다르면 모양으로 고른다. `Option`·`Result`는 TS와 똑같이 `{ kind, value }`·`{ kind }`·`{ error, kind }` 레코드다.
- 문자열 리터럴은 처음 쓸 때 한 번 만드는 **죽지 않는 값**(참조 수 음수, dup·drop이 건드리지 않음).
- 런타임 함수는 따로 적지 않으면 인자를 빌리고 새 참조를 돌려준다. 컴파일러가 마지막 사용을 넘겨주는 인자(`map.set`의 Map, 배열 펼치기의 첫 배열 등)는 런타임이 "가져가며", 다른 곳에서 안 쥐고 있으면(참조 수 1) 제자리에서 고친다.
- 마지막 사용 판정을 넓혔다: 문장 안의 언급을 **평가 순서대로 하나씩 지우며** 남은 언급이 이것뿐이면 넘긴다. 호출 인자 중 지역 변수는 다른 인자 뒤에 평가한다(지역 변수 읽기는 실패하지 않으므로 결과가 같다). 그래서 `map.set(m, k, unwrapOr(m.get(k), 0) + 1)`의 `m`도 넘겨진다.
- 화살표 함수는 표준 함수의 인자로만 오므로 **그 자리에 펼쳐 넣는다**(클로저를 만들지 않음). 매개변수와 바깥 변수는 빌린다. `toSorted`는 비교 함수를 펼친 안정 병합 정렬이다(JS와 같은 결과, 비교 순서는 다름).
- 문자열(1): 리터럴·템플릿·`+`·`===`, `trim`·`toLowerCase`·`toUpperCase`·`startsWith`·`endsWith`·`includes`·`split(문자열)`·`replaceAll`(JS의 `$$`·`$&`·`` $` ``·`$'` 포함), `str.*`, `toInt`. `trim`은 JS의 공백 집합을 쓴다(Rust와 다름: U+FEFF는 지우고 U+0085는 두기). 남은 차이: 빈 구분자 `split("")`은 네이티브가 코드 포인트로 나눈다(JS는 UTF-16 단위라 이모지를 쪼갬). 정규식은 아직 거부.
- 숫자(2): `float`는 비트로 들고 다니며 계산할 때만 실수로 바꾼다. 연산·비교는 IEEE 그대로(JS와 같음), `%`는 런타임의 fmod, 글로 바꾸기는 JS `Number.prototype.toString` 규칙(가장 짧은 자릿수, 21자리부터 지수 표기 `1e+21`, `1e-7`)을 런타임에 옮겼다. `str.toFloat`·`floatToInt`·`toFloat`도 같은 뜻. `decimal`은 TS처럼 정확한 값이지만 네이티브는 i128 단위로 들고, 그 범위를 넘으면 `decimal out of range (native)`로 멈춘다(TS는 BigInt라 멈추지 않음 — 남은 차이, 큰 정수 구현은 나중).
- 배열·Map(3): 배열 리터럴·펼치기·`xs[i]`(Option)·`.length`, `map`·`filter`·`some`·`every`·`includes`·`join`·`slice`·`toSorted`, `range`, `list.*`, `map.*`, `m.get`·`m.has`·`m.size`, 배열과 Map의 `for...of`(`[k, v]`). Map은 넣은 순서를 지키는 표(정수 키·문자열 키 따로)다. 값은 바뀌지 않는 것으로 보이지만, `[...acc, x]`·`map.set(m, …)`·`list.set`에서 넘겨받은 쪽이 참조 수 1이면 런타임이 제자리에서 고친다(밖에서 보면 새 값과 같음). `for...of`는 도는 동안 모음을 붙잡아 두고 끝(또는 `break`·`return`)에서 놓는다. `json.fromStr` 실패 글은 TS·네이티브 모두 `invalid JSON`으로 고정했다(전에는 TS 엔진의 오류 글이라 엔진마다 달랐음).
- 유니온·switch(4): `Option`·`Result`·판별 유니온·문자열 리터럴 유니온, `kind`(또는 다른 판별 필드) 비교로 좁히기, `switch`(묶은 `case`, `break`, `return`), `some`·`none`·`ok`·`err`·`unwrapOr`·`equals`·`json.encode`. 갈래는 값의 모양으로 알아내므로 태그 필드를 따로 두지 않는다. 검증기가 모든 갈래를 다루게 하므로 네이티브의 "갈래 없음" 멈춤(코드 4)은 생기지 않아야 하는 안전장치다.
- 제네릭·능력(5): 사용자 제네릭 함수·타입은 쓰인 타입 인자마다 따로 만든다(단형화, `이름<타입들>` 열쇠로 한 번만). 진입점 `main(cli: Cli, …능력): Exit`를 다룬다 — 명령줄 해석은 TS `parseArgv`와 같은 규칙, `Exit`의 stdout·stderr를 쓰고 `code`로 끝난다. 능력은 `Fs`(`readToString`·`writeString`·`listFiles`, 작업 폴더 밖 거부·코드 포인트 순 정렬까지 TS와 같음)·`Rand`·`Clock`. `Net`·`Db`·HTTP 진입점(`handle`)은 아직 위치와 함께, 함수 진입점(`이름 '<json>'`)은 "진입점은 main"으로 거부한다(미룸). 시험 하네스는 프로그램별 명령줄 인자를 두 실행에 똑같이 넘긴다.
- 제자리 재사용(6): 새 레코드를 만들 때, 같은 크기의 지역 레코드가 바로 여기서 죽으면(이 문장에 남은 언급이 없고 뒤에서도 안 씀 — 대입 `p = { … p.x … }`의 옛 값 포함) 그 값의 참조 수가 1일 때 **그 메모리에 새 레코드를 쓴다**: 옛 힙 필드를 놓고, 모양이 다르면 머리(힙 필드 표시·모양)만 고친다. 참조 수가 1이 아니면 참조만 하나 줄이고 새로 만든다. 조건 식(`?:`·`&&`·`||`) 안에서는 하지 않는다. 앞서 넣은 `{ ...p, f: x }` 제자리 갱신과 런타임의 `map.set`·`[...xs, x]`·`list.set` 제자리 갱신과 함께, 시험 `reuse`가 재사용 횟수(`MARMOT_LEAK_CHECK=1`의 `marmot: reused: N`)를 정확히 확인한다. 배열을 같은 길이의 새 배열로 바꾸는 `map` 등의 제자리 재사용은 아직 없다(미룸).
- rustc 덜 쓰기(7): 처음엔 런타임을 처음 한 번만 rustc로 컴파일해 캐시했다. 아래 (8)에서 rustc 없는 링크로 바꿨다.
- 런타임을 표준 라이브러리 위로, rustc 없이 링크(8, 소유자 결정 2026-12-13): 런타임은 작업 공간의 크레이트 `crates/marmot-rt`(정적 라이브러리 `libmarmot_rt.a`, `cargo build`가 `marmot` 옆에 만듦)다. 힙 값은 모두 `Rc`(`Rc::into_raw` 포인터)이고 첫 단어가 종류 표시다 — 문자열 `Rc<StrObj{String}>`, 배열 `Rc<ArrObj{Vec}>`, Map `Rc<MapObj{Vec+HashMap}>`(넣은 순서), decimal, 레코드 `Rc<[i64]>`(`[0|n<<8, 힙 필드 표시, 모양, 필드…]`, 머리 3단어; 필드가 64개를 넘으면 머리의 표시는 0이고 필드 뒤에 64개마다 표시 한 단어 — 사용자 지시 2026-12-13의 검토에서 찾음: 그전에는 62개 넘는 레코드를 "컴파일러 버그"로 거부해 넓은 JSON·DB 행을 쓸 수 없었다; golden `wideRecord`·`wideRecordCopy`(워커 복사·DB 행)). 자식 놓기와 남은 값 세기는 `Drop`, 복사는 `Clone`(자식 참조 늘림). 넘겨받아 고치는 함수(`map.set`·`[...xs, x]`·`list.set`)는 `Rc::make_mut`(참조 1이면 제자리, 아니면 복사), 컴파일러의 레코드 제자리 재사용은 `marmot_unique`(참조 수 1인지)로 판단한다. 문자열 리터럴은 종류 표시의 "죽지 않음" 비트로 `dup`·`drop`이 건드리지 않는다. JSON 읽기는 `serde_json`(넣은 순서 유지·정확한 실수 읽기), 문자열 따옴표 처리도 serde_json, 숫자 글은 JS 규칙(`js_num`)을 그대로 쓴다. 남은 차이: serde_json은 짝 없는 서로게이트 `\ud800`과 128단계보다 깊은 중첩을 `invalid JSON`으로 본다(JS는 받음). 실행 파일은 `marmot`가 C 링커를 직접 불러 만든다(빌드마다 rustc 없음, 한 번 약 0.4초): 링커와 인자는 `cargo build` 때 빌드 스크립트가 적어 둔다(windows-gnu는 Rust에 딸린 mingw gcc와 rustc가 쓰는 것과 같은 시작 파일·라이브러리, 그 밖은 `cc`와 `rustc --print native-static-libs`). `MARMOT_LINKER`로 링커를, `MARMOT_RT_LIB`로 런타임 라이브러리를 바꿀 수 있다. MSVC 대상과 링커(lld)를 `marmot`와 함께 배포하는 것은 미룸.
- 정규식·Net·Db(9, 소유자 결정 2026-12-13: 라이브러리 선택): 정규식은 ECMAScript 엔진 `regress`(전후방 탐색 포함). 정규식은 쓰는 자리의 리터럴뿐이라 패턴 글을 상수로 넘기고 런타임이 컴파일해 둔다. `s.split(/re/)`는 ECMAScript 알고리즘대로(빈 일치는 조각 처음에서 나누지 않음, 잡은 묶음도 결과에 넣고 참여하지 않은 묶음은 `""`; 빈 일치에서 한 칸 나아가는 단위는 코드 포인트 — JS는 UTF-16 단위라 이모지에서만 다름). `net.get`은 `ureq` + `rustls`(순수 Rust, `ring` 암호 공급자; OpenSSL 없음): 10초 제한, 리다이렉트 따라감, 404 등도 `ok`, http·https 아니면 `INVALID_URL`, 시간 초과 `TIMEOUT`, 그 밖은 `NETWORK_ERROR`, 본문은 UTF-8(깨진 바이트는 대체 문자). `db: Db`는 `rusqlite`(SQLite를 함께 컴파일): 표마다 `(id TEXT PRIMARY KEY, data TEXT)`, 행은 `json.encode`의 JSON 글로 저장하고 읽을 때 행 타입 설명으로 되돌린다(유니온은 맞는 첫 갈래 — 필드 이름이 같고 int와 float만 다른 갈래는 구분하지 못함). `main(cli: Cli, db: Db, …)`도 `--db` 파일(기본: 메모리)을 받는다(TS 출력도 같게 고침; 전에는 `handle`만). 함께 고친 TS 쪽: Db에서 읽은 행의 `Option`·`Result` 필드가 깨지던 것, `json.encode`의 `Result` 오류 값을 다른 레코드처럼 필드 이름 순(`{"error":…,"kind":"err"}`)으로. HTTP 서버(`handle`)는 나중 단계.

*TS 뒷단 제거 (owner decision 2026-12-13)* — 흐름을 "TS 문법 → Rust 컴파일러 → 네이티브 실행 파일" 하나로 줄였다.
- golden 먼저: 지우기 직전 TS·네이티브 출력(같음을 확인)을 `tests/native/<이름>/expected.json`에 저장했다 — 네이티브 시험 프로그램 12개, net, generics·modules·stdlib, 예제 t1~t6의 판정 호출 전부(함수 호출 116개·명령 실행, 작업 폴더 파일 전후 포함). `crates/marmot-cli/tests/golden.rs`가 `marmot build`로 빌드해 실행하고 stdout·종료 코드·stderr·쓴 파일·`MARMOT_LEAK_CHECK` 남은 값 0을 비교한다(`$BASE`는 표준 `TcpListener`로 띄운 작은 HTTP 서버). 이 과정에서 네이티브 `xs.slice(시작)`(끝 인자 빠짐) 버그를 찾아 고쳤다.
- 함수 진입점을 네이티브로 옮겼다: `main`이 없으면 내보낸 비제네릭 함수마다 진입점이 되고, `marmot run 파일 함수 '<JSON 객체>'`의 인자를 이름·타입 설명으로 읽는다(누락 필드는 `null`, `decimal`은 수도 됨, `Option`은 `null`·값). 결과는 한 줄 `{"ok":true,"value":…}` / `{"ok":false,"code":…}`(종료 코드 1), 맞지 않는 인자는 종료 코드 2. 판정 하네스가 쓰는 길이라 남겼다.
- `marmot test`도 네이티브: `assertEqual`·`assertTrue`는 런타임 함수, 테스트 실행 파일은 첫 인자로 받은 테스트 하나를 돌린다. 테스트마다 따로 실행하므로 실행 중 멈춤은 그 테스트만 실패시킨다. 출력 형식은 그대로.
- `marmot build`는 실행 파일만 낸다(`--target` 없음), `marmot run`은 빌드 후 실행. 완료 판정은 `cargo fmt --check && cargo clippy --all-targets -q -- -D warnings && cargo build -q && cargo test -q`.
- `handle`·`http.match`는 `MARMOT-E216`("아직 지원하지 않음", 대안: `main` 명령줄 프로그램·함수 진입점). 예제 t7은 `docs/archive/t7_notes_api.mmx.ts`로 옮겼다.
- 지운 것: `crates/marmot/src/ts.rs`, `std/ts/rt.ts`, `src/`(옛 TS 컴파일러·검증기), TS 테스트, `fixtures/`, `scripts/`, `schemas/`, `package.json`·`bun.lock`·`biome.json`·`tsconfig.json`. 나중에 지운 것(소유자 결정 2026-12-13 "다 지워라"; 태그 `legacy-ts`에 남음): `benchmarks/`(AI 작성 벤치마크 하네스·결과 — 하네스는 Bun과 TS 출력에 기대므로 지금은 돌지 않음; 1-5 재실행 때 `marmot run 파일 함수 JSON`을 부르게 다시 써야 함).
- 함께 푼 제약: `int` 64비트(Q6), 문자열 `.length`(UTF-16, Q7).

*TS 내장 함수 (owner decision 2026-12-13)* — TS 내장 함수를 같은 이름·같은 동작으로 채웠다. 목록과 상태(지원 / 금지+대안 / 제외)는 [`docs/builtins.md`](../builtins.md), 결정은 Q19.
- 범위: `lib.es5.d.ts`~`lib.es2023.*.d.ts`에서 자주 쓰는 String·Array·Math·Number 메서드. `Math`·`Number`는 이름공간이 되었다(`Math.max(a, b)`, `Math.PI`). `JSON.*`·`parseInt`·`Object.*`·`Set`·`Date`·`Math.random`은 오류 메시지가 대안(`json.*`, `toInt`, `map.keys`, `Map<K, boolean>`, `clock`, `rand`)을 보여 준다.
- 동작 기준: test262의 경계 사례를 옮긴 golden(`tests/native/builtin*`). 기대 출력은 같은 프로그램을 JS 엔진으로 돌린 결과와 같다. JS가 RangeError를 던지는 곳은 실행 중 멈춤(종료 코드 101).
- 구현: 런타임에서 Rust 표준 라이브러리 위에 얇게(UTF-16 변환, `f64` 수학, 안정 정렬). JS와 다른 점은 (서로게이트 반쪽은 U+FFFD가 되지 않고 멈춤 — 소유자 결정 2026-12-17, 문자열은 UTF-8 유지; docs/errors/E213.md) 명세가 근삿값을 허용하는 함수(`sin`·`exp` 등)의 끝자리뿐이다.

*다른 운영체제 (owner decision 2026-12-13)* — Windows(gnu)에 더해 Linux x86-64·ARM64, macOS Apple 실리콘·Intel에서 `marmot`가 그 컴퓨터용 실행 파일을 만든다. 바꾼 것은 Linux·macOS에서 Cranelift 목적 파일을 PIC로 내는 것뿐이다(형식·호출 규약·심볼 이름은 Cranelift가 대상에 맞춤, 링크 라이브러리는 `rustc --print native-static-libs`). GitHub Actions가 5개 대상에서 완료 판정 명령 전체를 돌린다(첫 실행에서 모두 통과). 표는 README "지원 대상". 크로스 컴파일과 MSVC 대상은 남음.

*HTTP 서버와 첫 실제 프로그램 (owner decision 2026-12-13)* — `handle`·`http.match`를 네이티브로 되살렸다(`MARMOT-E216`은 없앴고 다시 쓰지 않는다). 런타임 `marmot_serve`가 `tiny_http`(동기, 요청 하나씩)로 `--port`(0이면 빈 포트)·`--host`에서 받고, 요청을 `HttpRequest` 레코드로 만들어 컴파일된 `handle`(능력 자리는 0)에 넘기고, `HttpResponse`의 `body`(Json)를 JSON으로 보낸다. 질의는 `form_urlencoded`, `:이름` 조각은 `percent-encoding`으로 푼다. 첫 실제 프로그램 `apps/todo-api`(할 일 REST API, SQLite)와 그 시나리오 시험 `crates/marmot-cli/tests/todo_api.rs`. 만들며 드러난 불편·빠진 기능은 `docs/HANDOFF.md`.

*todo API에서 드러난 급한 불편 6개 (2026-12-13)* — 하나씩 고쳤다. (1) `db.delete(table, id)`: 지운 행 또는 `NOT_FOUND`(값은 SQL 매개변수로 묶음). (2) `db.findBy(table, "필드", 값)`: 필드가 값과 같은 행들(`json_extract`, 매개변수로 묶음; 필드 이름은 리터럴이고 행 타입에 있는 기본형 필드여야 함). (3) `json.decode<T>(text): Result<T, string>`: 컴파일러가 `T`의 설명을 만들어 넘기고 런타임이 `serde_json::Value`를 그대로 검사한다. 이 설명은 확인된 타입에서 바로 만들어 문자열 리터럴 타입을 보존한다(`l<길이>:<글>`; 다른 설명에서는 리터럴이 그냥 `string`). 오류는 자리를 말한다(`$.kids[0].name: expected a string, got a number`); 갈래가 여럿이면 리터럴 필드(`kind`)가 맞는 갈래의 오류를 고른다. (4) 응답 상태·헤더: `HttpResponse = { status; headers: Map<string, string>; body: string }`(웹 표준 `Response`의 이름, `tiny_http`의 `with_status_code`·헤더로 그대로 보냄), 만드는 함수 `http.json`·`http.text`·`http.empty`, 요청에도 `headers`(소문자 이름). 헤더 이름이 토큰이 아니거나 값에 줄바꿈이 있으면 보내지 않고 500(헤더 주입 막기). (5) 한 요청이 멈춰도 서버는 산다: 컴파일된 코드에는 되감기(unwind) 정보가 없어 `catch_unwind`를 쓸 수 없으므로, `handle`을 일꾼 스레드에서 돌리고, 멈춤(`marmot_panic`·런타임 Rust panic 훅)이 그 스레드에서 나면 서버에 알리고 그 스레드는 영원히 멈춘다(그 요청이 쥔 값은 해제되지 않음). 서버는 500을 보내고 `METHOD 경로 crashed: 이유`를 stderr에 쓰고 새 일꾼을 띄운다. 그래서 DB 연결은 스레드별이 아닌 전역 하나(`Mutex`)로 바꿨다(메모리 DB도 이어짐). (6) 테스트의 DB: 테스트 함수는 매개변수가 없거나 `db: Db`만 받는다(E215). `marmot test`는 테스트마다 따로 실행하고 `--db`를 주지 않으므로 테스트마다 새 메모리 SQLite다. 다른 능력(`Fs`·`Net`·`Rand`·`Clock`)은 결과가 흔들리므로 받지 않는다.

*todo API의 나머지 불편 7~15 (2026-12-13)* — (7) 좁히기가 필드 경로를 따른다(`x.a.kind`로 `x.a`를, `x.mode`로 그 필드를): 뿌리 변수의 타입에서 그 경로의 레코드를 좁힌 타입으로 바꿔 끼운다. 모든 값이 불변이라 `const`·매개변수에서 시작한 경로는 안전하다. (8) `http.match`의 결과는 패턴 리터럴에서 나온 레코드(`"/todos/:id"` → `Option<{ id: string }>`)라 `m.value.id`로 바로 꺼낸다. 라우터 크레이트(`matchit`)는 쓰지 않았다: 한 번에 패턴 하나를 맞추는 함수라 지금의 조각 비교(20줄)로 충분하고, 타입은 검증기가 패턴에서 만든다. (9) 길이 단위는 그대로 둔다(`.length`는 TS와 같은 UTF-16, `str.charCount`은 코드 포인트). 레퍼런스와 한 장 요약에 고르는 법을 적었다: 자르고 찾을 때는 `.length`, 사람이 보는 글자 수 제한은 `str.charCount`. 글자 묶음(grapheme) 세기는 TS에 같은 이름이 없어(`Intl.Segmenter`는 객체) 넣지 않았다. (10) 로그 능력 `log: Log`: `log.info`·`log.warn`·`log.error`가 stderr에 `수준: 글` 한 줄을 쓴다(시각은 넣지 않음 — 결정론; 필요하면 `clock`). 전역 `console`은 여전히 없다(E300). (12) JSON 키 순서: `json.fromStr`·`Map`은 이미 넣은 순서를 지킨다(`serde_json`의 `preserve_order`, 배열 번호 같은 키는 JS처럼 앞). `json.encode`의 레코드는 이름 순으로 둔다 — 레코드는 구조 타입이라 `{ a; b }`와 `{ b; a }`가 같은 타입이고 값에 순서가 없다. JS처럼 만든 순서를 따르려면 값마다 순서를 들고 다녀야 하고 같은 값이 다른 글이 된다(결정론과 어긋남). 레퍼런스와 한 장 요약에 드러냈다. (13) id: `rand.uuidV7(clock)` — UUID 버전 7(시각이 앞, 같은 밀리초에는 차례 번호), `uuid` 크레이트. 시각은 받은 `clock`에서 읽어 능력 규칙을 지킨다(`crypto.randomUUID()` 같은 전역은 없음). DB는 id 순으로 읽으므로 따로 `createdMs`를 두지 않아도 만든 순서가 된다. `rand.uuid()`(v4)도 같은 크레이트로 바꿨다(운영체제 난수). (14) 실행 파일 크기: `marmot build`가 링크할 때 쓰지 않는 구역을 버리고 기호·디버그 정보를 뗀다(`-Wl,--gc-sections -s`, macOS는 `-Wl,-dead_strip`). 릴리스 프로필은 `lto = true`, `codegen-units = 1`(panic은 되감기 그대로). todo-api(Windows): 디버그 `marmot`로 71.6MB → 13.4MB, 릴리스 런타임 7.5MB → 5.4MB. `opt-level` "s"는 3.6MB, "z"는 3.5MB지만 런타임이 느려져 고르지 않았다(속도 목표). (15) Windows curl과 한글: 언어 밖 문제라 README와 앱 머리 주석에 우회법(`--data-binary @파일`, `chcp 65001`)만 적었다. (11) 요청 동시 처리는 하지 않았다: 하드 제약 4와 Q10(1단계에 동시성 없음)에 걸리고, 일꾼 여럿이 DB를 함께 쓰면 `get` 뒤 `update` 같은 읽고-고치기가 서로 덮어쓰는데 검증기는 이것을 막을 수 없다("실행 전에 보장"과 어긋남). 메모리 DB(`:memory:`)는 연결마다 따로라 일꾼마다 다른 DB가 된다. 소유자 결정으로 남긴다.

*기능 확장 (owner decision 2026-12-13)* — 소유자가 "아직 없는 것을 만들고 그다음 IDE(VS Code부터)"로 정했다. 차례: C 함수 부르기 → 패키지 관리 → 상속 없는 `class` → 메시지 주고받기 → VS Code 지원. `async`/`await`은 미룬다. 기준은 "검증이 얼마나 어려워지나"다: 상속은 부르는 코드가 실행 때 정해져 부작용·재귀 추적이 어려우므로 빼고 Rust `impl`·Go 메서드처럼 데이터+메서드 묶음만; 스레드 간 공유는 잠금과 원자적 참조 카운트(전체가 느려짐)와 경쟁 상태를 부르므로 빼고 Erlang·Go처럼 메시지(값 복사)만.
- C 함수 부르기: `declare function 이름(ffi: Ffi, …): T;`는 C 기호 `이름`(Gleam `@external`, Zig `extern`이 선례). 첫 매개변수 능력 `ffi: Ffi`로 부작용이 검증기에 드러나고 C에는 넘기지 않는다. 값은 C ABI로 바로 가는 것만: `int`=int64_t, `float`=double, `boolean`=bool, `string`=UTF-8 `const char*`(넘길 때 NUL 끝 복사본을 만들고 호출 뒤 풀며, 받을 때 복사하고 C 쪽 메모리는 건드리지 않음). 컴파일러는 C 기호를 가져오는 작은 감싸개 함수를 만든다(Cranelift의 C 호출 규약). 라이브러리는 `marmot build --link 이름 --link-dir 폴더`(시스템 링커 경로 그대로). C 쪽의 메모리 오류는 검증 밖이다(E303은 모양만 본다).
- 패키지 관리: git 저장소 + 내용 해시 + 잠금 파일(Go modules의 `go.sum`, Zig `build.zig.zon`이 선례). `marmot add <git>@<태그> [--as 이름]`이 시스템 `git`으로 받아(`.git`은 버림) 파일들의 SHA-256(경로·길이·내용을 경로 순으로)을 내고, `marmot.json`의 `dependencies`와 `marmot.lock`(커밋·해시)에 적는다. 받은 내용은 캐시(`MARMOT_CACHE`, 기본 `~/.marmot/cache/<해시 앞부분>`)에 둔다. `import … from "이름/파일.marmot.ts"`는 적재기가 `marmot:이름/파일.marmot.ts`로 읽고(진단에도 이 이름 — OS 경로가 안 드러나 결정론), CLI가 패키지 폴더로 바꾼다. 빌드마다 내용 해시를 다시 맞춰 보며 다르면 멈추고, `marmot fetch`가 잠긴 커밋을 다시 받아 해시를 확인한다. 패키지의 `marmot.json` 의존성도 같은 잠금 파일에 평평하게 잠근다(이름이 같고 태그가 다르면 오류). npm 패키지 `import`는 여전히 없다(경로가 `.marmot.ts`로 끝나야 함).
- 상속 없는 `class`: 구문 낮추기만으로 만든다(검증기·네이티브는 거의 그대로). 필드 → 레코드 타입 `P`(타입 정의에 class 표시), 생성자 → 함수 `P.new`(필드 값 레코드를 돌려줌, `new P(…)`가 이것을 부름), 메서드 `m` → 함수 `P.m(this: P, …)`. `.`은 소스 이름에 못 쓰므로 사용자 이름과 겹치지 않는다. 검증기는 `x.m(a)`의 받는 값 타입이 class면 `P.m(x, a)` 호출로 바꾸므로 부를 곳이 컴파일 때 정해지고 부작용·재귀(E401, 자기 재귀는 E405) 검사가 그대로 돈다. class 타입은 이름으로 구분한다(nominal): 값은 `new`로만 생기고 레코드 리터럴·같은 모양의 레코드는 넣을 수 없다 — TS에서 그런 객체엔 메서드가 없어 실행이 달라지므로(원칙 2) 거부한다. 같은 이유로 `json.decode<P>`도 거부. 반대 방향(class 값 → 같은 필드의 레코드 타입)은 TS와 같아 허용하고, `implements I`는 이 방향 검사다(레코드는 필드가 정확히 같아야 하므로 메서드는 요구할 수 없음). class들의 유니온은 좁혀도 class 이름을 지켜 메서드를 부를 수 있다. 생성자는 맨 위 단계의 `this.f = v;`를 지역 값으로 바꿔 순서대로 정하고(조건 안 대입·`this` 통째로 쓰기·`return`은 E119), 모든 필드를 정했는지 본다. 필드 초깃값이 생성자 매개변수와 같은 이름을 쓰면 TS에선 바깥 이름을 보므로 E119로 거부한다. `extends`·`abstract`·`static`·`private`/`protected`·`#`·접근자·`override`는 E119(합성·판별 유니온을 권함). 오류 코드 E103의 뜻을 "class 밖의 `this`·`new`, `interface`"로 좁혔다.
- 메시지 주고받기(워커): 능력 `workers: Workers`와 타입 `Worker<In, Out>`. `workers.start(f, …능력)`의 `f`는 맨 위 함수 `f(msg: In, …능력): Out`의 이름이다 — 화살표 함수는 그 자리에 펼쳐 넣고 바깥 값을 잡으므로 다른 스레드로 못 보낸다. 웹 Worker처럼 파일을 띄우고 `onmessage` 콜백을 다는 대신 "메시지 하나에 답 하나"인 함수로 정한 이유: 검증기가 볼 수 있다(부를 곳이 정해져 부작용·재귀(E401, start도 부름으로 셈) 검사 그대로, 매 메시지가 끝나므로 종료 보장도 그대로). 상태가 필요하면 메시지에 담는다. `postMessage`는 웹과 같은 이름·같은 뜻(복사해 보내고 바로 돌아옴), 받기는 웹에 같은 것이 없어 다른 이름 `receive`(기다려 받기, `Result`). 답이 없을 메시지를 기다리면 바로 `err`라 영원히 기다리지 않는다(보낸 수와 받은 수를 셈). 런타임: 워커 하나 = OS 스레드 하나 + 자기 `Rc` 힙. 값은 보내는 쪽에서 평범한 Rust 데이터(`Plain`: 태그를 따라 레코드·배열·Map·글·decimal을 비트 그대로 복사, 웹의 구조적 복제)로 꺼내 `mpsc` 채널로 넘기고 받는 쪽 힙에서 새로 만든다 — `Rc`가 스레드를 넘지 않는다. JSON을 거치지 않아 NaN·int 64비트도 그대로. 참조 카운트는 이미 원자적 전역 수(`LIVE`)라 누수 검사가 그대로 되고, 문자열 리터럴은 바뀌지 않는 값이라 함께 읽어도 된다. 워커의 멈춤(넘침 등)은 HTTP 서버와 같은 방식으로 그 스레드만 멈추고 다음 `receive`가 `err("worker crashed: …")`. 메시지·답은 데이터 타입만(`json.decode`와 같은 규칙: 능력·워커·class·표 안 됨). `Worker`는 `Table`처럼 런타임만 만드는 타입이라 위조할 수 없다(네이티브에선 워커 번호). DB는 바깥 자원이라 모두가 같은 연결을 쓰고(호출마다 잠금) — 언어의 공유 메모리 금지와 부딪히지 않는다(파일과 같음). 프로그램이 끝나면 워커의 받은 칸을 닫고 남은 메시지를 마저 처리하게 기다린다.
  - **묶음 6에서 바뀜 (2026-12-16, 사용자 지시: "TS 모양의 동시성, 공유 메모리 없음"):** 위 `workers.start` 방식은 TS의 전용 `Worker`로 바뀌었다(규칙 `docs/rules/11-workers.md`, Node 대조 `tests/diff/workers.marmot.ts`). (1) 시작: `new Worker(new URL("./w.marmot.ts", import.meta.url), { type: "module" }, …능력)`. 모듈은 `export function onmessage(e: MessageEvent<In>, self: DedicatedWorkerGlobalScope<Out>, …능력): void`를 내놓는다. 맨 위 함수이므로 부를 곳이 컴파일 때 정해져 효과 추론·권한(E304)·재귀(E401) 검사가 그대로 돈다. 능력 `Workers`는 없앴다: 워커는 계산만 하고, 쓰는 능력은 부르는 쪽이 넘긴다(권한 사슬 그대로). (2) 이벤트 루프가 없으므로 `w.onmessage = …`는 E109, 부모는 `w.receive()`(TS에 없는 이름)로 다음 이벤트 `MessageEvent<Out> | ErrorEvent | undefined`를 읽는다. 처리 중인 메시지가 있을 때만 기다리고, 다 읽으면 `undefined`라 영원히 기다리지 않는다. `self.postMessage`는 메시지 하나에 몇 번이든(흘려 보내기). (3) 스레드 넘기기: 보낸 쪽이 혼자 쥔 값(Perceus로 보내기가 마지막 사용)은 복사 없이 옮기고, 다른 곳이 쥔 부분만 깊은 복사. 어느 쪽인지 프로그램은 알 수 없으므로 결과는 늘 TS의 구조적 복제와 같다. 스레드 안 참조 카운트는 계속 원자적이지 않다. (4) 전달(transfer): `postMessage(t, [t.buffer])`는 지역 형식 배열 변수만, 문장으로만 쓴다. `t`는 떼어진 배열(길이 0)로 다시 묶이고 값 규칙(E217)이 `t.fill(0)`처럼 본다. 런타임은 그 배열을 아무도 안 쥐었을 때만 원소를 훔치고, 아니면 복사하고 `t`만 떼어 낸다(다른 이름이 증명된 길이를 믿고 있을 수 있어서). 워커는 받은 이벤트를, 부모는 `receive`가 준 이벤트를 쥐므로 `const t = e.data;`(그 이벤트의 data를 한 번만 읽을 때)는 제자리에서 고치고 다시 전달할 수 있다(왕복 복사 0). (5) 오류 규칙(onerror): 워커에서 잡히지 않은 예외나 실행 중 멈춤은 그 자리에 `ErrorEvent`(`message`는 예외면 브라우저·Deno처럼 `Uncaught Error: …`, 멈춤이면 그 이유; `filename`·`lineno`·`colno`)로 부모에게 가고, 워커는 끝난다(Deno·Node와 같음; 브라우저는 계속 돈다). 부모는 계속 돈다 — 이벤트를 읽는 것이 곧 처리다. (6) 채널은 `crossbeam-channel`(측정: 왕복 200k에 std mpsc 1583ms, crossbeam 190ms), 받는 쪽은 잠들기 전에 50µs 돈다(왕복 2.7배 빠름). `SharedArrayBuffer`·`Atomics`는 E108.
- 요청 동시 처리(불편 11, 소유자가 설계를 맡김): 요청 스레드 여럿(`--threads n`, 기본 CPU 수를 2~16으로)이 `tiny_http` 서버 하나를 나눠 받고, 스레드마다 자기 `handle` 스레드(자기 `Rc` 힙)를 둔다(멈춤 처리는 그대로). 경쟁 상태는 검증기가 증명할 수 없으므로 런타임이 막는다: 요청 하나(그리고 워커 메시지 하나)를 단위로, 처음 `db` 호출 때 DB 잠금을 잡고 `BEGIN`, 끝날 때 `COMMIT`하고 놓는다. 그래서 DB를 쓰는 단위끼리는 차례대로라 읽고-고치기가 덮어써지지 않고, DB를 안 쓰는 요청(계산·`net.get`)만 함께 돈다. 멈춘 단위는 `ROLLBACK` — 요청 하나가 반쯤 쓴 채 남지 않는다. `workers.receive`에서 기다리는 동안은 그때까지를 확정하고 잠금을 놓는다(워커가 DB를 쓰면 서로 기다리다 멈추는 것을 막음; 대신 단위의 원자성은 receive 앞뒤로 나뉜다). 언어에는 동시성이 드러나지 않으므로(프로그램은 순차 코드 그대로) 하드 제약 4의 "1단계에 동시성 없음"과 맞다. 시험 `crates/marmot-cli/tests/concurrent.rs`(느린 요청이 빠른 요청을 막지 않음, 40번 동시 증가에 잃는 값 없음 — 잠금을 끄면 실패함을 확인, 멈춘 요청의 쓰기는 되돌림).
- VS Code 지원: `marmot lsp`가 언어 서버다. 라이브러리는 `tower-lsp-server` 대신 `lsp-server`+`lsp-types`(rust-analyzer가 쓰는 것): 동기라 `tokio` 같은 비동기 실행기가 필요 없고 요청을 하나씩 처리해도 검증기가 빨라 충분하다. 표준 입출력만 쓰므로 하드 제약 1(HTTP 데몬·MCP 없음)과 맞다. 열린 문서마다 그 파일을 입구로 프로그램 전체를 검증하고(열린 문서는 디스크 대신 편집 중인 글, 패키지는 `marmot.json`대로), 진단은 `marmot check`와 같은 것(코드·TS 습관·여기 규칙·고친 코드). hover는 커서 아래 가장 작은 식의 타입(사용자 함수·메서드는 시그니처), 정의로 가기는 함수·class(`new P`)·메서드·상수·지역 변수(import 너머 포함), 완성은 `x.` 뒤 필드·class 메서드·표준 메서드(레퍼런스 표 `reference::ENTRIES`에서 — 설명·시그니처가 레퍼런스와 같음), `str.` 같은 이름공간 함수, 그 밖엔 범위 안 이름·키워드. 입력 중이라 글이 TS로 읽히지 않을 때(`c.`)는 마지막으로 읽힌 분석을 쓴다. 확장(`editors/vscode`)은 `vscode-languageclient`로 `marmot lsp`를 띄우는 작은 TS 파일 하나이고, 언어 `marmot`을 `*.marmot.ts`에 붙이며(파일 이름 패턴이 `.ts` 확장자보다 우선이라 TS 서버의 엉뚱한 오류가 안 뜸) 색칠은 VS Code 내장 TypeScript 문법을 그대로 포함한다(`source.ts`). `vsce`로 로컬 `.vsix`만 만들고 마켓에는 올리지 않는다. 시험: `crates/marmot-cli/tests/lsp.rs`(편집기처럼 JSON-RPC로 진단·hover·정의·완성), .vsix는 이 Windows에서 만들어 VS Code에 설치되는 것까지 확인.

*기본 불변 규칙 점검 (2026-12-13)* — 검증기가 불변 규칙을 실제로 막는지 시험으로 확인했다(`crates/marmot/tests/check_errors.rs`의 `immutability_is_enforced`, 런타임은 golden `tests/native/aliasing`).
- 막힘: `const`·매개변수 다시 묶기(`=`·`+=`·`++`, E210), 반복 변수(E403), 필드·인덱스·`length`·문자열 칸 대입과 `delete`(E106), 바꾸는 메서드(E106), 모듈 전역 `let`(E106), 구조 분해 대입·식 안의 대입(E114), `Object.assign`(E108), `var`(E112), 능력 값을 다른 이름에 담기(E301).
- 빈틈 하나를 찾아 막았다: 블록 본문 화살표 함수 안에서 바깥 `let`을 다시 묶는 것이 통과했다. 화살표 함수는 그 자리에 펼쳐 넣으므로 `map` 등에선 JS와 결과가 같았지만, `toSorted` 비교 함수는 비교 순서가 JS와 달라 바깥 변수(예: 비교 횟수)가 달라질 수 있다 — "다르게 실행 금지"(3.1 원칙 2) 위반. 이제 E210이고, 화살표 함수 안에서 선언한 `let`만 다시 묶을 수 있다.
- `mut`끼리 가리키지 않기(5.3절)는 1단계에 `mut`이 없어 해당 없음. 같은 값을 두 이름이 볼 때 한쪽을 다시 묶어도 다른 쪽은 그대로임을 golden으로 확인했다(배열·Map·레코드·문자열; 참조가 하나뿐일 때만 제자리 재사용).

*메모리·FFI 안전 시험 (owner decision 2026-12-13 "메모리. Ffi 안전 테스트로 가자")* — 검증을 통과한 프로그램이 새지 않고, 두 번 풀지 않고, 푼 값을 쓰지 않으며, C 경계가 타입 약속을 깨지 못한다는 증거를 모은다. Windows에서만 시험했다.
- 검사 모드 `MARMOT_RC_CHECK=1`: 마지막 참조를 놓을 때 값이 쥔 것(필드·원소·글)은 풀되 **메모리는 돌려주지 않고** 첫 낱말(태그)을 독 값으로 바꾼다. 레코드의 힙 필드는 늘 풀린 상태인 정적 값을 가리키게 한다. 그래서 다시 `dup`·`drop`하거나 런타임이 읽으면(글·배열·Map·소수·필드) 다른 값이 쓰는 메모리가 아니라 독 값을 읽고 `marmot: memory error: a value was used after it was freed (compiler or runtime bug)`, 종료 코드 102로 **프로그램 전체**가 멈춘다(요청·워커 안이어도). 컴파일된 코드가 직접 읽는 int 필드는 잡지 못한다(그 값을 다시 쓰는 곳에서 잡힌다). 메모리를 돌려주지 않으므로 시험용이다.
- 요청·메시지 단위 누수 검사: 스레드마다 자기 힙이므로 스레드별 남은 값 수를 센다. `MARMOT_LEAK_CHECK=1`이면 HTTP 요청 하나·워커 메시지 하나가 끝날 때 만든 값을 모두 풀었는지 보고 아니면 `marmot: GET /x left N values alive`를 stderr에 쓴다(서버는 끝나지 않아 끝의 보고를 못 쓰므로).
- 시험: golden 전체를 보통 모드와 검사 모드로 한 번씩 돌린다(`golden.rs`). HTTP 서버 시험(`todo_api.rs`·`concurrent.rs`, 멈춘 요청 포함)은 두 검사를 켜고 돌려 stderr에 누수·메모리 오류가 없음을 본다. 런타임 단위 시험(`marmot-rt`의 `tests`)이 배열·Map의 제자리 갱신과 복사, 레코드 해제, 워커 복사(`to_plain`/`from_plain`), `json.decode` 실패 경로가 값을 모두 푸는지, 그리고 검사 모드가 두 번 풀기·푼 뒤 `dup`·읽기·필드를 실제로 잡는지(자식 프로세스, 종료 코드 102) 본다.
- Miri: 런타임 단위 시험을 Miri로도 돌린다 — `MIRIFLAGS="-Zmiri-ignore-leaks -Zmiri-permissive-provenance" cargo +nightly-x86_64-pc-windows-gnu miri test -p marmot-rt` (rustup에 nightly와 `miri` 구성 요소 필요; 검증 명령에는 넣지 않는다 — nightly가 필요해서). 값이 C 경계에서 정수(`i64`)라 정수→포인터 변환이 있어 엄격한 출처 검사 대신 허용 모드를 쓰고, 문자열 리터럴은 일부러 풀지 않으므로(불멸) Miri의 누수 검사는 끄고 누수는 스레드별 남은 값 수로 본다. 자식 프로세스를 쓰는 검사 모드 시험 5개는 Miri에서 건너뛴다. Cranelift가 만든 코드는 Miri 밖이다(그쪽은 검사 모드와 golden이 본다).
- 찾은 버그 1 (Miri): `equals(x, x)`처럼 같은 Map·배열을 양쪽에 넘기면 런타임이 같은 객체에 `&mut` 두 개를 동시에 만들었다(Rust 정의되지 않은 동작). 읽는 접근자(`arr`·`map`)는 공유 참조를, 혼자 쥔 값을 고치는 곳만 `arr_mut`·`map_mut`을 쓰게 나눴다. 회귀 시험 `a_value_equals_itself`(배열을 자기 자신으로 늘이기 포함).
- AddressSanitizer·페이지 힙: 건너뛰었다. Windows gnu 대상(mingw)에는 ASan이 없고, ASan이 되는 MSVC 대상은 `marmot`가 아직 만들지 않는다(남은 일 3). Windows 페이지 힙은 `gflags`(Windows SDK 디버깅 도구, 이 컴퓨터에 없음)나 `HKLM\…\Image File Execution Options`의 레지스트리 값(관리자 권한 필요, 이 세션에 없음)으로만 켤 수 있다. 그래서 범위 밖 쓰기·읽기는 이번에 직접 잡지 못한다 — 컴파일된 코드는 레코드 필드를 타입에서 정한 고정 자리로만 읽고 쓰며(제자리 재사용은 같은 길이일 때만), 배열·Map·글은 런타임이 Rust 경계 검사로 다룬다. 관리자 권한이 있는 컴퓨터에서 `gflags /p /enable 프로그램.exe /full`로 golden을 돌리는 것이 다음 할 일이다.
- 무작위 프로그램(`crates/marmot-cli/tests/random_programs.rs`): `proptest` 대신 의존성 없는 시드 생성기(SplitMix64)를 골랐다 — 프로그램 하나를 빌드·실행하는 데 Windows에서 1초쯤 걸려 proptest의 줄이기(수백 번 다시 실행)가 맞지 않고, 시드 하나로 같은 프로그램이 다시 나와야(결정론) 실패를 되살릴 수 있어서다. 생성기는 타입이 맞는 프로그램을 만든다: 레코드(펼치기 갱신)·레코드 배열·배열·Map·문자열(é·한글·😀)·상속 없는 class·판별 유니온 `switch`·바깥 값(글·레코드 포함)을 잡는 화살표 함수·반복문과 분기 안의 `let` 다시 묶기·`break`·이른 `return`·도우미 함수 호출(같은 값을 두 번 넘기기 포함). 각 프로그램은 (a) 검증기를 통과하고 빌드되며, (b) 보통 모드와 검사 모드에서 종료 코드 0·남은 값 0이고 출력이 같으며, (c) 같은 프로그램을 작은 TS 머리말(표준 함수 몇 개)과 함께 Bun으로 돌린 출력과 같아야 한다(Bun이 없으면 (c)만 건너뜀). 기본은 시드 16개, `MARMOT_RANDOM_PROGRAMS`·`MARMOT_RANDOM_SEED`로 더 많이. 손으로 돌린 큰 묶음: 시드 1000~1299(300개).
- 찾은 버그 2 (무작위 프로그램): `switch`·`if`로 좁힌 유니온 값을 펼치면(`case "pair": return { ...s, b: [...s.b, k] }`) 검증기는 통과하는데 네이티브 컴파일러가 "아직 이 펼치기를 다루지 않습니다 (컴파일러 버그)"로 멈췄다 — 펼치기가 변수의 선언 타입(유니온)을 보고 좁힌 타입(그 갈래의 레코드)을 보지 않았다. 좁힌 타입을 쓰게 고쳤다(제자리 갱신 길도). 회귀 golden `tests/native/spreadNarrowed`(기대 출력은 Bun과 같음).
- 찾은 버그 3 (무작위 프로그램): 문자열 리터럴의 유니온(`type Mode = "on" | "off"`, `c ? "ß" : "한글"`) 값에 문자열 메서드·`.length`를 쓰면 E205("에는 .split()이 없습니다")였다(리터럴 하나는 됐음). TS처럼 `string`으로 본다. 회귀 golden `tests/native/literalUnionMethods`, 한 장 요약 2절에 한 줄.
- 찾은 버그 6 (무작위 프로그램, 레코드 배열을 넣은 뒤): 레코드 리터럴과 그 레코드 타입의 값을 한 배열에 담으면(`[{ n: 1, s: "x" }, p]`, `p: R`) 원소 타입이 `R[]`이 아니라 `({ n: int; s: string } | R)[]`이 되어, 원소를 펼치거나 `R`로 넘길 때 E201이었다(삼항 `c ? { … } : p`는 이미 `R`). 배열 리터럴의 원소 타입을 모을 때 다른 원소 타입에 들어가는 타입은 빼고 넓은 쪽을 남긴다(삼항과 같은 규칙). 회귀 golden `tests/native/arrayLiteralJoin`.
- FFI 경계(`tests/ffi/edges`, 시험 `crates/marmot-cli/tests/ffi.rs`가 PATH의 `gcc`·`ar`로 시험용 C 라이브러리를 만들어 `--link`로 묶음 — 그전에는 사용자 C 라이브러리 링크 시험이 없었다): UTF-8이 아닌 바이트는 **U+FFFD로 바꾼다**(멈추지 않음; 웹의 `TextDecoder`와 같은 "가장 긴 잘못된 조각마다 하나" 규칙 — C 문자열은 대개 바깥 데이터라 멈추면 프로그램이 쓸모없어짐). NULL `char*`는 `""`, `bool` 결과는 낮은 바이트가 0이 아니면 `true`(바이트 2·레지스터 위쪽의 쓰레기도 안전), NaN·±무한대·-0·int64 끝값은 그대로, 받은 글은 복사(C가 버퍼를 나중에 바꿔도 그대로), 넘긴 글은 호출 동안 살아 있고(C가 그 포인터를 돌려줘도 읽기 전에 복사) 호출 뒤 풀린다(C가 붙잡으면 안 됨), 글 안의 NUL에서 잘린다. 검사 모드·누수 검사 통과. 막지 못하는 것(문서화): C 쪽 타입이 선언과 다른 경우 — C `int`(32비트)를 돌려주는 함수를 `int`로 선언하면 -5가 4294967291이 된다.
- 찾은 버그 4: `marmot run`은 `--link`를 받을 길이 없어(파일 뒤 인자는 모두 프로그램 몫) C 라이브러리를 쓰는 프로그램을 돌릴 수 없었고, 링크 실패를 "컴파일러 버그일 수 있습니다"로만 알렸다. `marmot run [--link 이름] [--link-dir 폴더] 파일 …`(파일 앞)을 받고, `declare function`이 있는 프로그램의 링크 실패에는 `--link`로 라이브러리를 주라고 알린다. 회귀 시험은 `ffi.rs`.
- 찾은 버그 5 (멈춘 요청 경로): 요청이 멈추면 그 요청의 `handle` 스레드가 영원히 쉬었다(컴파일된 코드는 되감을 수 없어 돌아갈 곳이 없음). 그래서 멈춤을 일부러 일으키는 요청(예: 쿼리 값으로 0으로 나누기)을 보내면 요청마다 OS 스레드가 하나씩 쌓였다 — 400번에 스레드 410개·예약 스택 7.4GB, 결국 새 스레드를 못 만들면 서버 전체가 멈춘다(서비스 거부). Windows에서는 멈춘 스레드를 `ExitThread`로 끝낸다(스택·스레드 반환, 그 요청이 쥔 값 몇 개만 남음): 400번 뒤 스레드 11개. Linux·macOS의 `pthread_exit`은 되감기를 하는데 컴파일된 프레임은 이를 지원하지 않으므로 거기서는 전처럼 쉰다(이번엔 Windows만 시험 — 남은 일). 워커가 멈출 때도 같다. 회귀 시험은 `concurrent.rs`(멈춤 60번 뒤 스레드 수가 거의 그대로).

*줄어드는 재귀 (owner decision 2026-12-13: 재귀 금지를 Dafny식으로 풀되 "모든 프로그램이 끝남" 보장은 지킨다)* — 자기 자신을 부르는 함수를 받는다. 모든 자기 호출에서 같은 측정값이 엄격히 줄어듦을 검사기가 보여야 한다(못 보이면 E405, 줄지 않는 인자를 이름으로 알림). 증명(Lean식)은 없고, 추론이 모자라면 작성자가 측정식 하나를 적는다. 서로 부르는 재귀는 그대로 E401. 구현 `crates/marmot/src/decreases.rs`, Windows에서만 시험.
- 측정값 두 종류. (1) 구조: 어떤 매개변수 `p` 자리의 인자가 `p`의 진짜 일부다 — 필드 경로, `switch`·`if`로 좁힌 유니온의 필드, `Option`의 `.value`, `for...of`나 배열 메서드(`map`·`filter`·`some`·`every`·`find…`·`flatMap`·`toSorted`의 원소, `reduce`의 둘째 인자, `list.map`·`list.filter`·`list.fold`)가 받는 원소, 그것들을 담은 `const`. 값은 바뀌지 않고 순환이 없으므로(5.2절) 일부는 언제나 더 작은 유한한 값이다. (2) 정수: 매개변수의 일차식(`n`, `xs.length`, `hi - i`; 자동으로는 `int` 매개변수 하나, 길이 하나, 한계(`int` 매개변수나 길이)에서 `int` 매개변수를 뺀 것을 차례로 시도) — 호출하는 자리에서 0 이상이고 인자를 넣으면 1 이상 작아야 한다. 판단에 쓰는 사실은 호출까지 오는 길의 조건이다: `if`(와 `return`으로 끝나는 `if` 뒤), `? :`, `&&`·`||`의 오른쪽, 비교 `< <= > >= === !==`, `s === ""`, `xs.length !== 0`. 사실 하나 또는 둘의 합에서 바로 나오는지만 본다(길이는 0 이상) — 일반 산술 증명기(SMT)를 넣지 않은 이유: 검증기를 빠르고 결정론적으로 두고, 실패 메시지가 "어떤 조건이 없다"로 바로 읽히게 하려고.
- 인자에서 이해하는 것: 일차식, `xs.slice(k)`·`substring(k)`·`slice(0, -k)`(길이 `≥ k`가 보일 때 길이 `- k`), `intDiv(x, k)`(`k ≥ 2`, `x ≥ 1`이면 `0 ≤ q ≤ x - 1`), `x % y`(`y ≥ 1`이면 `r ≤ y - 1`, `x ≥ 0`이면 `r ≥ 0` — TS의 `%`는 나눠지는 수의 부호를 따름). 같은 것을 `const mid = lo + intDiv(hi - lo, 2)`처럼 `const`로 받아도 된다(정의한 자리의 조건으로 사실을 기록) — 이진 탐색·`gcd`가 적지 않고 통과한다.
- 작성 방법: 본문 첫 문장 `decreases(식);`. 고른 이유: TS 문법 안에서 새 키워드·주석 문법 없이 적을 수 있고(oxc가 그대로 읽고, 위치·타입 검사·LSP가 그냥 됨), `intDiv`처럼 import 없는 표준 함수와 모양이 같다. JSDoc 주석(`/** @decreases n */`)은 파서가 버리는 곳이라 위치가 흐리고 식 검사가 따로 필요해 버렸다. 실행 때는 아무것도 하지 않는다(네이티브에서 상수 0). 식은 `int` 매개변수·`.length`·정수의 `+`, `-`, 상수배만(아니면 E405 "읽을 수 없습니다"). 첫 문장이 아닌 곳의 `decreases`도 E405. 적으면 자동 추론 대신 그 식만 본다. 사전식 순서(`decreases(m, n)`, 아커만 함수)는 넣지 않았다 — 필요해지면 인자 여럿을 받는 것으로 넓힌다.
- 고른 것: 측정값 하나가 모든 자기 호출에서 줄어야 한다(호출마다 다른 인자가 줄면 "서로 다른 인자로 줄어듭니다"). 조건을 못 읽는 곳은 언제나 "보이지 못함" 쪽이다(안전한 쪽). 매개변수는 다시 묶을 수 없어(E210) 측정식의 매개변수는 언제나 호출받은 값이다. class 메서드는 `P.m(this, …)` 호출이라 같은 검사를 받는다. `workers.start(f, …)`로 자기를 시작하는 것은 호출이 아니라 줄어듦을 볼 수 없으므로 E401로 남겼다(이번에 자기 호출 제외를 넣으며 이것이 빠져나가는 것을 시험 전에 찾아 막음; 회귀 시험 `check_errors.rs`).
- 스택: 재귀가 큰 입력에서 깊어질 수 있어 런타임이 `main`을 큰 스택(256 MiB, 예약만 하고 쓰는 만큼만 씀) 스레드에서 돌리고, 서버·워커 스레드는 64 MiB(전엔 8 MiB). 백만 단계가 돈다. 그보다 깊으면 Windows에서 벡터 예외 처리기가 할당 없이 `marmot: stack overflow (recursion too deep)`를 쓰고 종료 코드 101(다른 실행 중 멈춤과 같음). 서버 요청 하나만 멈추게 하지 않은 이유: 넘침은 할당기 안 등 어디서나 생길 수 있어 그 스레드에서 코드를 더 돌리는 것이 안전하지 않다. Windows 밖에서는 OS가 신호로 멈춘다(메시지 없음, 남은 일). "끝남"은 언젠가 끝난다는 뜻이고 빨리 끝난다는 뜻은 아니다(`fib`처럼 지수 시간 재귀도 받음).
- 시험: `check_errors.rs`의 `decreasing_recursion`(받는 경우 18개 — 트리 자식·원소·`Option`·`slice`·`n - 1`·`n - 2`·위로 세기·반으로 나누기·이진 탐색·`gcd`·`decreases`; 거부 13개 — 메시지에 호출과 인자 이름이 있는지 확인), golden `tests/native/recursion`(Bun과 같은 출력, 누수 0, 검사 모드), `crates/marmot-cli/tests/deep_recursion.rs`(백만 단계, Windows에서 넘침 메시지·101).

*TS와 다르게 도는 마찰 줄이기 (사용자 지시 2026-12-13: 세 가지 — Swift식 값 의미, 고칠 코드를 보여 주는 오류, 숫자 차이는 오류로 — 를 모두 넣음)* — Windows에서만 시험.
- 값 바꾸기(Swift식 값 의미): 지역 변수에서 TS의 바꾸는 습관을 받는다 — 배열 `push`·`unshift`·`pop`·`shift`·`splice`·`sort`·`reverse`·`xs[i] = v`, 레코드 `p.f = v`·`p.f += v`·`p.f++`, Map `new Map<K, V>()`·`new Map(m)`·`set`·`delete`·`clear`. 구현: 구문 단계에서 바꾸기를 그 변수의 다시 묶기(`Assign { mutation: true }`)로 바꾼다 — `xs.push(a)` → `xs = [...xs, a]`, `p.f = v` → `p = { ...p, f: v }`, `xs[i] = v` → 런타임 `#arr.assign`(길이와 같은 `i`는 끝에 붙임, 범위 밖은 멈춤: TS는 구멍을 만들어 길이가 달라짐), `pop`/`shift` → 값은 `xs.at(-1|0)`, 이어서 런타임 `#arr.pop`/`#arr.shift`. 참조가 하나뿐이면 Perceus가 제자리에서 고치고(새로 만들지 않음, `MARMOT_LEAK_CHECK`의 reused 수로 확인), 아니면 복사한다 — 그래서 바뀌는 것은 언제나 그 변수 하나다. TS와 결과가 달라지는 곳은 같은 값을 다른 이름도 붙잡을 때뿐이므로 검사기가 그런 경우를 거부한다(`crates/marmot/src/mutation.rs`, 새 코드 MARMOT-E217): (1) 바꾸는 변수의 처음 값(과 다시 묶는 값)은 새 값이어야 한다 — 리터럴, 펼친 복사, 새 배열을 주는 메서드(`map`·`filter`·`slice`·`concat`·`toSorted`·`split` …), 표준 함수, `range`, 그리고 **언제나 새 값을 돌려주는 함수**(모든 `return`이 새 값이거나 새 값만 담는 지역 변수; 모든 함수에 대해 가장 작은 고정점으로 계산해서 자기를 돌려주는 재귀는 넣지 않음). (2) 바꾸는 변수를 다른 곳(변수·레코드·배열·사용자 함수 인자·화살표 함수 결과)에 담은 뒤에는 바꿀 수 없다; 같은 반복문 안에 담기와 바꾸기가 함께 있으면 순서와 상관없이 거부한다(다음 바퀴). 필드 읽기·`length`·표준 함수 인자·기본값 결과는 담기가 아니다. (3) `for (… of xs)` 안에서 `xs`를 바꾸거나, 반복 범위가 읽는 값을 본문에서 바꾸면 E403(TS는 늘어난 배열을 계속 돈다). (4) 매개변수·반복 변수·모듈 값·`class` 값은 바꿀 수 없다(E106, 복사해서 바꾸기를 제안): 부른 쪽이 붙잡은 값이라 TS에선 부른 쪽도 바뀐다. 화살표 함수 안에서 바깥 변수를 바꾸면 E210(지금까지의 다시 묶기 규칙). 두 단계 필드 대입 `q.p.x = …`·`xs[i] += …`·바꾸는 메서드를 값으로 쓰기는 E106으로 남긴다(작게 시작). 고른 이유: 소유권·빌림 검사(Rust)는 하드 제약 4로 넣지 않고, 런타임에 공유를 숨기면 TS와 다른 결과가 조용히 나온다. 지역 변수와 새 값만 보면 검사가 함수 안에서 끝나고 흔한 TS 코드(`const out = []; for … out.push(x); return out;`)는 그대로 받는다. 보수적인 거부의 예: 바꾸기 전에 `const ys = xs; xs = [...xs];`처럼 다시 묶어 떼어 놓아도 담은 뒤의 바꾸기로 거부한다. golden `tests/native/mutation`(Bun과 같은 출력, 남은 힙 값 0), 시험 `local_changes_agree_with_ts`.
- 고칠 코드 + `marmot fix`: `Diagnostic`에 기계가 적용하는 바꾸기 `edit`(자리 + 새 글; 새 글은 글 조각과 원래 소스 조각으로 이뤄져 작성자의 식을 그대로 옮김)를 더했다. 글 출력은 `고치기 (marmot fix): \`a == b\` → \`a === b\``, JSON은 `edit: { line, column, end_line, end_column, text }`. 바꾸기가 있는 오류: `==`·`!=`(연산자만), `var`(함수 안은 `let`, 모듈 맨 위는 `const`), `T | null`·`T | undefined`(→ `Option<T>`, 오류도 하나로 합침), int `/`(→ `toFloat(a) / toFloat(b)`: TS가 계산하는 값; `intDiv`는 다른 수라 제안만), int와 float 섞기(int 쪽 `toFloat`), `String(x)`(→ 템플릿, 둘 다 ToString), TS가 반올림하는 정수 리터럴(→ TS가 읽는 값), `forEach` 문장(→ `for...of`; 배열은 `(x)`, Map은 `(v, k)` → `[k, v]`; 본문에 `return`이 있으면 다음 원소로 가는 뜻이라 내놓지 않음), 두 단계 필드 대입(한 단계 위로 올린 펼침; 더 깊으면 다음 회차가 또 올림), 다른 곳과 같은 값일 수 있는 바꾸는 변수의 처음 값(→ 복사). 원칙: 바꾸기는 TS에서의 뜻을 바꾸지 않는다(바꾸기의 결과는 marmot과 TS에서 같게 돈다). 그래서 매개변수 바꾸기(이름을 새로 지어야 함)는 문구만 둔다. 문자열 `<`는 `str.cmp`를 TS의 `<`·`toSorted()`와 같은 UTF-16 순서로 고친 뒤(검토에서 찾음: 코드 포인트 순서라 U+FFFF 너머 글자와 U+E000–U+FFFF 사이에서 순서가 달랐음) `str.cmp(a, b) < 0`으로 바꾼다. 안전장치: 바꿀 자리 안에 바꾸기가 없는 다른 오류가 있으면 그 바꾸기를 거둔다(검사기가 그 코드를 쓴 그대로 보지 못했을 수 있음 — 예: 낮추기가 버린 값 없는 `return;`이 `forEach` 안에 있을 때). 그 바꾸기가 스스로 푸는 오류(`forEach`의 화살표 함수 자리 E113, 바깥 변수 바꾸기 E210, 식 본문의 대입 E114)는 예외로 적어 둔다. 복합 대입 `x /= y`는 옛 값이 쓰인 글이 아니라 바꾸기를 내놓지 않는다. `marmot fix 파일…`: 바꾸기를 앞에서부터 겹치지 않게 적용하고(겹치면 다음 회차) 다시 검사하기를 바꿀 것이 없을 때까지(최대 20회) 되풀이한 뒤 바뀐 곳 수와 남은 오류를 알린다. 이름을 준 파일만 고친다. LSP 코드 액션은 다음 일. 시험: `crates/marmot-cli/tests/fix_command.rs`(`tests/fix/before.marmot.ts` → `after.marmot.ts`, 두 번째 실행은 0곳), `check_errors.rs`의 `exact_edits_keep_the_ts_meaning`.
- 숫자: 이때는 조용히 다르던 곳이 큰 정수뿐이라고 봤다(뒤의 검토가 더 찾음 — 아래 *검토 지적 해결*). `/`(int끼리)·int와 float 섞기·비트 연산·`**`는 이미 컴파일 오류라 그대로 둔다(오류는 조용한 차이가 아니다; int `/`를 float로 허용하지 않은 이유: int에는 `-0`이 없어 `(0 * -1) / 5`로 시작한 값이 나중에 나누는 수가 되면 TS는 `-Infinity`, marmot은 `Infinity`가 되는 조용한 차이가 생김). 불변식 "모든 `int` 값은 TS 수(double)가 정확히 담는 값": 정수 리터럴(E213, TS가 반올림한 값을 고치기로), `+ - *`·`intDiv` 결과(2^53 밖일 때만 런타임이 판단: 더하기 하나와 비교 하나의 빠른 길, 멈춤 메시지 `int result not exact as a TS number`), `toInt`(`none`), `json.decode`(오류), C 함수가 돌려준 int(멈춤). 2^53 위의 값(예 `2 ** 60`)은 TS처럼 가장 짧은 자리수로 찍는다(`1152921504606847000`) — 템플릿·`toString`·`str.fromInt`·JSON. 64비트 저장은 그대로라 2^60·−2^63 같은 값은 쓸 수 있다. TS는 반올림하지 않고 marmot만 멈추는 곳(예: 2^62 + 2^62는 2^63, 64비트 밖)은 분명한 멈춤이라 남긴다. golden `int64`·`int64Overflow`·`overflow`·`ffiC`, FFI 시험의 `INT64_MAX`를 새 규칙으로 고침.

*검토에서 찾은 버그 넷과 README (사용자 지시 2026-12-13 "4가지와 readme")* — 다른 세션의 읽기 전용 검토가 찾은 것을 Windows에서 실제 프로그램으로 확인하고 고쳤다.
- 필드 65개 넘는 레코드: 검토는 힙 필드 표시가 64비트 한 단어라 65번째 필드가 넘친다고 봤다. 확인해 보니 컴파일러가 62개 넘는 레코드를 "컴파일러 버그"라며 거부하고 있어 메모리 오류는 나지 않았지만, 넓은 JSON·DB 행을 쓸 수 없었다. 고친 것: 64개까지는 머리 단어, 넘으면 필드 뒤에 64개마다 한 단어(런타임 `heap_bit`; JSON 읽기·DB 행·워커 복사도 같은 함수로 만든다). 한도를 오류로 두는 대신 고친 이유: 넓은 행은 실제로 나오고, 고치는 비용이 작다. golden `wideRecord`(Bun과 같음)·`wideRecordCopy`.
- `split("")`·`replaceAll("", t)`·정규식: JS처럼 UTF-16 단위로 동작하게 했다(정규식은 `regress`의 UCS-2 입력 + 패턴의 U+FFFF 너머 글자를 두 단위로 적기 — 플래그 없는 JS와 같음; 그전에는 `/^.$/.test("😀")`가 참이었다). JS가 U+FFFF 너머 글자를 짝 없는 서로게이트 둘로 가르는 경우는 marmot 문자열이 담을 수 없으므로 U+FFFD로 조용히 다르게 두지 않고 실행 중 멈춘다(`would cut '😀' … use str.chars(s)`). `slice` 등 위치로 자르는 함수의 U+FFFD 규칙(기존 문서의 유일한 차이)은 그대로다. golden `stringUnits`(Bun과 같음; `/\😀/` 한 줄은 명세·V8과 같고 Bun의 엔진만 다름).
- `str.cmp`: 코드 포인트 순서에서 TS의 `<`·`toSorted()`와 같은 UTF-16 순서로 바꿨다. 그래서 문자열 `<` 오류의 `str.cmp(a, b) < 0` 바꾸기가 정확해져 `marmot fix`가 적용한다.
- decimal 곱셈: `dec.mul`은 소수 자리를 더하므로(정확한 값) 되풀이하면 38자리를 넘어 멈췄다. 곱셈이 자리를 몰래 자르게 하지 않고(정확함이 decimal의 뜻) `dec.round(d, places)`를 더했다: 반은 0에서 먼 쪽(돈 계산의 흔한 규칙, Python `ROUND_HALF_UP`과 같은 결과), 자리가 모자라면 0을 붙인다. 멈춤 메시지가 `dec.round`를 알려 준다. golden `decimalRound`(Python decimal로 대조).
- README·AGENTS·08: "기본 불변" 대신 실제 보장 "값은 등 뒤에서 바뀌지 않는다"(바뀌는 것은 그 변수 하나, 붙잡은 다른 곳은 그대로), "`int`는 진짜 64비트" 대신 "64비트에 저장, 값은 TS 수가 정확히 담는 것만".

*검토 지적 해결 (사용자 지시 2026-12-14 "검토 지적 만 해결")* — 다른 세션의 검토가 찾은 것을 Windows에서 실제 프로그램으로 하나씩 확인한 뒤 고쳤다. `while`·상호 재귀는 넣지 않았다.
- E217 구멍: `some(xs)`·`ok(xs)`·`unwrapOr(o, xs)`처럼 값을 담아 돌려주는 표준 함수, `[xs, ys].filter(…)`·`[...[xs]]`처럼 리터럴 안에 넣은 뒤의 메서드 결과가 같은 값을 붙잡는데 바꾸기를 받았다(TS 2, marmot 1). 고친 것: 결과 타입이 인자 타입의 값을 담을 수 있으면(배열·Option·Result·Map·레코드·유니온을 따라 내려감) 인자를 붙잡은 것으로 본다. `xs.filter(…)` 결과나 `map.keys(m)`처럼 담을 수 없는 타입은 그대로 받는다.
- `intDiv`: 2^53 위에서 TS `Math.trunc(a / b)`는 두 수를 먼저 double로 반올림하므로 정확한 정수 나눗셈과 달랐다(…663 대 …662). double로 바꿔 나누고 버린다 — 결과는 언제나 TS 수다. 0으로 나누기·`MIN / -1` 멈춤은 그대로.
- 실수 찍기: 17자리째가 정확히 반일 때(`1000000000000000.25`) JS는 짝수 자리(…0.2), Rust는 …0.3. 16자리 이상일 때만 정확한 10진 전개로 반을 가려 JS와 같게 했다(템플릿·`toString`·JSON).
- `for (let i = …; …; i++)`·`range(a, b)`: 2^53 너머로 세면 TS는 같은 값에 멈춰 끝나지 않거나 값을 건너뛴다. `i++` 결과와 `range`의 처음·끝 값을 `int` 결과처럼 검사해 멈춘다.
- `json.decode`의 `int` 자리: TS가 반올림하는 수(9007199254740993)를 반올림한 값으로 돌려줬다 → 오류(`expected an integer TS reads exactly, got … (TS rounds it to …)`).
- `marmot fix`: TS에서 동작이 바뀌는 고치기(E217 복사, 깊은 필드 바꾸기의 안쪽 레코드 새로 만들기)는 고치기에 그 까닭을 달고, `marmot fix`가 적용할 때 `주의: 파일:줄: …`로 알린다.
- 남긴 것: `-0`. `int`는 64비트 정수라 `-0`을 담지 못해 `toFloat(0 * -1)`은 `0`이고, 그 뒤 `1.0 / …`(TS `-Infinity`, marmot `Infinity`)·`Math.atan2`에서만 보인다. 막으려면 모든 `0 * 음수`에서 멈추거나, 실수를 0으로 나눌 때마다 멈추거나, `int` 값에 `-0` 표시를 따로 들고 다녀야 해서 이득보다 비용이 크다. `toFloat` 설명과 한 장 요약 7절에 적었다.
- golden `numberEdges`(node로 대조), `check_errors`·`fix_command` 시험.

*반복문 `while`과 경고 (소유자 결정 2026-12-14, 묶음 1, 2026-12-15)* — Windows에서만 시험.
- 왜: 목표 (1) "AI 에이전트가 코드를 쓰는 언어". AI는 `while`을 늘 쓰므로 거부(옛 E400)하면 처음부터 맞는 코드가 줄어든다. 소유자 결정: 작성자가 무언가를 보여야 하는 규칙은 경고, 오류는 `--strict`에서만.
- 문법·실행: `while (c) { … }`, `do { … } while (c);`, `while (true)`와 `break`·`continue`를 TS와 똑같이(`switch` 안의 `break`는 그 갈래만 끝냄). IR `StmtKind::While { cond, body, do_while }`. 네이티브(`native/func.rs`): `while`은 `for`와 같은 머리·몸통·되돌이 블록(`run_loop`), `do...while`은 몸통부터 들어가고 시험을 되돌이 자리에 두는 `run_do`(`continue`는 시험으로). 살아 있는 값(`native/live.rs`)은 시험 자리에서 되돌이로 고정점을 구하고, `do...while`은 몸통 시작이 들어가는 자리다. 값 의미(E217)는 반복문 안의 바꾸기를 "어느 때든"으로 센다(`for`와 같음). 조건은 TS처럼 매 바퀴 다시 읽으므로 바뀌는 배열을 조건에서 읽어도 결과가 같다(E403 아님).
- 끝남 검사(`crates/marmot/src/loops.rs`, Dafny 반복문 `decreases`·Why3 `variant`·SPARK `Loop_Variant`와 같은 생각, 증명 없음): `int` 측정값이 조건이 참인 동안 0 이상이고, 다시 도는 모든 길(몸통 끝, `continue`)에서 1 이상 줄어야 한다(`break`·`return`은 나감). 측정값은 본문 첫 문장 `decreases(식);`으로 적거나 조건에서 추측한다(`i < n` → `n - i`, `lo <= hi` → `hi - lo + 1`, `xs.length > 0`, 여럿이면 합까지 — Podelski–Rybalchenko 선형 순위 함수의 간단한 근사). 몸통 한 바퀴를 갈래마다(최대 256길) 기호로 따라간다: 각 `int` 변수와 길이를 바퀴 시작 값의 일차식으로 들고, `intDiv`·`%`는 범위 사실이 붙은 모르는 값, `if` 조건은 사실, 안쪽 반복문이 바꾸는 것은 모름. 그래서 `i++`, `x = intDiv(x, 10)`, 이진 탐색(`lo = mid + 1`/`hi = mid`), 일감 목록(`xs.pop()`), `s = s.slice(1)`가 보인다. `do...while`도 같은 검사로 맞다(두 번째 바퀴부터는 조건이 참으로 시작). 측정식과 선형식·함의 검사는 재귀(`decreases.rs`)와 `crates/marmot/src/linear.rs`를 같이 쓴다.
- `while (true)`: 측정값이 필요 없다. 닿는 `break`·`return`이 있으면 통과, 없으면 프로그램이 멈출 때까지 도는 서버 반복으로 보고 받는다(둘 다 경고 없음). 뒤의 코드로 흘러가지 않으므로 E404 검사에서 "끝까지 가지 않음"으로 센다.
- 결과: 보이면 LSP hover(`while`/`do` 글자 위)가 까닭을 말한다(`ends: \`n - i\` is at least 0 …`). 못 보이면 경고 E400과 적을 측정식(`decreases(n - i);`). 읽을 수 없는 `decreases(…)`는 오류(적은 것 자체가 틀림), 본문 첫 문장이 아닌 `decreases`는 E405 오류.
- 경고 전체(`diag.rs`·CLI·LSP): `Diagnostic.warning`. 글 출력 `warning[MARMOT-E400]`, 요약 `no errors (1 warning)`·`2 errors, 1 warning`, JSON `severity`가 `WARNING`/`ERROR`이고 `ok`는 오류가 없으면 참, LSP 심각도 WARNING. 경고는 `check`·`build`·`run`·`test`·`fix`를 실패시키지 않고, 이 명령들의 `--strict`가 모든 경고를 오류로 바꾼다. 경고는 고치기(`edit`) 거두기 판단에 끼지 않는다(반복문 전체에 걸친 경고가 안쪽의 정확한 고치기를 지우지 않게).
- 재귀(E405)도 같은 규칙: 측정값을 못 보이면 경고. 예외로 모든 경로가 자기를 다시 부른 뒤에야 돌아갈 수 있으면(기저 경우 없음: `return f(n - 1);`, `class A { n() { return this.n(); } }`) 끝날 수 없으므로 기본으로 오류다. "반드시 부름"은 안전한 쪽으로만 센다(`&&`·`||`·`?:`의 뒤쪽, 화살표 함수, 반복문 몸통 안의 호출은 안 셈).
- 시험: `check_errors.rs`의 `loops_end_or_warn`(끝남 17개 — 이진 탐색 둘, 일감 목록, `do...while`, 적은 측정값, `while (true)` 셋; 경고 8개; 읽을 수 없는 측정값은 오류)·`recursion_warning_or_error`, `flow.rs`·`linear.rs` 단위 시험, golden `tests/native/whileLoops`(`while`, `do...while`, `while (true)` + `break`, `switch` 안 `break`·`continue`, 중첩 반복문과 `continue`, 지역 배열을 바꾸는 반복문, 이진 탐색, 경고만 나는 Collatz; 누수 0·검사 모드), `crates/marmot-cli/tests/warnings.rs`(종료 코드·`--strict`·JSON·`run`), LSP 시험(경고 심각도·hover).

*TS 문법·타입 열기 (사용자 지시 2026-12-15, 묶음 2a)* — Windows에서만 시험.
- 왜: 목표 (1). AI는 TS 습관(`null`, `?.`, `number`, `interface`, 구조 분해 …)으로 쓰므로 막으면 처음부터 맞는 코드가 줄어든다. 원칙: 받는 문법은 Node와 같은 결과, 다르게 돌 것은 고치기가 달린 오류(하드 제약 4의 "TS처럼 보이는데 다르게 실행되는 것 금지").
- `number`: **JS 수(배정밀도 실수) 그대로** — 검사기 안에서는 `float`와 같은 타입. 정수 리터럴·`.length`·인덱스·`intDiv`는 `int`(정수인 수)이고, `number`와 섞이면 같은 실수로 바뀐다(`toFloat` 자동). `/`는 늘 실수(`1 / 2`는 `0.5`, 옛 E202 "int / int" 없앰), `[1, 2.5]`는 `number[]`, `let s = 0; s += 0.5;`는 `s`를 `number`로 넓힌다. 실수를 인덱스·길이로 쓰는 내장 함수는 ECMAScript ToIntegerOrInfinity로 바꾼다. 이유: `int`(64비트, TS 수가 담는 값만)를 지키면서 TS 코드의 `number`가 TS와 똑같이 돌게 하는 가장 작은 방법. 다른 길(`number`를 `int`로 보기)은 `0.5`에서 결과가 달라진다. 옛 E105("`number` 없음") 없앰.
- `null`과 `undefined`: 런타임 표현은 `Option`과 같지만 **타입은 둘로 나눈다** — `T | null`과 `T | undefined`(= `Option<T>`). 하나로 합치면 `x === null`과 `x === undefined`가 TS와 다른 답을 낼 수 있기 때문이다. 섞어 쓰면 E201과 바꾸는 고치기, `T | null | undefined`는 E101과 `T | undefined`로 바꾸는 고치기. 있음 검사(`=== null`, `!== undefined`, `== null`, `if (x)`, 이른 `return`, `&&`·`||`·`?:`, `let`에 값을 넣은 뒤) 뒤에는 `x`가 값 자체로 좁혀진다. `a ?? b`(오른쪽은 필요할 때만 계산), `??=`, `a?.b`·`a?.m()`·`a?.[i]`·이어진 사슬. 내부적으로 `#nil.*` 표준 호출로 낮춘다.
- 참거짓: 조건 자리에서만 TS 규칙(`0`·`NaN`·`""`·`null`·`undefined`가 거짓). 값 자리의 `a || b`·`a && b`는 TS에서 피연산자 값을 돌려주므로 둘 다 boolean일 때만 받고 나머지는 E204(`??`나 `?:`로). 레코드의 참거짓·`"x" + 레코드`도 E204.
- 그 밖에 연 것: 문자열 + 수·boolean(TS가 쓰는 글로), 문자열 `<`(UTF-16 순서), 비트 연산과 `**`(ToInt32/ToUint32, 런타임 `marmot_bit`), `NaN`·`Infinity`, `interface`와 `extends`(레코드 타입, 필드 합침), 필드가 더 많은 레코드를 적은 자리에 넘기기(구조적 타입, 값은 복사), 문자열·숫자 `enum`(`case E.A:`), 튜플 `[A, B]`(필드 `"0"`·`"1"`의 레코드), `as`(넓히기만; 좁히기는 E110)·`as const`·`satisfies`, 구조 분해(선언·매개변수·화살표 매개변수·`for…of`·`[a, b] = [b, a]`), 선택 속성 `a?: T`, 선택·기본값 매개변수, 맨 위 `const f = (…): R => …`, 함수 안의 함수(바깥 함수의 변수를 쓰면 E113 — 클로저는 2b), `number[]`의 `join`.
- 거부와 고치기: `async`·`await`·`Promise<T>`(E109, `marmot fix`가 지움 — I/O는 동기), 제너레이터(E109), npm `import`(E111, `marmot add`), 확장자 없는 상대 경로(E111, `.marmot.ts`를 붙임), `extends`(E119; `extends Error`는 2b 예외와 함께), `x!`(E110), `xs[i].f`·있을지 모를 값의 필드(E206, `?.` 넣기).
- 오류 코드: E105·E202 없앰(번호는 다시 쓰지 않음), E101·E103·E110·E113 설명을 새 뜻으로.
- 시험: Node 대조 도구 `tests/diff/`(TS 프로그램 7개)와 `crates/marmot-cli/tests/node_diff.rs` — 같은 파일을 Node(`--experimental-transform-types`)와 marmot(보통·`MARMOT_LEAK_CHECK=1`·`MARMOT_RC_CHECK=1`)로 돌려 출력이 같아야 한다. Node에 TS 지원이 없으면 건너뜀. 2b·2c도 같은 도구에 파일을 더한다. 그 밖에 `check_errors.rs`, `syntax.rs` 단위 시험, `tests/fix`(12개 고치기).
- 남긴 것: 클로저·함수 식(2b), 예외·`extends Error`(2b), 남은 내장 함수·서로 부르는 재귀(2c), 숫자 `switch`, 반복문 몸통에서 값을 넣은 `let`의 좁히기, 배열의 구조적 타입(`B[]`를 `A[]` 자리에), `enum`의 거꾸로 찾기(`Level[0]`), `xs[i]`의 타입을 `T | undefined`가 아닌 `T`로 보기.

*클로저와 예외 (사용자 지시 2026-12-15, 묶음 2b)* — Windows에서만 시험. 새 크레이트 없음.
- 클로저: 화살표 함수·함수 식·안쪽 `function`이 바깥 변수를 붙잡고, 값으로 넘기고 돌려받고 레코드 필드에 담을 수 있다. 함수 타입 `(a: T) => R`. **붙잡기는 값 복사**다. TS는 변수 자체를 붙잡으므로, 붙잡은 뒤 그 변수를 바꾸면(대입·`push`·`p.f = v` …) 결과가 달라질 수 있어 **E218**로 거부한다(붙잡기 전에 바꾸는 것은 괜찮음). 그래서 복사와 TS의 결과가 늘 같다. 함수를 담는 재귀 타입은 E406(참조 세기로 고리가 생기지 않게), 함수 값을 `json.encode`에 넘기면 E201.
- 구현: 검사기가 값 자리의 람다를 `FnValue{lambda, captures}`로 바꾸고, 네이티브 앞 단계(`closures::lift`)가 람다를 맨 위 함수 `바깥@n`으로 끌어올려 붙잡은 값은 레코드 `[#code, #c0000…]`에 담는다. 부르기는 간접 호출(`Apply`). 붙잡지 않는 안쪽 `function`은 예전처럼 `바깥$이름` 함수. 표준 고차 함수에 넘긴 이름(`xs.map(f)`)은 TS처럼 인자를 다 넘기도록 `(e0, e1) => f(e0)` 꼴로 감싼다.
- 예외: `throw`·`try`/`catch`/`finally`·`class X extends Error`·`instanceof`·`new Error(msg)`·`e.message`·`e.name`. 던질 수 있는 값은 `Error`와 그 하위 클래스뿐(문자열 등을 던지면 E201 — Node는 아무 값이나 던지지만 받는 쪽 타입을 정할 수 없어서). `catch (e)`의 `e`는 `Error`, `instanceof`로 좁힌다. `catch (e: unknown)` 같은 표시는 E110(고치기: 지움). 오류 클래스는 메서드 없이 필드와 생성자(`super(...)`로 시작)만(E119). 표준 모듈 `<std>`에 `Error` 클래스가 있고, 예외를 쓰는 프로그램에만 붙는다. 오류 클래스 값은 레코드 + 숨은 필드 `#class`(클래스 이름), 클래스 타입은 하위 클래스들의 합.
- 런타임: 스레드마다 예외 칸 하나(`marmot_throw`, `marmot_exc_pending`, `marmot_exc_take`). 던질 수 있는 함수(고정점 분석)를 부른 뒤마다 칸을 보고, 있으면 쥔 값을 놓고 `catch` 블록으로 가거나 함수에서 0을 돌려준다. 이를 위해 호출 전에 식을 ANF로 풀어(`errors::normalize`) 계산 순서를 TS와 같게 둔다. 되감기 라이브러리(풀기 표·`setjmp`)는 쓰지 않음 — Cranelift와 Perceus의 참조 세기 정리를 그대로 쓰는 가장 단순한 길. 잡히지 않은 예외는 stderr `marmot: uncaught exception: Name: message`, 종료 코드 1(Node도 1). 시험은 FAIL, 서버는 500과 DB 되돌림, 워커는 오류.
- `finally`는 `catch (#finally) { C; throw #finally; }` + 뒤의 `C`로 풀어 쓴다. `finally`가 있는 `try` 밖으로 나가는 `return`·`break`·`continue`는 E102(2c 후보). 던질 수 있는 콜백을 인라인으로 도는 표준 함수(`map`·`filter`·`??` 오른쪽 …)에 넘기면 E102.
- 시험: `tests/diff/`의 `closures`·`exceptions`·`exceptions-flow`·`uncaught`(Node와 출력·종료 코드 비교, 누수·검사 모드), golden `tests/native/closures`·`tests/native/exceptions`, `check_errors.rs`의 `closures_capture_like_ts`·`exceptions_are_errors`.
- 남긴 것(2c): 던지는 콜백을 받는 표준 함수, `finally`를 건너뛰는 `return`·`break`, 오류 클래스의 메서드·`toString`·`stack`·`cause`, 던질 수 있는 조건의 `do...while`, 붙잡기 없는 `const` 클로저의 직접 호출 최적화, 이름 붙은 함수 식, 남은 내장 함수·서로 부르는 재귀.

*TS 호환 세션: `for`·`xs[i]`·`JSON.stringify` (사용자 지시 2026-12-15, AI 7과제 시험 전 마찰 줄이기)* — 규칙은 그대로: 받아들인 TS 문법은 Node와 같은 결과, 달라질 것은 한 줄 고침이 있는 컴파일 오류.
- `for (init; test; update)`: 식은 무엇이든. 구문 단계(`syntax.rs` `for_stmt`)가 `if (true) { init; while (test) { body; update } }`로 풀어 쓴다(바깥 `if`는 `init`이 만든 이름의 범위). `continue`는 이 반복문의 것마다 `update`를 앞에 붙여 TS처럼 갱신을 거치게 한다; `finally`가 있는 `try` 안의 `continue`는 E402로 거부(TS는 `finally`가 갱신보다 먼저). `for (let i = a; i < b; i++)`(또는 `i += 1`)만 `ForRange`로 남기고, 검사기 `lower_range_loop`가 시작이 `number`(소수)이거나 본문이 `i`나 끝 식이 읽는 것을 바꾸면 일반 꼴로 되돌린다(E403 "반복 범위" 규칙은 없어짐: TS가 매 바퀴 끝을 다시 읽는 것을 일반 꼴이 그대로 한다). 끝 식의 `xs.length`는 본문이 `xs[i] = v`로만 바꾸고 그 자리가 반복 범위 안임이 증명되면 고정된 것으로 본다. 종료 검사는 `while`의 것 그대로(`i *= 2`·`i /= 2`처럼 못 보이는 모양은 경고 E400).
- `xs[i]`: 반복문들(`ForRange`)의 사실 `시작 <= i`, `i < 끝`에서 `0 <= 위치 < xs.length`가 선형으로 따라 나오면(`linear::provable`, `check/index.rs`) 원소 그대로(`#arr.get`), 아니면 `Option<T>`. `Option<int|float>`이 산술·`<` 비교의 피연산자가 되면 `is(x) ? value(x) : NaN`(float), 조건에서는 `is(x) && 참거짓(value(x))`, `===`/`!==`는 `undefined`끼리만 같음. 모두 식을 두 번 읽으므로 호출 없는 식(`pure`)에만 적용. `grid[r][c]`처럼 행이 없을 수 있는 읽기는 TS가 `TypeError`를 던지는 자리라 런타임이 같은 글로 멈춘다(`#arr.row`, 종료 코드 101, 잡을 수 없음 — TS는 `catch`로 잡을 수 있으니 이것이 남은 차이). `xs[i] += v`·`xs[i]++`는 `xs[i] = xs[i] + v`(위치에 호출이 없을 때).
- `JSON.stringify(v, null, space?)`: Node와 같은 출력. 키 순서는 객체 리터럴에서 읽는다(정수 같은 키 먼저, 나머지는 쓴 순서; `check/json_out.rs`가 값 모양 설명 문자열을 만들고 `marmot-rt/src/stringify.rs`가 찍는다). `undefined`는 객체에서 생략·배열에서 `null`, NaN/Infinity는 `null`, `space` 지원. 레코드는 키 순서가 없어 매개변수·변수의 2키 이상 레코드, 스프레드, `Map`, 최상위 `undefined` 값, replacer는 E108(리터럴로 쓰거나 `json.encode`). 바뀌지 않는 `const` 리터럴은 그 순서를 따른다. 시험: `tests/diff/json-stringify`, `tests/native/json-stringify`.
- 시험: `tests/diff/for-loops.marmot.ts`, `tests/diff/index-reads.marmot.ts`(Node와 같은 출력), `tests/perf/programs/numeric.marmot.ts`는 자연스러운 TS 꼴(`i <= n`, `j += i`, `if (flags[i])`).

*효과 추론과 패키지 권한 (소유자 결정 2026-12-15, 묶음 3)* — Windows에서만 시험. 새 크레이트: `serde_json`을 컴파일러에도(이미 쓰던 것), 런타임에 `fastrand`(시험용 시드 난수).
- 목표: 컴파일러가 함수마다 바깥에 하는 일(파일·네트워크·시계·난수·환경 변수·다른 프로그램·C 함수·DB)을 스스로 알아내고, 패키지가 허락받지 않은 일은 컴파일 때 거부한다. 소스에 효과 표시 없음(`throws`·`!{FileSystem}` 없음), 런타임 샌드박스 없음.
- **능력과 추론의 관계(내가 고른 것):** 능력 매개변수는 그대로 "할 수 있는 권한"(객체 능력)이고, 추론은 "실제로 하는 일"을 더 잘게 본다(읽기/쓰기, 어느 경로·호스트·이름). 능력 없이는 효과를 낼 방법이 없으므로(전역 I/O 없음) 모든 효과는 능력 메서드 호출이나 C 함수 호출에서 시작한다 — 그래서 추론이 단순하고 건전하다. 3.3.6절의 "시그니처만 보면 부작용이 다 보인다"는 이제 `marmot check --effects`와 LSP hover가 맡는다: 능력을 받기만 하고 안 쓰는 함수는 `(pure)`.
- **클로저가 능력을 붙잡을 수 있게 함(E301 일부 풀기):** 소유자 결정 "효과는 클로저와 고차 호출을 따라 흐른다"는 함수 값이 효과를 낼 수 있어야 의미가 있다. 전에는 함수 값이 능력을 붙잡으면 E301, 화살표 함수의 능력 매개변수는 E302라 함수 값은 아무 효과도 못 냈다. 이제 붙잡기는 허용(TS 습관 그대로 `(msg) => log.info(msg)`), 능력을 변수·레코드·배열에 담기·돌려주기는 여전히 E301.
- **추론(Koka식, Leijen 2014 "row-polymorphic effect types"의 생각을 표시 없이):** 함수 효과 = 몸통이 하는 일 + 부르는 함수의 효과, 호출 그래프에 고정점. 함수 타입 매개변수는 효과 변수: `each(xs, f): calls f`, 부르는 곳에서 넘긴 화살표 함수의 효과로 채운다(효과 다형성, 패키지의 고차 함수는 콜백의 효과에 권한이 필요 없음). 따라갈 수 없는 함수 값(레코드·배열에서 꺼냄, 돌려받음)은 "프로그램 안의 같은 매개변수 개수의 모든 함수 값"으로 묶는다 — 프로그램은 닫혀 있고(모든 파일·패키지를 함께 컴파일) 함수 타입은 매개변수 개수가 같아야 맞으므로 건전하다. 모듈 상수 속 화살표 함수도 포함.
- **인자 추적:** 경로·URL·이름은 글자 조각(리터럴 / 매개변수 i / 알 수 없음)으로 가진다. 매개변수 조각은 부르는 곳에서 채운다(`load(fs, name): read "data/${name}"` → `main`에서 `read "data/a.json"`). 템플릿·`+`·`const` 문자열·모듈 상수·`?:`(대안 여럿, 16개 넘으면 모름). 재귀 묶음 안의 호출에서만 넓힌다(`${dir}/sub` → `${dir}/*`, 첫 `/`까지 남김) — 처음엔 전역 넓히기(60회)였는데 재귀 하나가 프로그램 전체 정밀도를 지워서 바꿈.
- **권한(Deno 이름, 컴파일 때):** `marmot.json`의 `"permissions"`: `read`·`write`(폴더/파일, 경로 조각 단위로 덮음 — `"data"`는 `database.txt`를 덮지 않음), `net`(`host`·`host:port`, 스킴과 호스트(권한부)가 끝까지 알려져야), `env`·`run`·`ffi`(정확한 이름), `clock`·`rand`·`db`(true만, Deno에 없는 marmot 것), `log`는 권한 없음(Deno의 console처럼 자기 stderr). `true`=전부, 목록=좁힘, 없거나 false=없음. `marmot.json`이 있는데 `"permissions"`가 없으면 아무것도 허락 안 함(Deno 기본값). `marmot.json`이 없으면 검사 안 함(파일 하나짜리 스크립트; 기존 golden 그대로). 앞이 알려진 경로(`` `data/${x}` ``)는 런타임이 `..`·절대 경로를 `OUTSIDE_ROOT`로 거부하므로 `data` 안에 머문다 — 그래서 목록 권한으로 덮을 수 있다.
- **패키지:** 권한은 프로젝트의 `marmot.json`에만(`"permissions": { "packages": { "이름": {…} } }`; 패키지 자기 `marmot.json`은 스스로 권한을 못 줌). 효과는 프로젝트와, 인자가 정해지기 전에 거쳐 간 모든 패키지의 권한이 필요하다(패키지 함수 `readAll(fs, path)`는 그 패키지에 `read`가 필요). 콜백 효과는 콜백을 쓴 쪽의 것.
- **E304:** 효과를 내는 자리(가장 깊은 연산 자리 우선)에서, (패키지, 권한, 값)마다 하나. 고치기는 `marmot.json` 전체를 고친 글 하나(빠진 권한을 한꺼번에, 볼 수 있는 만큼 좁게, 키는 코드 포인트 순 — `marmot add`와 같은 모양) → 모든 E304가 같은 고치기라 `marmot fix`가 한 번에 적용. `Edit.other_file`(진단의 파일이 아닌 파일을 고침; JSON 출력에 `file`). 검사는 오류 없는 프로그램에만(오류가 있으면 효과가 추측이 됨).
- **C 함수:** 유일하게 선언이 필요한 곳 — `declare function f(ffi: Ffi, fs: Fs, …)`처럼 `ffi` 뒤의 능력 매개변수가 C가 하는 일을 선언한다(C에 넘기지 않음). 효과는 `ffi "f"` + 그 능력의 모든 일(범위 없음). 새 문법 없이 TS 그대로라 고름.
- **시험의 가짜 시계·난수(Jest 가짜 타이머·고정 시드):** 시험 함수는 `db`·`clock`·`rand`를 받을 수 있다. 시험에 넘기는 능력 값은 1(보통은 0): 런타임이 1이면 시계는 1767225600000(2026-01-01T00:00:00Z)에 멈춰 있고, 난수는 고정 시드(`fastrand`, 시험마다 새 프로세스라 매번 같은 값), `uuidV7`은 같은 밀리초에서도 만든 순서로 정렬되게 세는 값을 넣는다. 시험 파일은 권한 검사에서 뺀다(능력이 가짜); 시험이 부르는 함수는 그 함수대로 검사된다.
- **새 능력:** 환경 변수·프로세스가 목록에 있으나 할 방법이 없었다(`process`는 E300). `env: Env`(`env.get(name): string | undefined`), `proc: Proc`(`proc.run(cmd, args): Result<ProcOutput, ProcError>`, 셸 없음, 입력 없음). golden `tests/native/envProc`(달리기에 `env` 필드).
- 알려진 한계: 리다이렉트는 서버가 고르므로 검사 밖(문서에 적음), 심볼릭 링크·대소문자 다른 경로는 보수적(다르게 봄), 레코드 필드의 문자열(`this.dir`)은 모름, `log`는 권한 없음, 권한 검사는 패키지 단위(함수 단위 아님), `--strict`와 무관(오류).
- 시험: `crates/marmot/tests/effects.rs`(추론·흐름·재귀·C·권한 범위·패키지·시험 파일·잘못된 설정), `fix_command.rs` `marmot_fix_adds_missing_permissions_to_marmot_json`, `test_command.rs`(가짜), `lsp.rs`(hover의 effects), golden `capClosures`·`envProc`, `rules_sync`(오류 쪽의 `json marmot.json` 블록을 권한으로 써서 예를 검사), `apps/todo-api/marmot.json`(`todo_api.rs`가 권한 검사를 거쳐 돈다).

*성능 기초 (사용자 지시 2026-12-16, 묶음 4)* — Windows에서만 시험. 새 크레이트: 런타임에 `mimalloc`(MIT). 원칙은 그대로: 받아들인 TS 코드의 뜻은 바뀌지 않고, 빠르게 하는 것은 모두 증명된 자리에서만.
- **할당기 mimalloc:** 런타임 전역 할당기(`#[global_allocator]`, 시험·miri 빌드는 제외). 작은 레코드·문자열을 많이 만들고 버리는 Perceus 모양에 맞고, Rust 표준 할당기 위에 얇게 붙는다. Windows 링크에 `psapi`·`shell32`·`user32` 추가.
- **배열 읽기·쓰기·추가를 기계어 안에서(인라인):** 배열 객체의 벡터를 `#[repr(C)] RVec {ptr, len, cap}`으로 고정해 컴파일러가 워드 2–4를 직접 읽는다(`rt_tests::rc_layout_matches_the_compiler`가 배치를 지킴). 증명된 위치 읽기는 범위 검사 없이 load 하나, `xs[i] = v`·`push`는 혼자 쥐고(강한 참조 수 1) 범위 안·자리가 있으면 store 하나, 아니면 런타임. `xs[i]`를 바로 `?? d`·`=== undefined`·값으로 쓰면 `Option` 레코드 없이 범위 검사 하나. `none()`은 스레드마다 하나를 함께 쓴다.
- **참조 세기 인라인:** `dup`은 불멸 비트를 보고 강한 수 +1, `drop`은 1보다 크면 -1, 아니면 런타임(해제). 검사 모드(`POISON` 꼬리표)는 차가운 경로로 런타임에. 레코드는 할당 한 번(`Rc<[i64]>`를 한 번에 만듦).
- **넘침 검사 없애기(구간 분석, 새 문법 없음):** 네이티브 앞 단계에서 `int` 지역 변수마다 구간을 들고 다닌다(`native/func/ranges.rs`): 상수, `for` 범위, `while` 조건(`<`,`<=`,`>`,`>=`와 `&&`), 단조 카운터(`n = n ± d`, d≥0), 분기 합치기. `a + b`·`a - b`·`a * b`의 결과 구간이 ±2^53 안이면 넘침·정확성 검사 없이 기계 명령 하나. 반복문 안에서 바뀌는 변수는 들어갈 때 잊는다(단조 카운터만 시작값으로 한쪽을 남김). `int`가 2^53 넘는 정확한 double을 가질 수 있어 구간 밖은 늘 i64 전체로 본다(골든 `numberEdges`가 잡은 실수).
- **`flags[j]` 되돌림 고침:** `numeric`이 1511→2173ms로 느려진 원인(증명 안 된 `flags[j]`가 `Option` 경로)을 위 인라인 범위 검사 융합이 없앤다(`if (flags[j])`는 레코드 없이 검사 하나 + load 하나).
- **타입 배열(TS 그대로):** `Int8Array`…`Float64Array` 9종(`BigInt64Array`는 `bigint`가 없어 제외). 새 타입 `Ty::Typed(종류)`, 런타임 `TaObj {tag, kind, ptr, len, words}`(원소를 꽉 채워 저장, 배열과 같은 워드에 ptr·len이라 `length`·범위 검사를 같은 코드로). 정수 종류의 원소는 `int`, Float32/64는 `number`. 쓰기는 ECMAScript 변환(ToInt8…ToUint32 감기, Uint8Clamped 짝수 반올림·자르기, Float32는 `fround`, NaN→0), 범위 밖 쓰기는 아무 일 없음, 범위 밖 읽기는 `undefined`. 읽기·쓰기는 종류별 load/store 하나(`sload8`…, `fpromote`/`fdemote`), `number`를 정수 종류에 쓸 때만 런타임 변환. 값 의미론은 배열과 같다(바꾸면 그때 복사, 다른 이름이 쥔 것을 바꾸면 E217, 매개변수는 E106). 메모리를 나누는 `subarray`·`buffer`·`DataView`와 콜백 메서드(`map` …), `sort(cmp)`는 E205 + 고침(`slice`, `K.from([...t].map(f))`); `===`·템플릿·`JSON.stringify`·`equals`·`json.encode`·Map 키는 거부 + 고침(`[...t]`). 지나가며 고친 것: `new Map<K, V>()`의 타입 인자가 키 규칙 검사를 안 거치던 구멍(`new Map<int[], int>()`가 통과했음).
- **SIMD(TS 모양, 새 문법 없음):** marmot 이름공간 `simd`(함수만): `add/sub/mul/div/minimum/maximum/scale`은 새 타입 배열, `sum/dot/amin/amax`는 `number`. 각각 원소별 TS 반복문과 정확히 같은 값 — 덧셈 순서는 고정된 4줄(`i % 4`)로 정해 기계와 상관없이 같은 결과(부동소수점 덧셈은 결합 법칙이 없으므로 순서를 규칙에 넣음). 런타임은 원소마다 호출·변환이 없는 평범한 반복문이라 Rust 컴파일러가 벡터 명령으로 바꿀 수 있다. 직접 SIMD 내장 함수(`std::arch`)는 쓰지 않음 — 결과 순서를 정한 것으로 충분하고 대상 5개에 이식성.
- **FFI:** `declare function f(ffi: Ffi, p: Float64Array, n: int): float;` — 타입 배열 매개변수는 원소 포인터(`const double*` …)로, 호출 동안만 유효, C는 읽기만(쓰면 값을 함께 쥔 다른 이름이 바뀜 — 문서에 적음). 효과 선언은 묶음 3 그대로.
- 숫자(`tests/perf`, 같은 기계·같은 때, 중앙값 ms, 묶음 전→후): strings 460→214, sort 315→276, counting 314→254, recursion 1519→782, numeric 5504→282. 세 출력(marmot·Node·Go) 모두 같음.
- 시험: `tests/diff/array-fast-paths`·`int-ranges`·`typed-arrays`(Node와 같은 출력), golden `tests/native/simd`, `tests/ffi/edges`(타입 배열 포인터), `check_errors.rs` `typed_arrays_refuse_what_differs`, 런타임 `rc_layout_matches_the_compiler`·`none_is_shared_and_never_unique`.
- 남긴 것(묶음 5 이후): `T | null`·`Option`을 레코드 없이(널 포인터) — `recursion`(트리)의 남은 시간 대부분이 노드마다 `some` 레코드; Perceus 빌림 추론; 코드 생성 단계의 기호 범위 검사 제거(`i < xs.length` 사실); 타입 배열 콜백 메서드·`subarray` 뷰; C가 쓰는 버퍼; 레코드 256필드 이상에서 불멸 비트와 겹치는 문제(전부터 있던 것).

#### 행렬 곱과 텐서 모양 (묶음 5b, 2026-12-16, 사용자 지시)

목표 2(AI 소프트웨어)를 위해, 목표 1(TS 문법, TS와 같은 결과, 다르게 도는 것은 고치기가 달린 오류)을 깨지 않고 넣었다. 새 문법 없음: 타입 안의 숫자 튜플과 평범한 호출뿐이다.

- **행렬 곱 `simd.matmul(a, b, m, k, n)` (고른 것):** 라이브러리가 아니라 **정해진 순서의 커널을 직접** 두었다. 이유: `gemm`·`matrixmultiply`·`faer`는 모두 곱셈-덧셈 융합(FMA)·블록 순서로 합계를 다시 짜서 마지막 비트가 TS 3중 반복문과 다르고, 같은 크레이트 안에서도 CPU(AVX2/AVX-512)마다 다르다(512×512에서 `gemm`과 `matrixmultiply`가 서로도 다른 값). "받아들인 TS는 Node와 같은 결과"(목표 1)와 "같은 입력은 같은 출력"을 지키려면 원소마다 `p` 오름차순 `s += a*b`(융합 없음)여야 한다. 그 순서를 지키면서 빠르게: 4×8 레지스터 타일(`b` 행을 네 행의 `a`가 함께 씀)을 모든 `p`에 걸쳐 계산하고 `pulp`(검증된 CPU별 SIMD 디스패치, `gemm`도 이걸 씀)로 AVX2 등으로 컴파일 — 폭이 넓어져도 산술은 같다(Rust는 `x*y+z`를 융합하지 않음). `Float32Array`는 doubles로 합해 저장 때 한 번 반올림. 측정(같은 기계, 512³, Rust 독립 측정): 직접 3중 반복문 1065 ms, 이 커널 39 ms(pulp 없이 55 ms), `gemm` 단일 스레드 13.7 ms, `matrixmultiply` 16.4 ms(둘 다 결과가 다름). 그래서 `simd.matmulFast`(같은 모양, `gemm` 크레이트, 병렬 없음)를 **따로 이름**으로 내놓았다: marmot 안에서 약 2배 빠르지만 마지막 비트는 CPU에 따라 다르다고 문서에 적음. AGENTS.md 2번의 "직접 알고리즘을 쓰지 말라"와는 — 이 커널은 순서 보장이 목적인 20줄 반복문이고, 속도는 검증된 크레이트(`pulp`, `gemm`)가 낸다.
- **텐서 모양:** `Tensor<[R, C]>` = 레코드 `{ data: Float64Array; shape: int[] }`에 크기를 타입으로 붙인 것(런타임에는 `shape`뿐). 크기는 숫자 리터럴(`784`), 타입 매개변수(`N`, `extends number`만 허용 — TS가 요구하는 모양), `number`(실행 때만 아는 크기). 구현은 새 검사기 규칙이 아니라 기존 제네릭 단일화: 크기를 `Ty::StrLit("\u{1}784")`(소스에 쓸 수 없는 접두사)로 담아 `Tensor<[M, K]> × Tensor<[K, N]>`의 `K`가 같아야 한다. `tensor.*` 함수는 마르못 소스로 쓴 내장 모듈(`crates/marmot/src/tensor_prelude.marmot.ts`, `Error` 내장 모듈과 같은 방식으로 프로그램이 `tensor.`/`Tensor<`를 말할 때만 붙음)이라 효과 추론·네이티브 코드 생성·누수 검사가 그대로 적용된다. `tensor.zeros(2, 3)`처럼 리터럴 인자가 크기가 되고, 변수 크기는 `number`.
- **모양이 안 맞으면 `MARMOT-E220`:** 어느 인자의 몇 번째 축이 다른지 말하고, 뒤집으면 맞는 2차원이면 `tensor.transpose(…)` 고치기(TS 동작이 바뀐다는 주의 표시). `number` 크기가 고정 크기 자리로 들어가면 컴파일러가 실행 때 검사(`tensor$check`)를 끼워 넣는다(실행 때 좁히기); 이름 `N` 자리에는 못 들어감(오류). 레코드 리터럴은 `Tensor`가 아니다(내장 모듈만 만듦 — 크기는 그 함수들이 지키는 주장). 별칭 `type Img = Tensor<[28, 28]>` 가능.
- **안 한 것(이득이 줄어서 멈춤):** `if (x.shape[0] === 784)`로 좁히기(값에 따라 달라지는 타입이 필요한데 위의 매개변수 타입·`number` 검사가 같은 일을 함), 3차원 이상 곱·방송·`reshape`·뷰(값은 공유 안 함), `Tensor<[N + 1, 3]>` 같은 식, 정수·`Float32Array` 텐서(타입 배열에 `simd.matmul`).
- 시험: `crates/marmot/tests/tensor_shapes.rs`(정확한 오류 문구), `tests/diff/matmul`(Node와 같은 비트 + 프로그램 안 3중 반복문과 같은 비트)·`tests/diff/tensor`(Node `driver.mjs`의 같은 함수들), golden `matmul`·`tensorShapes`, 오류 페이지 `docs/errors/E220.md`(`marmot explain E220`).
- 성능(`tests/perf`, Go 포함, 중앙값 ms): matmul 512³×3 marmot 197 / Node 1647 / Go 487, mlp(256×784→512→10 순전파×4) 234 / 1718 / 473, 출력 모두 같음.

#### 런타임 오류 메시지: 값과 호출 경로 (묶음 6, 2026-12-16, 사용자 지시)

목표 1(AI 에이전트가 메시지만 보고 고친다)을 위해. 새 문법·새 오류 코드 없음, 종료 코드 그대로(멈춤 101, 잡히지 않은 예외 1).

- **호출 경로 (고른 것):** 평범한 호출에는 아무것도 더하지 않고, 멈추거나 `throw`할 때만 스택을 훑는다. 컴파일러는 모든 명령에 원본 위치(`set_srcloc`)를 달고, 함수마다 (주소, 크기, 이름, 코드 오프셋→줄:열) 표를 데이터로 쓴다(`native/frames.rs`); 프로그램이 시작할 때 `marmot_set_frames`로 런타임에 넘긴다. 실패 때 런타임(`marmot-rt/src/frames.rs`)이 스택 낱말을 위로 훑어 "컴파일된 함수 안 + 바로 앞이 call 명령"인 반환 주소를 모으고 표에서 `함수 (파일:줄:열)`을 찾는다.
- **왜 프레임 포인터가 아닌가:** 먼저 `preserve_frame_pointers` + `force-frame-pointers`로 rbp 사슬을 따라가 봤다. Windows x64의 Rust 프레임은 rbp가 프레임 가운데를 가리킬 수 있어(`lea rbp,[rsp+N]`, 큰 프레임은 사슬이 끊김) 런타임 함수를 거치면 길이 끊겼다(정렬 콜백·큰 지역 변수). 스택 훑기는 프레임 모양을 가정하지 않고, 모든 함수 호출 비용이 0이며(레지스터 하나도 안 씀), `sort` 콜백 같은 런타임 사이 프레임도 그대로 건너뛴다. 대가: 낡은 스택 낱말이 우연히 "call 바로 뒤 주소"로 보일 수 있다(드묾, 줄 하나가 더 나올 뿐 읽기는 스레드 스택 안에서만). 그림자 스택(호출마다 push/pop)은 재귀 `fib`에 바로 비용이 붙어 버렸다.
- **이어붙이기:** 보이는 프레임은 열 개(V8 `stackTraceLimit`와 같음), 더 있으면 `    ...`. 표준 라이브러리 프레임(`Error` 생성자, 텐서 점검)은 숨김. 클로저는 `바깥함수.<anonymous>`, 메서드는 `클래스.메서드`. `throw`는 던지는 자리의 반환 주소 열한 개만 스레드별로 담고(문자열 만들기는 보고할 때만), 다시 던지면 다시 던진 자리가 나온다(Node는 처음 `Error`를 만든 자리 — 값에 `stack`이 없어서 다름).
- **값 넣기:** `marmot_panic(code, a, b)`가 피연산자를 받는다(`int overflow: 4611686018427387904 + 4611686018427387904 …`, `division by zero: intDiv(100, 0)`, `remainder by zero: 7 % 0`, 정확하지 않은 `int` 결과의 값). 인덱스·길이(`with`, `xs[i][j]`), `toFixed`·`repeat`·기수의 받은 값, 십진수 연산의 두 피연산자, 타입 배열의 `with`·`set`, 테이블 행 JSON을 메시지에 넣었다. `json.decode`는 이미 경로·기대·실제를 말한다.
- **바로잡은 것:** `main(): int`·`main(): boolean`에서 잡히지 않은 예외가 아무 말 없이 `0`을 찍고 종료 코드 0으로 끝나던 문제(`marmot_print_int`가 이제 예외를 먼저 보고, 종료 코드 1). 스택 넘침 메시지(Windows)에도 가장 안쪽 열 프레임. 워커·HTTP 핸들러가 죽으면 같은 줄들이 stderr에 나온다(응답·`worker crashed:` 값은 그대로 한 줄 이유).
- **안 한 것:** 프로그램이 읽는 `error.stack`(오류 값에 필드를 더하면 모든 `new Error` 값이 커진다 — 필요하면 따로 정한다), Linux·macOS의 스택 넘침 메시지(OS 신호, 이전과 같음), `Map`/배열 일반 읽기(`xs[i]`는 `undefined`라 멈추지 않음), 맨 위 `main` 아래의 런타임 프레임, 다른 OS에서의 시험(Windows만; 호출 명령 판별은 x86-64와 aarch64를 코드로 넣었다).

#### 반복문 범위 검사 제거와 작은 기능 셋 (묶음 13, 2026-12-17, 사용자 지시)

목표 1·2 모두. 새 문법·새 오류 코드 없음.

- **반복문 두 벌 만들기 (고른 것):** Go의 prove/BCE, LLVM IRCE, V8 TurboFan, Static Hermes를 보고 LLVM IRCE 방식(반복문 앞에서 한 번 조건을 보고 빠른 벌·검사하는 벌 중 하나로 간다)을 골랐다. 이유: 마르못의 배열은 반복문 안에서 `push`·대입으로 바뀔 수 있고 공유(`strong > 1`)·꾸러미(PACKED)·재사용 표시까지 매번 읽었는데, 이것들을 반복문 앞에서 한 번만 보면 빠른 벌 안에서는 길이·자료 포인터를 레지스터에 올려 두고(`hoist`) 인덱스 검사·고유 검사·꼴 검사를 모두 뺄 수 있다. Go처럼 증명만으로 지우면 `i < n`(n이 배열 길이가 아닌 수)인 흔한 꼴을 못 지운다. 대상: `for (i = s; i < e; i++)`와 `while (i < e) { … i++ }`(`<=`, `>`, `>=` 꼴 포함, 계수기가 줄지 않을 때만). 조건: `s ≥ 0`과 배열마다 `e ≤ length`(또는 `<`). 쓰기가 있으면 고유·재사용 표시 0도 본다. 배열을 클로저가 말하거나 다른 위치로 읽거나 다른 방식으로 쓰면 그 배열은 빼고, 빠른 벌과 느린 벌의 소유(`held`)가 같은지 컴파일러가 확인한다(다르면 내부 오류). 일반 배열·타입 배열·`BitSet`·꾸러미 불리언 배열 모두. `BitSet.get/set`은 런타임 호출 없이 컴파일된 코드 안에서 직접 낱말을 읽고 쓴다.
- **채우기 `<=`:** `for (let i = a; i <= b; i++) xs.push(c)`도 `#arr.pushN`이 된다(전에는 `<`만).
- **실수 계산의 왕복 제거:** 실수 값을 정수 레지스터에 담았다 꺼내는 `bitcast` 짝을 지운다(`unbitcast`), 실수 원소는 바로 F64로 읽고 쓴다. 반복문을 넘는 실수 변수 자체를 F64 변수로 바꾸는 것은 고칠 곳(~38곳)이 많아 남겨 둠.
- **`for...of`로 `VecDeque`·`BTreeMap`·`BinaryHeap`:** 반복문 시작 때 배열 사본을 만든다(TS의 `Map`/`Set`과 같이 반복 중 바뀌어도 시작 때 모습). `VecDeque`는 앞에서 뒤로, `BTreeMap`은 키 순서로 `[key, value]` 튜플, `BinaryHeap`은 꺼내는 순서(높은 우선순위 먼저)로 `[priority, item]` — Rust `iter()`의 정해지지 않은 순서를 쓰지 않는다. 덕분에 2-튜플 배열의 `for (const [a, b] of pairs)`도 된다.
- **`paths.joinPath(a, ...parts)`:** 인자 하나 이상, 왼쪽부터 Rust `Path::join`을 차례로(뒤 인자가 절대 경로면 앞을 버림 — 이전 2인자와 같은 규칙).
- **레코드 → JSON 글: `json.toString(value)` (고른 것):** `JSON.stringify(record)`는 그대로 E108. Node는 객체가 만들어진 순서로 필드를 쓰는데, 레코드 변수는 어디서 만들어졌는지(어느 순서인지) 컴파일러가 늘 알 수 없어 "Node와 똑같은 결과"를 지킬 수 없기 때문이다. `json.toString`/`toStringPretty`가 이제 `Json`뿐 아니라 아무 데이터 값(레코드·배열·맵)을 받는다 — `json.toWriter`가 이미 하던 것과 같은 길(`json.encode` 후 글로). E108·E204의 고치기도 `json.toString(value)`로 바꿨다. 남은 것: `Option` 필드는 전처럼 `{"kind":"none"}`으로 쓰임(전부터).
- **런타임 버그 고침:** `marmot_arr_push_n`(채우기)이 꾸러미 `boolean[]`(원소당 1바이트)을 낱말(8바이트)로 풀어 버렸다. 처음 release 측정에서 `numeric`이 느려져(새 `<=` 채우기가 이 길을 타게 됨) 찾았다.
- **측정 (`tests/perf/README.md` 묶음 13, x Go 중앙값):** numeric 1.86 → 1.22, bitsieve 1.53 → 1.17, wktransfer 2.02 → 1.20, fill 2.88 → 0.60, boolsieve 1.61 → 1.12. 반복문이 없는 프로그램은 잡음 안.
- 시험: `tests/diff/loop-bounds`(빠른 벌·느린 벌 양쪽, 예외, 쓰기, 타입 배열, `BitSet`, 꾸러미·잘린 배열 — Node와 같은 출력, `MARMOT_RC_CHECK`·`MARMOT_LEAK_CHECK` 깨끗), `tests/diff/destructuring`(2-튜플 for...of, joinPath), golden `stdColls`·`fsOps`·`jsonOut`.

### 2단계 — 쓸 곳 하나에 붙여 검증이 쓸모 있는지 본다

- 7장 후보 중 하나를 골라 작은 실제 프로그램을 만든다. 같은 기능을 TS(또는 Go)+테스트로도 만든다.
- 측정: 검증기가 잡은 **실제** 버그 중 TS+테스트가 놓친 것의 수, AI 수정 횟수, 작성 분량.
- **성공:** TS+테스트가 놓친 실제 버그를 marmot이 잡은 사례 **3건 이상**, 작성 비용은 비슷.
- **중단:** 0~1건이면 언어 개발을 멈추고, 검증 규칙만 TS 린트 묶음(`marmot-kit`, 00 문서 5.4절 피벗안)으로 남긴다.

### 3단계 — Cranelift 네이티브 + Perceus

- **시작 조건:** 2단계 성공 **그리고** 고른 쓸 곳에 실제로 속도가 필요할 때. TS 뒷단으로 충분하면 3단계는 하지 않는다. (2026-12-13 소유자 결정으로 네이티브가 유일한 뒷단이 되었다. 남은 3단계 일은 속도 측정이다.)
- **예외 (2026-12-13, 소유자 결정):** 소유자가 2단계 전에 네이티브 뒷단의 첫 조각(int·bool·함수·if·for·레코드, Perceus)을 먼저 만들라고 정했다. 아래 "언어 기능 기록"의 *네이티브 출력 (첫 조각)*. 속도 목표·중단 기준은 그대로 3단계에서 잰다.
- 작업: `marmot-native`, `marmot-rt`(Perceus 참조 카운트, 문자열, `decimal`, 정규식), TS 뒷단과의 차등 테스트.
- **성공:** 모든 golden 테스트를 통과(TS 뒷단을 지우기 전에는 "TS 뒷단과 결과가 같음"). 정해 둔 측정 과제(예: 큰 입력의 t2 단어 빈도, JSON 처리)에서 같은 일을 하는 Go 프로그램의 2배 이내.
- **중단:** 목표 속도의 2배 밖이 계속되면 LLVM 검토 전에 멈추고 판단. 런타임 작업이 예산을 넘으면 TS 뒷단으로 남는다.


*서로 부르는 재귀와 남은 내장 함수 (사용자 지시 2026-12-15, 묶음 2c (b))* — Windows에서만 시험.
- 서로 부르는 함수를 받는다. 호출 그래프의 고리(둘 이상)마다 `decreases::check_group`이 **모든 멤버에서 같은 매개변수 자리**(구조적 부분 / `int` 값 / 길이)가 멤버 사이의 모든 호출에서 줄어드는지 본다(`isEven(n)`↔`isOdd(n-1)`, `sumTree(t)`↔`sumForest(t.kids)`). 못 보이면 경고 E405, 고리의 어느 함수도 기저 경우가 없으면 오류. 고른 이유: 함수마다 따로 줄어듦을 보면 서로 맞물리는 측정값이 없어 증명이 틀어진다 — 자리를 하나로 묶어야 하나의 측정값(값의 크기)이 되어 건전하다. `decreases(식)`은 자기 호출에만 쓴다(식이 한 함수의 매개변수 이름으로 적히므로). `workers.start`로 고리를 닫는 것만 E401로 남는다. 시험 `check_errors.rs` `mutual_recursion`, golden `tests/native/mutualRecursion`, Node 대조 `tests/diff/mutual-recursion`. `number` 매개변수는 `n - 1`이 `n`을 그대로 둘 수 있어(2^53 위) 줄어듦을 보일 수 없다 — `int`를 권한다(메시지에 적음).
- 내장 함수: 문자열·배열의 `indexOf`/`lastIndexOf`/`includes`/`startsWith`/`endsWith` 시작 위치 인자(UTF-16 위치, 서로게이트 쌍 한가운데는 JS처럼), 리터럴 깊이의 `flat(n)`(`flat()`을 n번으로 풀어 타입이 알려짐), `isNaN(x)`/`isFinite(x)`(숫자 인자는 `Number.isNaN`; 문자열·불리언은 E201), `toString(radix)`(V8의 `DoubleToRadixCString` 알고리즘 그대로; 2^53 위는 2의 거듭제곱 기수만 — 그 밖은 V8이 자릿수를 채우는 방식을 Node 24에서 맞춰 보아도 일치하지 않아 멈춤), `toPrecision`·`toExponential`(정확한 10진 전개에서 반올림, `toFixed`와 같은 방식). Node 대조 `tests/diff/search-positions`, `number-format`, `arrays-more`. `JSON.stringify`는 위 TS 호환 세션에서 지원(순서를 아는 경우만).

---

## 9. 결정 사항 (2026-12-12 확정)

| # | 질문 | 결정 | 근거 |
|---|------|------|------|
| Q1 | 파서: oxc 또는 swc | **oxc** | MIT, 범위·심볼 분석 포함, 빠름 (3.2절) |
| Q2 | 소스 확장자 | **`.marmot.ts`** | 편집기 지원을 공짜로. `marmot` 이름 유지(하드 제약 7). 00 문서 머리말이 예고했던 `.marmot`는 쓰지 않음 |
| Q3 | `mut` 범위 | **1단계엔 없음.** `let` 다시 묶기만 | 순환이 원리적으로 없음(5.2절). 나중에 넣을 때는 5.3절 규칙과 함께 |
| Q4 | 재귀·`while` | **1단계엔 금지** (종료 보장) → 소유자 결정(2026-12-13)으로 **줄어드는 자기 재귀만 허용** → 소유자 결정(2026-12-14)으로 **`while` 허용, 끝남을 못 보이면 경고** | Starlark와 같은 선택에서 시작. 트리 처리가 필요해 "구조적으로 작아지는 재귀만" 규칙을 넣었다(Dafny식 `decreases`, 증명 없음). 그 뒤 AI가 처음부터 맞게 쓰도록 `while`을 받고, 증명이 필요한 규칙은 경고로 바꿨다(`--strict`에서 오류). 서로 부르는 재귀는 그대로 금지. 8장 *줄어드는 재귀*·*반복문 `while`과 경고* |
| Q5 | 제네릭 범위 | 내장 제네릭(`Option`, `Result`, 배열, 사전) + **제약 없는** 사용자 제네릭 타입·함수까지 | 조건부·매핑 타입은 검증기·뒷단 비용이 크고 AI 실수도 잦음 |
| Q6 | 숫자 타입 | `int`(**64비트 부호 있는 정수**, 넘치면 `marmot: int overflow`로 실행 중단 — 덧셈·뺄셈·곱셈·부호 바꾸기·`intDiv(-2^63, -1)`), `float`, `decimal`. `number`는 금지(→ 2026-12-15 묶음 2a: `number`는 JS 수 = `float`, `int`와 섞이면 실수로, `/`는 늘 실수 — 8장 *TS 문법·타입 열기*). `int / int`는 오류(`intDiv` 또는 `toFloat`; 2a에서 없앰). `toFloat`·`json.encode`(Json의 number는 `float`)는 ±2^53을 넘는 정수를 가장 가까운 `float`로 바꾼다(정밀도 손실, 문서화된 동작). 함수 진입점의 결과 JSON·`assertEqual` 메시지·`Db` 행은 정수를 자리수 그대로 쓴다. `floatToInt`는 [−2^63, 2^63) 안의 정수 값만 `some` | 처음(2026-12-12)에는 TS 출력과 같은 결과를 내려고 ±2^53−1로 묶었다. **소유자 결정 2026-12-13**: TS 출력을 지웠으므로 진짜 i64로 푼다. 넘침은 조용히 감기지 않고 멈춘다(Rust 디버그 빌드와 같은 태도). **사용자 지시(2026-12-13) "숫자가 TS와 조용히 달라지면 안 됨"으로 좁힘**: 저장은 64비트 그대로, 값은 TS 수가 정확히 담는 것만 — 리터럴은 E213(TS가 반올림한 값을 알려 줌), `+ - *`·`intDiv` 결과는 실행 중 멈춤, `toInt`는 `none`, `json.decode`는 오류, C가 준 int는 멈춤. 2^53 위의 값은 TS처럼 찍는다. 8장 *TS와 다르게 도는 마찰 줄이기* |
| Q7 | 문자열 길이·인덱스 | `s.length`는 **TS와 같은 UTF-16 단위 수**(`"😀".length === 2`). 코드 포인트 수는 다른 이름 `str.charCount(s)`, 글자 목록은 `str.chars(s)`. `s[i]`는 여전히 금지(E107) — 홀로 선 서로게이트를 Rust 문자열로 나타낼 수 없음 | 처음에는 TS(UTF-16)와 네이티브(UTF-8)가 갈릴까 봐 `.length`를 막았다. **소유자 결정 2026-12-13**: 길이를 허용한다. 단위는 "같은 이름이면 같은 동작"(하드 제약 4, TS 내장 함수 묶음) 원칙에 따라 UTF-16; 다른 단위는 다른 이름(`str.charCount`)으로 드러낸다 |
| Q8 | 표준 라이브러리 최소 범위 | t1~t7에 필요한 것만 (1단계 1-2) | 범위를 작게 |
| Q9 | 부작용 표기 | **능력 매개변수** (`db: Db`) | TS 문법 그대로, 빠뜨리면 아예 못 씀 (3.3.6절). `/** @uses */` 주석 방식은 쓰지 않음 |
| Q10 | `async`·동시성 | 1단계엔 없음, I/O는 동기처럼 | Go식. 네트워크 호출이 필요해질 때 다시 |
| Q11 | 탈출구(`custom/`) | 1단계엔 없음 | 검증 밖 코드가 생기면 "실행 전 보장"이 깨짐. 나중에 필요하면 능력을 받는 `extern` 선언 형태로 검토 |
| Q12 | 기존 TS 구현(`src/`) | 참고용으로 유지하고 새 기능은 넣지 않음. 1단계가 끝나면 태그(`v0.4-json-ir`)를 붙이고 삭제. **2026-12-13:** 태그 `legacy-ts`(TS 뒷단과 함께)를 붙이고 삭제함 | 비교·참고용 |
| Q13 | 셀프 호스팅(06 문서) | **보류** (S1.R 남은 항목 R8~R11 포함) | 새 목표와 무관하고 비용이 큼 |
| Q14 | VM 설계 문서(07) | **쓰지 않음.** 목차에서도 뺌 | 3단계 Cranelift가 그 자리를 대신함 |
| Q15 | 오류 코드 | 새 코드는 `MARMOT-E100`부터 (부분집합 E1xx, 타입 E2xx, 부작용 E3xx, 종료 E4xx). `E001`~`E015`는 옛 JSON IR용으로 남겨 뜻이 겹치지 않게 | 기존 문서·보고서의 코드 뜻 보존 |
| Q16 | 첫 쓸 곳 | 지금 고르지 않음. 1단계 결과를 본 뒤 K-DL 또는 백엔드 API 중에서 고름 (7장) | 1단계 결과가 판단 재료 |
| Q17 | 단계별 예산 숫자 | 1단계 실작업 4주. 2·3단계 예산은 앞 단계가 끝날 때 정함 | 1인 개발 |
| Q18 | `AGENTS.md` 하드 제약과의 충돌 | 10장 표대로 고침 (2026-12-12 반영). 완료 판정 명령은 하나. **2026-12-13:** Bun이 없어져 `cargo fmt --check && cargo clippy --all-targets -q -- -D warnings && cargo build -q && cargo test -q`로 바꿈 | 단일 명령 유지 |
| Q19 | 원본을 바꾸는 배열·Map 메서드(`push`·`sort`·`reverse`·`splice`·`m.set` …) | **사용자 지시(2026-12-13)로 바뀜: 지역 변수에서 허용, 바뀌는 것은 그 변수 하나(Swift식 값 의미), TS와 결과가 다를 수 있으면 E217 — 8장 *TS와 다르게 도는 마찰 줄이기*.** 처음 결정: 금지(E106)하고 ES2023의 새 값을 돌려주는 같은 뜻 이름**(`toSorted`·`toReversed`·`toSpliced`·`with`, `[...xs, x]`, `map.set(m, k, v)`)을 쓴다. 계속 쓰려면 `let`에 다시 묶는다 | `mut`이 없고(Q3) 모든 값이 불변이다. "`let` 변수에만 `push` 허용"은 `const xs = []; xs.push(1)`이 되는 TS와 달라 "TS처럼 보이는데 다르게 동작"이 되고, 두 이름이 같은 배열을 가리킬 때를 검증기가 따져야 한다. 하나뿐인 값은 Perceus가 제자리에서 고쳐 쓰므로 새 값 방식도 느리지 않다(5장) |

---

## 10. 기존 설계와 충돌하던 곳과 반영 내역 (2026-12-12)

Q18 확정에 따라 아래와 같이 고쳤다. 00~06 문서는 내용을 지우지 않고 **맨 위에 "08로 대체됨" 표시**를 달아 이전 설계 기록으로 남겼다. 그 안에서 아직 유효한 부분은 표시 안에 적었다.

| 위치 | 이전 내용 | 충돌 | 반영 |
|------|-----------|------|------|
| `AGENTS.md` 하드 제약 2 | Bun만 사용, 출력 스택 Hono + Drizzle + Zod + Biome 고정 | 컴파일러가 Rust(cargo) | **고침:** 컴파일러는 Rust, 파서는 oxc. Bun은 TS 뒷단 실행·벤치마크 하네스·기존 TS 구현에만. 출력 스택 고정은 없앰(백엔드 쓸 곳을 고를 때 다시) |
| `AGENTS.md` 하드 제약 4 | LLVM/MLIR 백엔드·자체 바이트코드 VM 금지, 중첩 Branch/Loop 노드 금지 | Cranelift 네이티브(3단계), 중첩 블록 허용 | **고침:** VM·IR 해석기는 계속 금지. 네이티브 뒷단은 Cranelift만, 3단계 시작 조건을 넘은 뒤. LLVM은 Cranelift로 목표 속도가 안 나올 때만 검토. 중첩 금지는 삭제 |
| `AGENTS.md` 하드 제약 4 | TS 호스트 코드 정적 순수성 분석기 금지 | `custom/`이 없어져 대상이 사라짐. 새 부작용 검사는 marmot 코드 대상이고 능력 매개변수라 가벼움 | **고침:** 문구 삭제, 대신 "부작용은 능력 매개변수로만"(3.3.6절) |
| `AGENTS.md` 하드 제약 7 | IR 확장자 `.marmot.json` | 소스가 `.marmot.ts` | **고침:** 소스 `.marmot.ts`, `.marmot.json`은 Marmot IR 덤프 형식. 오류 코드 체계(Q15) 추가 |
| `AGENTS.md` 하드 제약 8 | 완료 = `bun run check` | Rust 쪽 검사 필요 | **고침:** 완료 판정은 계속 `bun run check` 하나. Rust 작업 공간을 처음 만드는 작업에서 `cargo fmt --check`·`cargo clippy`·`cargo test`를 이 명령에 더함 |
| `AGENTS.md` 0장 | `CLAUDE.md`·`GEMINI.md`는 가져오기만 하는 파일 | — | **고침:** `GEMINI.md` 삭제(내용 없음, 다른 도구는 `AGENTS.md`를 직접 읽음). `CLAUDE.md`는 한 줄 포인터로 유지 |
| 00 문서 1장·2장 원칙 2·7장·8장 | JSON 선언형 언어, 평탄한 단계, 재귀 금지, TS+Bun 고정 실행, 텍스트 문법 비목표(D4), LLVM·독자 런타임 비목표 | 전부 바뀜 | **표시함:** 맨 위 "08로 대체됨". 유효한 부분(원칙 3 Zero-API, 원칙 5 결정론, `decimal` 규칙, 벤치마크 방법, 일부 비목표) 명시 |
| 00 문서 5.4절, 03 문서 5.2절 | PIVOT이면 `marmot-kit`으로 전환 | 이 문서는 PIVOT 대신 "문법 교체"를 택함 | **표시함:** 03 문서 맨 위에 이 선택과 2단계 중단 기준(= `marmot-kit`으로)을 적음 |
| 01 문서 | JSON 스키마 명세 | 소스가 아님 | **표시함:** "v0.4 JSON IR 기록", 기존 구현·픽스처를 읽을 때 참고 |
| 02 문서 | TS 구현 설계, 오류 코드 E001~E015 | Rust 구조, 새 오류 코드 | **표시함:** 유효한 부분(진단 JSON 형식, 핵심·구동부 분리, 결정론 규칙) 명시. 다시 쓰는 것은 1단계 구현 때 |
| 04 문서 | 에이전트 실행 지침(1~2장), 마일스톤 기록, "다음 = VM 설계(07)" | 하드 제약이 바뀜, 다음 작업이 바뀜 | **표시함:** 1~2장은 `AGENTS.md`로 대체, 3~5장은 v0.4 진행 기록. 다음 작업은 이 문서 8장 1단계 |
| 05 문서 1.2절 | LLVM·VM 금지, 중첩 노드 금지 | 위와 같음 | **표시함:** v0.4 범용 확장 기록 |
| 06 문서 | 셀프 호스팅 S0~S5, R9는 "07 VM 설계 뒤 다시" | 보류 (Q13·Q14) | **표시함:** 상태 "보류". R8은 5.5절(Perceus)로 풀림 |
| `docs/spec/README.md` | 00~06 목차, 07 예약 | 07 불필요 | **고침:** 08을 기준 문서로, 00~06은 이전 설계 기록, 07은 목차에서 빼고 이유 한 줄 |
| `README.md` | JSON IR 언어 소개 | 바뀜 | **고침:** 새 정의와 현재 상태(설계 확정, 구현 전, 기존 TS 구현은 참고용) |
| `docs/cli-reference.md`, `docs/mmx-ir-reference.md` | v0.4 TS 구현 레퍼런스 | 새 `marmot` 명령·언어가 아님 | **표시함:** 맨 위 "v0.4 참고용" |

**바뀌지 않는 것:** Zero-API / Zero-MCP(하드 제약 1), 결정론적 생성(하드 제약 5), `decimal`을 부동소수점으로 바꾸지 않기(하드 제약 6), MIT·이름(`marmot-lang`, `marmot`, `Marmot IR`), 타입 우회 금지(하드 제약 3)의 취지, "완료는 도구가 판정" 원칙.

**테스트 반영 (고침, 2026-12-12):** `tests/agent-env/agent-neutrality.test.ts`가 `GEMINI.md`를 요구하던 부분을 고쳤다. 이제 `CLAUDE.md`가 `AGENTS.md`를 가져오는 한 줄 포인터인지, `GEMINI.md` 같은 도구별 안내 파일이 없는지를 확인한다.
