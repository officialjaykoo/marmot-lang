# 이어받기 문서 (2026-12-17 정리판)

다음 작업 세션이 처음 읽을 문서다. 이 문서는 **지금 상태·남은 일·파일 지도·알아 둘 것**만 담는다. 끝난 묶음의 자세한 기록(원인, 숫자, 시도했다 되돌린 것)은 지웠다: 커밋 메시지(`git log`), `tests/perf/README.md`(속도 숫자), 08의 8장(설계 기록)에 있다. 결정의 근거는 `docs/spec/08-redesign.md`(8장 기록, 9장 Q1~Q19), 문서 위치는 `docs/README.md`.

## 지금 상태

- 흐름은 하나: **TS 문법(`.marmot.ts`, oxc) → Rust 컴파일러 `marmot`(검증) → 네이티브 실행 파일(Cranelift + 런타임 `crates/marmot-rt`, Perceus 참조 카운트)**. TS 출력·Bun·옛 TS 구현은 없다(태그 `legacy-ts` = 지우기 직전).
- 작업 규칙은 `AGENTS.md`가 유일한 원본이다(관련 시험만 로컬에서, 전체는 CI, CI는 보지도 기다리지도 않음, 파일 크기, 속도 보고, 이름 규칙). 여기에 다시 적지 않는다.
- 개발 컴퓨터: Windows, Rust 호스트 `x86_64-pc-windows-gnu`. 다른 OS(Linux·macOS)는 CI만 돈다(크로스 컴파일 없음). 링크 옵션(`-Wl,--gc-sections -s`, macOS `-Wl,-dead_strip`)과 네이티브 패키지 빌드는 Windows에서만 직접 시험했다.
- 코어에 없는 것(공식 패키지 `sqlite`·`http-server`·`tensor`, 아래 *패키지 설계*): `db`, `handle`·`http.*`, `tensor`·`simd.matmulFast`. 패키지 저장소는 로컬 폴더(`C:\marmot-sqlite`, `C:\marmot-http-server`, `C:\marmot-tensor`, 태그 `v0.1.0`)이고 GitHub에는 올리지 않았다. 주소는 `crates/marmot/src/official.rs` 한 곳.
- 시험 이름: golden `tests/native/<이름>/`, Node 대조 `tests/diff/`, 오류 `crates/marmot/tests/check_errors.rs`, 규칙 표 동기 `rules_sync.rs`, 참조 문서 `reference.rs`. golden은 `target/debug/libmarmot_rt.a`를 쓰므로 런타임을 바꾼 뒤에는 `cargo build`를 먼저 한다.

## 끝난 것 (한 줄씩; 자세한 것은 커밋과 08)

| 날짜 | 묶음 | 핵심 |
|---|---|---|
| 12-13 | TS 걷어내기, 제약 풀기 | 네이티브만, `int` 64비트(TS 숫자가 정확히 갖는 값만), 문자열 길이 UTF-16, TS 내장 함수(`docs/builtins.md`) |
| 12-13 | 기능 확장 | C 함수(`Ffi`), 패키지 관리, 상속 없는 `class`, 워커, 요청 동시 처리, VS Code(`marmot lsp`) |
| 12-13 | todo-api와 불편 1~15 | `apps/todo-api`, `db.findBy`, `http.json`, `log`, `rand.uuidV7` 등 |
| 12-13~14 | 안전·재귀·마찰 | 메모리·FFI 안전 시험, `decreases`, 지역 변수 바꾸기(E217), 검토 지적 |
| 12-15 | 묶음 0·1 | 이름 `mmx`→`marmot`·영어 진단, `while`·경고 |
| 12-15 | 묶음 2a·2b·2c | TS 문법·타입, 클로저·예외, 남은 내장 동작, 서로 부르는 재귀, `marmot fix`, `llms.txt`, `init` |
| 12-15 | 묶음 3 | 효과 추론과 패키지 권한(E304) |
| 12-15~17 | AI 7과제 시험 | `benchmarks/ai-authoring/results/`의 보고서 둘(12-15, 12-17). 7과제는 다시 재지 않음(소유자 결정) |
| 12-15~16 | 묶음 4·5·5b·7·8 | 성능(`tests/perf/README.md`), 행렬 곱·텐서 모양(E220), JSON·파일 입출력 |
| 12-16 | 묶음 6 | 워커 = TS `Worker`(`docs/rules/11-workers.md`); 런타임 오류 메시지(호출 경로) |
| 12-16 | 묶음 9·10·11 | 이름 규칙(`docs/rules/09-naming.md`), `BitSet`·문자열 스캔, 표준 라이브러리 25개 추가 |
| 12-16 | 묶음 12 | 코어에서 무거운 셋을 공식 패키지로(옮기기만, 지우지 않음) |
| 12-17 | 묶음 13·14·15 | 반복문 범위 검사 제거와 작은 기능, `-0`과 짝 없는 서로게이트, 12-17 시험의 마찰 여덟 가지(중첩 `Json` 버그, 패키지 문서 `docs/packages/`, E304 안내, `Array.from` 고치기, `charCodeAt`, `str.cmpCodePoints`) |

