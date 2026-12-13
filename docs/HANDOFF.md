# 이어받기 문서 (2026-12-13)

다음 작업 세션이 처음 읽을 문서다. 결정의 근거는 `docs/spec/08-redesign.md`(8장 기록, 9장 Q1~Q19)에 있다.

## 지금 상태

- main `ad1d890` 기준. 태그 **`legacy-ts`**(`6118fd6`) = TS 뒷단과 옛 TS 구현을 지우기 직전 상태.
- 흐름은 하나: **TS 문법(`.mmx.ts`, oxc) → Rust 컴파일러 `mmx`(검증) → 네이티브 실행 파일(Cranelift + 런타임 `crates/mmx-rt`, Perceus 참조 카운트)**. TS 출력·Bun·Node는 없다.
- 완료 판정: `cargo fmt --check && cargo clippy --all-targets -q -- -D warnings && cargo build -q && cargo test -q` 종료 코드 0 (golden 비교 `crates/mmx-cli/tests/golden.rs`가 약 45초).
- 2026-12-13에 끝낸 것 (소유자 결정 묶음):
  1. TS 걷어내기: golden 저장(`tests/native/`), TS 코드 생성·옛 TS 구현·Bun 설정 삭제, `mmx run/build/test` 네이티브만, 함수 진입점(`mmx run 파일 함수 '<json>'`)과 `mmx test`도 네이티브. `handle`·`http.match`는 `MMX-E216`.
  2. 제약 풀기: `int`는 64비트(넘치면 `mmx: int overflow`로 멈춤, 종료 코드 101), 문자열 `.length`는 UTF-16 단위(TS와 같음; 코드 포인트는 `str.len`).
  3. 문서: 옛 문서는 `docs/archive/`, README·AGENTS.md·08·`docs/marmot-rules.md` 갱신.
  4. TS 내장 함수(같은 이름·같은 동작): String·Array·Math·Number. 표는 `docs/builtins.md`. 원본을 바꾸는 메서드는 금지(E106)하고 ES2023 새 값 메서드(`toSorted`·`toReversed`·`toSpliced`·`with`)로 — 08 Q19. golden `tests/native/builtin*`의 기대 출력은 같은 프로그램을 JS 엔진(Bun)으로 돌린 결과와 같다.
  5. 불변 규칙 점검: `check_errors.rs`의 `immutability_is_enforced` + golden `aliasing`. 빈틈 하나(화살표 함수 안에서 바깥 `let` 다시 묶기)를 E210으로 막았다.

## 남은 일 (순서)

1. **`handle` 네이티브 재도입** (`tiny_http` 후보) + `http.match`. 지금은 E216. 예제 t7은 `docs/archive/t7_notes_api.mmx.ts`에 보관.
2. 다른 운영체제: Linux(x86-64·ARM64)·macOS(Apple 실리콘·Intel)를 지원하고 CI(`.github/workflows/check.yml`)가 5개 대상에서 확인한다(README "지원 대상"). 남은 것: 다른 운영체제용으로 만들기(크로스 컴파일 — 대상별 런타임 라이브러리와 링커가 필요), MSVC 대상. `benchmarks/`는 지웠다(태그 `legacy-ts`에 남음).
3. TS 내장 함수 다음 후보(지금은 "제외"): `toPrecision`·`toExponential`·`toString(radix)`, `indexOf`·`includes`의 시작 위치 인자, `flat(depth)`, 날짜 계산. 넣을 때도 같은 이름이면 같은 동작, JS로 기대 출력 확인.
4. 08 8장 1단계 남은 항목(1-5 재측정 등)과 성공·중단 기준 판단.
5. 미룬 것: MSVC 대상 링크, 링커(lld)를 `mmx`와 함께 배포, `decimal`의 i128 넘는 값.

## 알아 둘 것

- 개발 컴퓨터: Windows, Rust 호스트 `x86_64-pc-windows-gnu`. ring·SQLite는 PATH의 gcc로 컴파일된다. Bun·Node가 깔려 있어 golden 기대 출력을 JS로 확인할 때 쓸 수 있다(저장소에는 넣지 않음).
- golden 만들기: `tests/native/<이름>/main.mmx.ts` + `expected.json`(`entry`, `runs[{args, stdout, stderr, code}]`). 근삿값 수학 함수(`sin`·`exp` …)는 엔진·OS마다 끝자리가 달라 `toFixed`로 자리를 정해 찍는다.
- 커밋 작성자는 noreply 주소(`git -c user.name=officialjaykoo -c user.email=259229632+officialjaykoo@users.noreply.github.com commit`), 강제 푸시 금지, 기능마다 커밋·푸시, 짧게 보고.
- 대화 용량이 85%를 넘으면 이 문서를 갱신하고 멈춘다.