## 남은 일

1. **패키지:** 공식 패키지 GitHub 저장소 만들기·올리기·태그(소유자 결정); 패키지 `Cargo.lock` 줄이기; 네이티브 패키지 첫 빌드가 느림(SQLite C 소스 152초 + `marmot-rt` fat LTO 85초, 약 4분 29초). **줄이지 않기로 소유자가 정했다**(속도가 첫 빌드 시간보다 중요; SQLite `opt-level=1`은 DB 프로그램이 느려져 되돌림). 안 해 본 것: LTO `thin`(코어 속도를 재야 함), 의존성 공유 대상 폴더.
2. **다른 OS:** CI가 Windows 하나로 줄어 있는지, 5개 대상으로 돌릴지 정하기(`check.yml`). 크로스 컴파일, MSVC 대상, 링커(lld) 같이 배포. Linux·macOS의 멈춘 스레드 정리·스택 넘침 메시지·스택 훑기.
3. **TS 내장 함수 남은 것:** 2^53 이상 수의 `toString(radix)`, `toPrecision`·`toExponential`, `Number(x)`의 문자열 아닌 인자, `Object.keys` 같은 전역 도우미, 날짜, `flat(depth)`, `indexOf`·`includes`의 시작 위치 인자, 정규식 `i`·`m` 플래그와 `s.match`. 하나 더할 때마다 `docs/ts-syntax.md`·`docs/builtins.md`·`docs/marmot-rules.md`·`reference.rs`를 함께 고치고 `tests/diff/`에 Node 대조 파일을 더한다.
4. **검증기·언어:** 사전식 측정 `decreases(a, b)`(아커만), 측정값 추론 넓히기, 2b에서 미룬 것(던지는 콜백, `finally`를 건너뛰는 `return`, 오류 클래스 메서드), 두 단계 이상 필드 대입(`q.p.x = v`), `xs[i] += …`, `charCodeAt`을 `while`·`i <= n` 루프에서도, 2a에서 남긴 것(숫자 `switch`, `enum` 거꾸로 찾기), 함수 단위 권한, `clock` 움직이기(`advance`), `--effects`의 JSON 출력, `--strict`를 `marmot.json` 설정으로.
5. **편집기:** LSP 코드 액션(`marmot fix`의 고치기를 "빠른 수정"으로), 이름 바꾸기·참조 찾기, import된 파일의 진단, 서식. `.vsix`는 `editors/vscode`에서 `npm run package`로 다시 만들어야 하고 실제 편집기 화면에서 눈으로 본 적은 없다.
6. **런타임·속도 후보:** `sortedmap`이 Go의 2배(B-트리 대 해시+정렬), `ioout` 1.1–1.25배, `Option<scalar>`·`T | null`을 널 포인터로, 실수 변수를 Cranelift F64 변수로, Perceus 빌림 추론, 기호 범위 검사 제거(`i < xs.length`), 레코드 머리 3→2워드, `Map.delete`가 O(n), `terminate()`·`MessageChannel` 같은 워커 확장. 숫자는 `tests/perf/README.md`.
7. **런타임 오류 메시지:** 프로그램이 읽는 `error.stack`, 다시 던져도 처음 던진 자리 유지.
8. **큰 파일(AGENTS.md: 1000줄은 쪼갤 신호):** 1000줄이 넘는 것 — `crates/marmot/src/effects.rs` 1570, `native/func/calls.rs` 1214, `native/mod.rs` 1193, `tests/check_errors.rs` 1125, `decreases.rs` 1016, `ir.rs` 1009, `marmot-rt/src/strings.rs` 1007. 기능별로 쪼갠다.
9. 08 8장 1단계 남은 항목과 성공·중단 기준 판단(1-5 재측정 결과는 `benchmarks/ai-authoring/results/`; 08에는 아직 옮기지 않음).

## 패키지 설계 (오래 가는 설계)

- **설계(패키지가 네이티브 코드를 나르는 법):** 패키지 자신의 `marmot.json`에 `provides`(검사기가 받아들이는 기능 `db`/`http-server`/`tensor`), `prelude`(tensor 모듈의 marmot 소스), `native: { modules: [...rs], cargo: native/Cargo.toml }`. 네이티브 모듈은 **런타임의 모듈**(`use super::*;`, `#[no_mangle] extern "C" marmot_*`, `pub(crate) fn register()`)이다. `marmot build`가 패키지를 쓰는 프로그램에서만(`crates/marmot-cli/src/native.rs`) 런타임 크레이트를 캐시에 복사하고, 확장 지점 `src/ext.rs`를 패키지 모듈을 선언하는 생성 파일로 바꾸고, 패키지의 `[dependencies]`와 `Cargo.lock` 항목을 합쳐 `cargo build --release`(코어와 같은 LTO)를 돌린다. 캐시 키 = 런타임 소스 + 패키지 내용 해시 + `rustc -vV` + 대상. 패키지를 안 쓰는 프로그램은 옆의 코어 `libmarmot_rt.a`만 링크한다. 고르지 않은 길: Rust 정적 라이브러리 둘을 따로 링크(std 중복 기호), C FFI(값을 못 돌려줌: 배열·레코드), 동적 라이브러리(실행 파일이 하나가 아님). 대가: 첫 빌드에 cargo와 런타임 소스가 필요(`MARMOT_RT_SRC`), 패키지가 런타임 내부 이름을 쓰므로 런타임과 같이 움직임(`typed.rs`의 `pub(crate)` 몇 개를 열었음).
- **안 고른 길:** Rust 정적 라이브러리 둘을 따로 링크(std 중복 기호), C FFI(배열·레코드를 못 돌려줌), 동적 라이브러리(실행 파일이 하나가 아님).
- **컴파일러 쪽:** `official.rs`(이름→기능), `Program.features`·`used_features`, `check_program_ext`/`check_source_ext`(시험은 `Extensions::all_official()`), 오류 **E305**(패키지 없이 `Db`·`handle`·`http.*`·`tensor.*` …; 메시지에 정확한 `marmot add …` 줄). 검사 규칙(진입점 모양, 효과 추론, 권한, 모양 E220)은 코어에 남는다: 언어에 패키지가 능력 타입을 선언하는 수단이 아직 없다.
- **패키지 문서:** `marmot add`/`fetch`가 패키지의 `docs/reference.md`를 프로젝트의 `docs/packages/<이름>.md`로 복사하고 `marmot explain <패키지>`가 같은 쪽을 찍는다(잠긴 버전의 문서가 맞다).
- **동시 요청:** 요청 스레드 여럿(각자 자기 힙), 요청마다 DB 트랜잭션(`hooks.rs`의 `UNIT_HOOKS`를 DB 패키지가 끼움). 시험 `tests/rust`(http-server 패키지).

## 파일 지도 (큰 파일 쪼개기 뒤, 2026-12-15)

규칙: 부모 파일(`x.rs`)이 타입·공통 도우미와 `mod` 선언을 갖고, 자식(`x/*.rs`)은 `use super::*;`로 받는다. 큰 `impl`은 자식마다 `impl … {` 블록으로 나뉘어 있다.

- `crates/marmot-rt/src/` (C 기호 이름은 그대로)
  - `lib.rs` 값 표현(태그·`StrObj`/`ArrObj`/`MapObj`/`DecObj`)과 전역 상태, `mod` 선언
  - `memory.rs` 참조 세기·할당·검사 모드 · `records.rs` 패닉, 런타임이 만드는 `Option`/`Result`/`Json` 레코드, 예외
  - `strings.rs` 문자열과 UTF-16 위치 메서드 · `number.rs` `Number`·`Math`·`parseInt`/`parseFloat`·수 글자 바꾸기 · `decimal.rs` 정확한 10진수
  - `collections.rs` 배열과 맵 · `json.rs` 타입 설명(`equals`, `json.encode`)과 JSON · `regex.rs` 정규식
  - `capabilities.rs` 능력 값, C 함수(`Ffi`), 네트워크(`net.get`) · `db.rs` SQLite `Db`
  - `entry.rs` 함수·시험 진입점, 출력, `main` · `http.rs` HTTP 서버 `handle` · `workers.rs` 워커
  - `rt_tests.rs` 단위 시험(Miri 가능)
- `crates/marmot/src/syntax.rs` oxc 파싱 진입(`parse_and_lower`), `Lower` 구조체와 공통 도우미, 끝에 `block_exits`와 시험
  - `syntax/toplevel.rs` 최상위·`import`·`decl`·`enum` · `syntax/classes.rs` `class` 낮추기 · `syntax/functions.rs` 함수·화살표·매개변수·람다·`function` 식
  - `syntax/types.rs` TS 타입 → `Ty` · `syntax/statements.rs` 문장, 대입·구조 분해·`for`·`switch`·`try` · `syntax/expressions.rs` 식, `?.` 사슬, 수 리터럴, 호출
- `crates/marmot/src/check.rs` 검증기 타입(`Checker`·`Facts`·`FnSig`), 생성·강제 변환(`coerce`), 타입 도우미
  - `check/types.rs` 타입 풀기·부분 타입(`sub`)·타입 검증·범위 · `check/program.rs` `check_program`, 재귀 검사 호출, `check_fn` · `check/statements.rs` 문장 검사, `for` 낮추기, `check_stmt`
  - `check/narrowing.rs` `switch` 검사와 좁히기·조건 · `check/expressions.rs` `infer`/`expect`/`infer_inner`/`join` · `check/operators.rs` 필드·레코드 리터럴·이항 연산
  - `check/calls.rs` 호출·워커 시작·시그니처 적용·단일화 · `check/lambdas.rs` 람다·함수 값·eta 확장 · `check/call_checks.rs` `find` 검사·`route_type`·`instance_of`·일반 데이터 검사 · `check/helpers.rs` 자유 함수(`for_each_child`, `free_vars`, 오류 도우미)
- `crates/marmot/src/native/func.rs` 함수 하나의 코드 생성: 진입(`compile`), `FnGen`, 점프/핸들러, `rec_masks`
  - `native/func/values.rs` 런타임 호출·소유권·패닉·레코드 · `native/func/statements.rs` 문장·예외·반복·`switch` · `native/func/expressions.rs` 식·템플릿·레코드·배열·이항
  - `native/func/calls.rs` 호출·워커·메서드·표준 함수 · `native/func/lambdas.rs` 인라인 람다와 고차 배열 함수(`map`/`find`/`reduce` …)
- 그대로: `native/mod.rs`(`Gen`, 타입 배치), `native/live.rs`(살아 있는 변수 분석)

## 알아 둘 것

- golden 만들기: `tests/native/<이름>/main.marmot.ts` + `expected.json`(`entry`, `runs[{args, stdout, stderr, code}]`). 근삿값 수학 함수(`sin`·`exp` …)는 엔진·OS마다 끝자리가 달라 `toFixed`로 자리를 정해 찍는다.
- 커밋 작성자는 noreply 주소(`git -c user.name=officialjaykoo -c user.email=259229632+officialjaykoo@users.noreply.github.com commit`), 강제 푸시 금지, 기능마다 커밋·푸시, 짧게 보고.
- 브랜치 `json-io`(로컬)에 푸시·병합되지 않은 커밋 둘이 있다: JSON 쓰기를 버퍼에 바로 쓰기(`itoa`, `ryu-js`), JSON 파일·JSONL 성능 프로그램. main에 넣을지는 소유자가 정한다(지우지 말 것).
- `-0`: 소스의 `-0`, `-(0)`, 정수 리터럴끼리의 `0 * -1`은 `int`가 아니라 `number`로 내린다(Node와 같은 결과). 짝 없는 서로게이트는 UTF-8 문자열이라 `charAt`이 `�`를 준다(Node는 `"\ud83d"`) — `docs/errors/E213.md`.
- 대화 용량이 85%를 넘으면 이 문서를 갱신하고 멈춘다.
