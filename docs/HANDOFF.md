# 이어받기 문서 (2026-12-17, 12-17 시험의 마찰 여덟 가지를 고친 뒤)

다음 작업 세션이 처음 읽을 문서다. 결정의 근거는 `docs/spec/08-redesign.md`(8장 기록, 9장 Q1~Q19)에 있다.

## 지금 상태

- main 최신 커밋 기준. 태그 **`legacy-ts`**(`6118fd6`) = TS 뒷단과 옛 TS 구현을 지우기 직전 상태.
- 흐름은 하나: **TS 문법(`.marmot.ts`, oxc) → Rust 컴파일러 `marmot`(검증) → 네이티브 실행 파일(Cranelift + 런타임 `crates/marmot-rt`, Perceus 참조 카운트)**. TS 출력·Bun·Node는 없다.
- 완료 판정 (소유자 결정 2026-12-15, AGENTS.md 8번): 로컬에서는 바뀐 부분과 관련된 시험만(`cargo test <필터>`) 돌리고 통과하면 푸시한다. 전체(`cargo fmt --check && cargo clippy --all-targets -q -- -D warnings && cargo build -q && cargo test -q`)는 CI(`.github/workflows/check.yml`, windows-latest 하나, Node 24, rust-cache)가 push·PR마다 돌린다. CI가 깨지면 다음 커밋에서 고친다. 관련 시험이 못 덮는 공유 코드를 건드릴 때만 로컬 전체를 돌리고 이유를 보고한다. 참고 원본 목록은 AGENTS.md 3장 "Reference sources".
- 2026-12-13에 끝낸 것 (소유자 결정 묶음):
  1. TS 걷어내기: golden 저장(`tests/native/`), TS 코드 생성·옛 TS 구현·Bun 설정 삭제, `marmot run/build/test` 네이티브만, 함수 진입점(`marmot run 파일 함수 '<json>'`)과 `marmot test`도 네이티브. `handle`·`http.match`는 `MARMOT-E216`.
  2. 제약 풀기: `int`는 64비트(넘치면 `marmot: int overflow`로 멈춤, 종료 코드 101), 문자열 `.length`는 UTF-16 단위(TS와 같음; 코드 포인트는 `str.charCount`).
  3. 문서: 옛 문서는 `docs/archive/`, README·AGENTS.md·08·`docs/marmot-rules.md` 갱신.
  4. TS 내장 함수(같은 이름·같은 동작): String·Array·Math·Number. 표는 `docs/builtins.md`. 원본을 바꾸는 메서드는 금지(E106)하고 ES2023 새 값 메서드(`toSorted`·`toReversed`·`toSpliced`·`with`)로 — 08 Q19. (나중에 사용자 지시로 바뀜: 지역 변수에서는 허용, 아래 *TS와 다르게 도는 마찰 줄이기*.) golden `tests/native/builtin*`의 기대 출력은 같은 프로그램을 JS 엔진(Bun)으로 돌린 결과와 같다.
  5. 불변 규칙 점검: `check_errors.rs`의 `immutability_is_enforced` + golden `aliasing`. 빈틈 하나(화살표 함수 안에서 바깥 `let` 다시 묶기)를 E210으로 막았다.
  6. 다른 운영체제: Linux(x86-64·ARM64)·macOS(Apple 실리콘·Intel). CI(`.github/workflows/check.yml`)가 5개 대상에서 검증 명령 전체를 돌린다. `benchmarks/`는 지웠다(태그 `legacy-ts`).
  7. API 레퍼런스: `marmot doc`이 `docs/reference/`를 컴파일러 정의에서 만든다(시험이 최신인지·예가 검증기를 통과하는지 확인).
  8. HTTP 서버 `handle`·`http.match`(`tiny_http`, E216 없앰)와 첫 실제 프로그램 `apps/todo-api`(시험 `crates/marmot-cli/tests/todo_api.rs`).
  9. 아래 불편 1~6을 고침(소유자 지시, Windows에서만 시험; 다른 OS CI는 이번에 보지 않음): `db.delete`, `db.findBy`, `json.decode<T>`(자리를 말하는 오류, 리터럴 타입 검사), 응답 `status`·`headers`·`body`와 `http.json`·`http.text`·`http.empty`, 요청 `headers`, 요청 하나가 멈춰도 서버는 500을 주고 계속(일꾼 스레드), 테스트 함수의 `db: Db`(테스트마다 새 메모리 DB). todo-api를 이것들로 다시 쓰고 끝까지(curl) 확인했다.
  10. 나머지 불편 7~15(소유자 지시 "전부"): 필드 경로 좁히기, `http.match`의 결과가 패턴에서 나온 레코드(`m.value.id`), 길이 단위 고르는 법 문서, 로그 능력 `log: Log`, JSON 키 순서 문서(레코드는 이름 순 — 이유), `rand.uuidV7(clock)`(시각 순 id, `uuid` 크레이트), 실행 파일 줄이기(링크 때 떼기 + 릴리스 LTO: todo-api 7.5MB → 5.4MB), Windows curl 한글 우회법 문서. **11(동시 처리)은 하지 않았다** — 아래 남은 일 1.

- 2026-12-13 기능 확장 차례 끝(소유자 지시, Windows에서만 시험): 상속 없는 `class`(`0965bbd`), 워커 메시지 주고받기(`0624ab6`), HTTP 요청 동시 처리 + 요청마다 DB 트랜잭션(`678b9bd`), README 맞춤(`de79b36`), VS Code(`marmot lsp` + `editors/vscode`, `e7ba6c6`). 설계 근거는 08 8장 *기능 확장*.
- 2026-12-13 뒤이은 묶음(사용자 지시, Windows에서만 시험): 메모리·FFI 안전 시험, 줄어드는 재귀(`decreases`), TS와 다르게 도는 마찰 줄이기(숫자·값 의미·`marmot fix`) — 아래 각 절.
- 다음 후보: 아래 "남은 일" 2~6. VS Code 확장을 실제 편집기 화면에서 눈으로 본 것은 아님(서버는 JSON-RPC 시험, .vsix는 설치까지 확인). 확장 개선 후보: 이름 바꾸기·참조 찾기, 열린 파일이 아닌 import된 파일의 진단, 서식.

## 끝난 묶음 15: 12-17 시험의 마찰 여덟 가지 (2026-12-17, 사용자 지시)

보고서 `benchmarks/ai-authoring/results/2026-12-17-report.md`의 마찰을 순서대로 고쳤다. 7과제는 다시 재지 않음(소유자가 정함). 커밋: `a7f5f24`(1번 Json), `daca3da`(7·8번), `7251d76`(2–6번 + 문서).

1. **버그: 레코드·배열·Map·옵션 안에 든 `Json`이 내부 모양으로 찍힘.** 원인: `json.encode`/`json.toString`/`json.toWriter`가 쓰는 타입 설명(`desc`)에 `Json`이 "레코드 여섯 개의 합집합"으로 들어가, 이미 JSON인 값을 일반 레코드처럼 다시 인코딩했다(최상위 `Json`만 맞았음). 고침: 설명에 코드 `J`를 새로 두고(`native/mod.rs`의 `is_json`, `desc_in`), 런타임 `D::Json`이 인코딩 때 값을 그대로 돌려주고(`json.rs`), 글로 쓸 때 `stringify`로 쓴다(`jsonout.rs`, `entry.rs`), 같은지 비교는 `json_eq`. `json.decode<T>`도 대칭으로 `Json` 자리는 아무 JSON이나 받는다(`check_desc`의 `J`, `jsondecode.rs`). 안 고친 것: 우연히 `Json`과 구조가 같은 사용자 정의 합집합도 `Json`으로 본다(같은 값 배치라 의미가 같음). 시험: golden `tests/native/jsonNested`(toString·toStringPretty·toWriter·Map·Option·decode), Node 대조 `tests/diff/json-nested.marmot.ts`.
2. **패키지 문서.** `marmot add`/`marmot fetch`가 패키지의 `docs/reference.md`를 프로젝트의 `docs/packages/<이름>.md`로 복사(같은 바이트, 이미 같으면 건드리지 않음), `marmot explain sqlite|http-server|tensor|db|http`가 잠긴 패키지에서 같은 쪽을 찍는다(`packages.rs`의 `sync_docs`, `explain_package`). E305 메시지·`docs/errors/E305.md`·init `AGENTS.md`·`llms.txt`·`docs/rules/10-packages.md`가 가리킨다. 코어 `docs/reference/`에 합치지 않은 이유: 패키지가 코어 밖에서 버전이 달라질 수 있어 잠긴 버전의 문서를 보여 주는 쪽이 맞다. 일반화: 패키지 이름공간(`http.*`)·능력(`db.*`)의 모르는 멤버는 가장 가까운 이름을 제안(`official::members`/`nearest_member`, 철자 2자 차이 또는 글자가 순서대로 든 줄임 `fnd`→`findBy`), `db.table("notes")`는 기계 고치기 `table("notes")`, `Json`을 기대하는 자리에 데이터를 주면(`http.json(200, {…})`) 기계 고치기 `json.encode(…)`(`check/expressions.rs`의 `mismatch`).
3. **E304.** init가 권한을 미리 채우지 않는다(권한 모델 그대로: 위반은 여전히 컴파일 오류). 대신 `marmot check`/`build`/`run`/`test` 출력 맨 위에 한 줄 "note: N permission error(s) (MARMOT-E304): `marmot fix <파일>` adds the permissions marmot.json lacks"(`main.rs`의 `report`), init `AGENTS.md`와 `llms.txt`에 "첫 check는 E304로 끝나니 `marmot fix`를 한 번" 명시. 처음 채우지 않은 이유: 어떤 권한이 필요한지는 프로그램이 정하고, 에이전트가 필요 없는 권한을 몰래 갖지 않게 하려는 모델이라서.
4. **E108 `Array.from`.** `Array.from(x)` → 기계 고치기 `[...x]`(배열 복사·문자열을 코드 포인트로 쪼개기, TS와 같음), `Array.from(x, f)` → `[...x].map(f)`, `Array.of`·`Array.isArray`·`Object.keys/values/entries`도 각자 맞는 힌트(`syntax.rs`의 `member_global_diag`, 호출 자리 `syntax/expressions.rs`). 뒤따르는 E211 두 곳을 없앰: 인자 하나가 이미 오류(형을 모름)이면 `apply_sig`가 "타입을 못 정함"을 더 내지 않고, 막힌 `Array.from(…, (x) => …)`의 화살표 함수 인자는 버린다.
5. **`charCodeAt`.** `0 <= i < s.length`가 증명될 때만 받는다(`xs[i]`와 같은 사실: 세는 `for (let i = 0; i < n; i++)`의 `i < s.length`가 한계이거나 몸 안의 `if`/`&&`). 값은 TS와 같은 UTF-16 코드 단위 `int`(런타임 `marmot_str_char_code_at`; 짝 글자의 앞 반쪽은 높은 서로게이트). 그 밖에는 E205 그대로(고치기 `codePointAt`, 힌트가 조건을 설명). **한계:** `while` 루프와 `i <= n` 세는 루프는 `ForRange`가 아니라 일반 `while`로 내려가 `i >= 0` 사실이 없어 못 받는다(보고서 t2가 이 모양이었으면 여전히 `codePointAt(i) ?? -1`을 써야 함). `docs/errors/E205.md`에 "없는 메서드" 단락도 더함. 시험: Node 대조 `tests/diff/char-code-at.marmot.ts`.
6. **코드 포인트 순서 비교:** `str.cmpCodePoints(a, b)`(-1/0/1). 이름: Rust `str::cmp`(바이트=코드 포인트 순서), `str.cmp`는 TS `<`의 UTF-16 순서라 이미 쓰여 `cmp`를 못 씀; `codePointAt`와 같은 `CodePoints` (`09-naming.md` 8번).
7. **`marmot --version`의 커밋:** `build.rs`가 `git rev-parse --git-path`로 `HEAD`, 현재 브랜치의 ref 파일, `packed-refs`를 모두 지켜본다.
8. **네이티브 패키지 첫 빌드 4분29초.** `cargo --timings`로 쟀다(8코어, 같은 입력 t7): 가장 긴 줄은 SQLite C 소스(`libsqlite3-sys` 빌드 스크립트) **152초**, 그다음 `marmot-rt`의 fat LTO 85초(둘이 이어짐). 시도: SQLite만 `opt-level = 1`(생성 `Cargo.toml`에 `[profile.release.package.libsqlite3-sys]`, `native.rs`) → **2분36초(−42%)**, `opt-level = 2` → 3분25초(−24%). 값: 3만 행 insert/findBy/get 프로그램(디스크 대기가 큼, 잡음 약 20%)의 중앙값 O3 1.1초, O2 약 1.25초, O1 1.3–1.4초. **O1을 골랐다**(180초 한도 아래로 가는 유일한 값); 속도 규칙 10번과 부딪히는 선택이라 소유자가 되돌리고 싶으면 `native.rs`의 `if deps.contains("rusqlite")` 블록만 지우면 됨. 안 한 것: LTO를 `thin`으로(코어 런타임 속도에 영향을 재야 함), 의존성 공유 대상 폴더(복사로는 지문이 깨져 효과를 못 쟀음), 미리 빌드한 런타임 배포(호스팅 없음).

시험(관련 시험만): `cargo test -p marmot --test reference --test rules_sync --test check_errors --test effects --test examples`, `-p marmot-cli --test golden --test node_diff --test init_command --test fix_command --test packages --test warnings`. 참고: golden은 `target/debug/libmarmot_rt.a`를 쓰므로 런타임을 바꾼 뒤에는 `cargo build`를 먼저 해야 한다(안 하면 옛 런타임이 새 설명 코드를 몰라 `json.rs`에서 범위 밖 패닉).

## 끝난 일: AI 7과제 시험 marmot만 다시 재기 (2026-12-17, 사용자 지시, 컴파일러는 바꾸지 않음)

- `b0d7771` release 빌드, `claude -p --model claude-opus-5-5`(받은 모델도 7번 모두 `claude-opus-5-5`), CLI 2.1.346, 과제·숨은 테스트·프롬프트는 12-15와 같음. TS는 다시 돌리지 않고 12-15 기록(7/7, 3분7초, 시도 8, 385k, 첫 시도 6/7)을 씀. 보고서 `benchmarks/ai-authoring/results/2026-12-17-report.md`, 원자료 `runs/2026-12-17-opus/marmot/`.
- **결과:** 7/7 통과. 통과까지 시간 합 **5분16초**(12-15: 4분36초), 시도 22(18), 토큰 **1,314k**(1,796k, −27%), 첫 시도 깨끗 3/7(3/7), 읽은 문서 4.9k–36.7k자(같은 방법으로 12-15는 23k–71k, −52%). t1–t6만 보면 3분32초(3분45초)로 잡음 안에서 같거나 조금 빠르고 토큰 −44%. 12-15에 고친 마찰(E209, `.ok`, 문자열 `for...of`, `replace(정규식)`)은 다시 안 나옴. `marmot fix`가 처음 쓰임(3번, 모두 E304).
- **t7만 느려짐(49초 → 1분45초):** (1) HTTP 서버·DB가 패키지로 빠진 뒤 그 API 참조 문서가 코어 문서에 없어서, 에이전트가 일부러 타입 오류를 내 가며 API를 알아냄(약 31초). (2) **marmot 버그:** 레코드·배열 안에 든 `Json` 값을 `json.encode`/`json.toString`이 내부 모양(`{"kind":"object","fields":…}`, 숫자는 `true`)으로 씀 → 숨은 테스트 2개 실패(약 16초). 재현: `const out: Json[] = []; out.push(json.encode({ a: 1 })); json.toString(json.encode({ items: out }))`. 검증기를 통과한 프로그램이 틀린 출력을 내므로 하드 제약 3의 컴파일러 버그다. 이번에는 고치지 않음.
- **하네스 변경(최소, 12-15 뒤 바뀐 것 때문):** 문서 하위 폴더(`docs/rules|builtins|syntax|errors`) 복사, 판정기에 `marmot.json`·`marmot.lock` 복사(패키지·권한), t7 참고 풀이에 패키지 목록 파일 추가, 분석용 `harness/docs-read.mjs`. 네이티브 패키지 첫 빌드가 4분20초라 판정기 180초 한도를 넘어서, 시험 전에 캐시를 한 번 데워 둠.
- **덤으로 찾은 것:** `marmot --version`이 옛 커밋을 보임. `build.rs`가 `.git/HEAD`만 지켜보는데 이 파일은 커밋해도 안 바뀜 → `.git/refs/heads/…`와 `packed-refs`도 지켜봐야 함.
- **다음 고칠 것(잃은 시간 순, 보고서 마찰 목록):** (1) 패키지 API 문서를 프로젝트에서 볼 수 있게 + `db.table(…)` E205와 `http.json(레코드)` E201에 기계 고치기, (2) 중첩 `Json` 버그(골든 시험 추가), (3) E304가 입출력이 있는 과제마다 한 바퀴 더 돌게 함(init 안내 또는 한 줄 요약), (4) E108 `Array.from`의 틀린 고치기 문구(→ `[...s]`/`str.chars`/`str.charCount`)와 뒤따르는 E211 연쇄, (5) 범위가 보이는 `charCodeAt(i)`은 받기, E205 설명 쪽에 "없는 메서드" 예, (6) 코드 포인트 순 비교 함수(`str.cmp`는 UTF-16 순) — t4·t7이 직접 짬.

## 끝난 묶음 14: `-0`과 짝 없는 서로게이트 (2026-12-17, 소유자 결정)

Node와 달랐던 두 곳을 닫았다.

- **`-0`:** 소스에 쓴 `-0`, `-(0)`, 정수 리터럴끼리의 `0 * -1`·`-4 % 2`(결과가 TS에서 음수 0)는 `int`가 아니라 `number`(`Float(-0.0)`)로 내린다(`syntax/expressions.rs`의 `number`·`Neg`·`Binary`). `[-0, 1, 2]`는 기존 규칙대로 `number[]`가 되어 부호가 남는다(`1 / x`, `JSON.stringify` → `0`, `` `${-0}` `` → `0`는 Node와 같음). 결과: `const i: int = -0`은 E201(번호표 그대로, `-0`은 정말 `-0`이라서). **남은 차이(문서 07):** 실행 중에 0이 되는 `int`(`n * -1`, `-n`, `x % y`, n=0)는 `+0` — `int`에 `-0`이 없으니 그대로 두었고, `toFloat`로 `number`가 될 때만 보인다.
- **짝 없는 서로게이트:** 문자열은 계속 UTF-8(WTF-8·UTF-16으로 안 감, 소유자 결정). 짝 없는 반쪽을 만들 연산은 U+FFFD로 바꾸지 않고 멈춘다. 컴파일 때: 문자열·템플릿·타입 리터럴의 짝 없는 `\uD800`–`\uDFFF`는 E213(글 고쳐 쓰기 힌트 포함, `syntax/expressions.rs`의 `lone_surrogate_literal`), `JSON.stringify(v, null, "😀…")`의 간격이 10 유닛 자르기에서 반쪽이 되면 E108. 실행 때(`marmot-rt/src/strings.rs`의 `from_utf16`·`lone_surrogate`, 코드 101, 연산 이름·실제 인자·자리 표시): `charAt`·`at`·`slice`·`substring`·`padStart`/`padEnd`(채움이 쪼개질 때)·`split("")`·`replaceAll("", t)`·정규식 `split`/`replace`(앞의 셋은 전부터 멈췄음). `json.fromStr`·`json.decode`·`readJsonLines`는 멈추지 않고 `err("invalid JSON: the escape \uD800 at byte N is a lone UTF-16 surrogate …")`를 준다(전에도 `err("invalid JSON")`였고 `Result`가 이 언어의 오류 통로라서; `.unwrap()`하면 멈춤). `String.fromCharCode`·`fromCodePoint`는 원래 없음(E108)이라 만들 길이 없다. 숫자를 주는 `charCodeAt`(없음, `codePointAt`)·`codePointAt`는 그대로. 바이트→글(`TextDecoder`, 파일·stdin 잘못된 UTF-8 → U+FFFD)은 Node도 같은 규칙이라 그대로 둠.
- **일반 경로 비용 0:** 쪼개짐 검사는 `String::from_utf16`(전의 `_lossy`와 같은 한 번의 검증)이고, 조각이 글자 경계이면 전부터 있던 뷰(`cut_units`) 빠른 길이 먼저 처리한다(경계 아님 → 느린 길 → 멈춤). 속도(`tests/perf/ab.mjs`, 15번, 최소 ms, x Go): `strings` 이전 56.8 / 이후 56.8 (0.71x Go 둘 다), `strbench` 729.6 → 725.6 (1.36x → 1.35x), `strviews` 810 → 690 (2.39x → 2.04x; 잡음 안팎). 이전 = HEAD `a96d462`의 런타임 라이브러리.
- **시험:** Node 대조 `tests/diff/negative-zero.marmot.ts`, golden `tests/native/loneSurrogate`(경로마다 한 줄: 정상 경로 + 멈추는 8개 + JSON 5개, 검사 모드 포함), 검증기 `check_errors.rs`(`lone_surrogate_literals_…`, `negative_zero_is_a_number`), 오류 쪽 `docs/errors/E213.md`를 손으로 쓴 쪽으로(`rules_sync.rs` 개수 17 → 18). 서로게이트를 U+FFFD로 받던 시험 둘은 고쳤다: `rt_tests.rs`의 조각 기준 시험(쪼개는 자리는 건너뜀)과 `tests/diff/string-views.marmot.ts`(셋째 단위에서 😀를 BMP 글자로, 쪼개는 `slice(-30)`을 줄바꿈 뒤에서 시작하게).
- **안 한 것:** 실행 중 `int` 0의 `-0`(위). 전체 시험은 로컬에서 돌리지 않음(관련 시험만: check_errors·rules_sync·reference·examples, golden `Surrogate`·`tring`·`json`·이모지 든 7개, rt 단위 시험, `-0`/`%` 든 Node 대조 23개).

## 끝난 묶음 13: 반복문 범위 검사 제거와 작은 기능 셋 (2026-12-17, 사용자 지시)

설계 기록은 08 8장 *반복문 범위 검사 제거와 작은 기능 셋*, 숫자는 `tests/perf/README.md` 묶음 13 절. 커밋 `160a751`(속도), `eec6d99`(기능 셋).
- **반복문 두 벌 (`native/func/versions.rs`):** 계수기가 0 이상에서 시작해 커지기만 하는 반복문(`for (i = s; i < e; i++)`, `while (i < e)`·`<=`·`>`·`>=` 꼴, `j += i`처럼 양수만큼 커지는 것)을 두 번 컴파일하고, 반복문 앞 검사 하나(`e ≤ length`, 쓸 때는 혼자 쥠·불리언 꾸러미·재사용 세기 꺼짐)로 빠른 벌을 고른다. 빠른 벌은 인덱스·고유·꼴 검사가 없고 자료 포인터·길이를 한 번만 읽는다. 일반 배열·타입 배열·`BitSet`·꾸러미 `boolean[]`. `BitSet.get/set`은 컴파일된 코드 안에서 직접. 두 벌의 소유(`held`)가 다르면 내부 오류.
- **채우기 `<=`, 실수 왕복 제거, 런타임 버그:** `for (i = a; i <= b; i++) xs.push(lit)`도 채우기. 실수 연산 사이의 `bitcast` 짝 제거. `marmot_arr_push_n`이 꾸러미 `boolean[]`을 8바이트 낱말로 풀어 버리던 버그 고침(처음 release 측정에서 `numeric`이 느려져 찾음; 런타임 단위 시험 `push_n_keeps_booleans_packed`).
- **속도 (x Go, 중앙값):** numeric 1.86 → 1.22, bitsieve 1.53 → 1.17, wktransfer 2.02 → 1.20, fill 2.88 → 0.60, boolsieve 1.61 → 1.12, bitsieveBig 1.55 → 0.97, boolsieveBig 1.26 → 1.00. 나머지 프로그램은 잡음 안.
- **기능:** (4) `VecDeque`·`BTreeMap`·`BinaryHeap`의 `for...of`(시작 때 사본; 힙은 꺼내는 순서 `[priority, item]`, 트리 맵은 키 순 `[key, value]`; 덤으로 2-튜플 배열의 `for (const [a, b] of pairs)`). (5) `paths.joinPath(a, ...parts)`. (6) `json.toString(value)`/`toStringPretty`가 아무 데이터 값을 받음 — `JSON.stringify(record)`는 Node의 필드 순서(만든 순서)를 컴파일러가 늘 알 수 없어 그대로 E108, 고치기 문구는 `json.toString(value)`.
- **시험:** `tests/diff/loop-bounds`(새), `tests/diff/destructuring`, golden `stdColls`·`fsOps`·`jsonOut`, 런타임 단위 시험 하나. 덤: clippy `result_large_err`(`syntax/workers.rs`, 새 clippy에서 남) 고침.
- **안 한 것과 이유:** 반복문을 넘는 실수 변수를 Cranelift F64 변수로(고칠 곳 ~38곳, 이번 묶음 크기 밖 — 다음 후보). 줄어드는 계수기(`i--`)의 두 벌(지금은 커지는 것만). 인라인 레코드 배열의 꼴 검사 끌어올리기(`recarr indexed`에 남은 `cmp $3`). `Option` 필드의 JSON(`{"kind":"none"}`, 전부터). 범위 밖(사용자 지시): `terminate()` 중간 끊기, `MessageChannel`, `fs.lines` 보기 복사.

## 끝난 묶음 6 (동시성): 워커를 TS `Worker`로, 전달, 흘려 보내기 (2026-12-16, 사용자 지시)

설계 기록은 08 8장 *메시지 주고받기* 아래 "묶음 6에서 바뀜", 규칙은 `docs/rules/11-workers.md`.
- **쓰는 법:** `new Worker(new URL("./w.marmot.ts", import.meta.url), { type: "module" }, …능력)`, 워커 모듈은 `export function onmessage(e: MessageEvent<In>, self: DedicatedWorkerGlobalScope<Out>, …능력): void`. `w.postMessage(msg)`, `self.postMessage(msg)`(몇 번이든), `postMessage(t, [t.buffer])`(전달), `self.close()`, `w.terminate()`, 부모는 `w.receive()`. 옛 `workers.start`·능력 `Workers`는 없앴다(기능은 새 모양으로 옮김).
- **고른 것과 이유:** 옮기기 대 복사 — 혼자 쥔 값은 옮기고 나머지는 깊은 복사(결과는 늘 구조적 복제와 같음). 전달은 런타임이 참조 수를 세어 훔칠 수 있을 때만 훔친다(안전). 오류는 `ErrorEvent`로 차례대로 오고 워커는 끝난다(Deno·Node). 채널은 측정 뒤 crossbeam. 받는 쪽은 50µs 돌고 잔다.
- **새 검사 규칙:** 워커만 부르는 `onmessage`의 `e`와 `const e = w.receive()`는 그 data를 한 번 읽으면 넘겨받는다(E217 안 남, 제자리 고치기·되돌려 전달 가능). `w.onmessage =`는 E109(제목 바꿈: 이벤트 루프 콜백 포함), `SharedArrayBuffer`·`Atomics`는 E108, 워커 모듈이 자기 자신을 띄우면 E401(가져오기 고리 E117 아님). E217 고침은 형식 배열·Set에서 `new Float64Array(…)`·`new Set(…)`을 쓴다(전에는 `{ ... }`라 틀렸다).
- **시험:** 검증기 `crates/marmot/tests/workers.rs`(새 파일), 효과 `effects.rs`의 `recursion_and_workers_settle`(권한 E304까지), golden `tests/native/workers`(모듈 9개), Node 대조 `tests/diff/workers.marmot.ts`(드라이버 `driver.mjs`에 동기식 `Worker` 흉내: `structuredClone`과 transfer로), 런타임 단위 시험 3개.
- **속도 (x Go, `tests/perf/README.md` 묶음 6 절):** 왕복 `wkping` 옛 15.8배 → 2.6배, 흘려 보내기 `wkstream` 1.33 → 1.39배(잡음 안), 32MB 전달 왕복 `wktransfer` 2.2배(전달 비용은 안 보임, 격차는 원소 반복문). 워커 없는 프로그램(`fill`·`matmul`)은 그대로.
- **하지 않은 것과 이유:** `terminate`는 처리 중인 메시지를 끊지 못한다(컴파일된 코드는 중간에 멈출 수 없음 — 그 메시지가 보내는 것만 버림). `DataCloneError`는 잡을 수 없는 멈춤(marmot의 다른 TS `TypeError`처럼). 브라우저처럼 오류 뒤에도 워커가 계속 도는 방식은 안 고름. 워커끼리 직접 잇는 `MessageChannel`, `onmessageerror`(타입이 검사되므로 생길 수 없음)는 없음. `fs.lines`의 줄은 문자열 보기(view)라 메시지에 넣으면 복사된다(옮기려면 보기째 넘기는 일이 남음).

## 끝난 묶음 11: 표준 라이브러리 추가 25개 (2026-12-16, 사용자 지시)

소유자가 승인한 25개를 한 번에. 이름은 09-naming 7번에 적어 둠(Rust `std`·serde_json 이름, Node와 다르게 동작하는 `exists`/`rename`/`readFile`/`join`은 피함). 효과·권한은 기존 기능처럼 추론(E304 + 고침).
- **파일·입출력:** `fs.tryExists`, `createDirAll`, `removeFile`, `removeDirAll`, `renameTo`, `metadata`(`len`·`isDir`·`modifiedMs`), `readDir`(한 단계, `listFiles`는 계속 재귀), `readBytes`/`writeBytes`(Uint8Array), 이름공간 `paths`(`joinPath`·`fileName`·`extension`·`parent`), 새 기능 `io: Io`(`writeStr`/`writeLine`은 64 KiB 버퍼로 흘려 쓰기, `readStdin`, `readLine`, `flush`), `clock.sleepMs`/`monotonicNs`, `proc.run(cmd, args, input?)`. 새 효과 `io`(권한 없음). 골든 `fsOps`(stdin 포함), 효과 시험 `more_fs_and_io_operations_have_their_effects`.
- **JSON:** `json.toStringPretty`, `json.toWriter(w, v)`(중간 문자열 없이 BufWriter에), 형 있는 읽기 `json.asStr/asF64/asBool/asArray/asObject/isNull`, `fs.jsonLines<T>(path)`(줄 하나씩 읽어 T로 풂; 나쁜 줄은 `err`로 주고 계속). 골든 `jsonOut`, `jsonLines`.
- **TS 내장 (Node와 출력 같음):** `Set`의 ES2025 메서드(`union` … `isDisjointFrom`, `tests/diff/set-methods`), `TextEncoder`/`TextDecoder`(UTF-8만; `fatal:true`·`stream`·`encodeInto`·다른 라벨은 E205, `tests/diff/text-codec`). `Set` 자체는 이미 `Map<T, never>`로 있었고 builtins 표의 "excluded"가 낡아서 고침.
- **모음:** `list.binarySearch/chunks/windows`, 새 타입 `VecDeque<T>`, `BinaryHeap<T>`(`push(key, item)`, 키가 큰 것부터, 같은 키는 먼저 넣은 순서), `BTreeMap<K, V>`(키 string=UTF-16 순서·int·number). 한 IR 변형 `Ty::Coll(CollKind, a, b)` + 런타임 `CollObj`(태그 7). 값처럼 동작(E217, 데이터 아님), 바꾸는 메서드는 지역 변수 문장. 골든 `stdColls`, 검사 시험 `std_collections_follow_the_array_rules`.
- **빠르기 (x Go, `tests/perf/README.md` "Batch 11"):** ioout 1.09–1.26, dequeq 1.46(처음 7.4), heapq 1.04, sortedmap 2.0, jsonlread 0.69, jsonlwrite 1.10(옛 방식 0.97). 큰 발견: 런타임이 만드는 `Option`/`Result` 레코드가 호출마다 이름 목록 두 개를 만들고 문자열 표를 찾았음 → 한 번에 계산(`records.rs`), 모든 `Option` 반환 함수가 빨라짐. `make_mut`의 재사용 세기는 `MARMOT_LEAK_CHECK`일 때만. `d.front() ?? n` 같은 것은 `Option` 없이 한 번 호출. 옛 빌드와 겹쳐 재도 안 느려짐.
- **줄인 것·건너뛴 것:** `TextEncoder.encodeInto`·`encoding` 속성·`fatal`·`stream`·비 UTF-8 라벨(E205), `fs.metadata`는 `size`가 아니라 Rust의 `len`, `paths.joinPath`는 인자 2개만, `io` 표준입력은 UTF-8이 아니면 U+FFFD, 모음에는 `for...of`·`json`·`equals`·worker 전달 없음(`toVec()`/`entries()` 사용). `fs.jsonLines`와 `json.toWriter`는 시간 이득이 잡음 안(메모리만 이득) — 요청한 기능이라 둠.
- **남은 후보:** `sortedmap`이 Go의 2배(B-트리 대 해시+정렬; 걷는 중 튜플 레코드 50만 개), `ioout` 1.1–1.25배(버퍼 앞의 뮤텍스, 줄마다 템플릿 문자열), `Option<scalar>`를 레코드 없이 돌려주는 일반 방법(지금은 `?? 숫자` 패턴만).

## 끝난 묶음 10: BitSet·문자열 스캔 (2026-12-16, 사용자 지시)

새 소유자 규칙: **"이미 빨라도 더 빠르게. 이득이 측정 잡음 안일 때만 뺀다."** 작거나 "이미 Go보다 빠르다"는 이유로 건너뛰지 않는다: 만들고, 재고, 잡음 밖이면 둔다. 숫자와 표는 `tests/perf/README.md` *Batch 10*(Go 대비 배수 포함). 관련 시험만 로컬에서(`marmot-rt` 단위, `check_errors`, `golden`, `node_diff` 전체 — 묶음 9가 한 번도 안 돌린 Node 비교도 먼저 돌려 통과 확인), 전체는 CI.
- **node_diff:** 묶음 9 변경(이름 바꾸기·fill·sortByKey·sumFast·wrapAdd/Mul) 뒤 처음 돌림 — 차이 없음(41개 프로그램, Node v24.13).
- **`BitSet`(새 타입, 소유자 요청 `new BitSet(n, initial)` + get/set/count):** `new BitSet(n, initial?)`, `bs.length`, `bs.get(i): boolean`, 문장 `bs.set(i, b)`, `bs.countOnes()`, `bs.clone()`. 이름은 09-naming(Rust `BitVec`/`FixedBitSet`)대로 `count` 대신 `countOnes`; `clone`은 별칭 없이 새로 넣음(E217의 고침 글에도 추가). 배열처럼 값(복사는 `clone()`), 데이터가 아님(`json.encode`·`equals`·워커 메시지 안 됨), 범위 밖은 멈춤(`RangeError: BitSet position 130 outside 0..130`, 종료 101). 구현: 런타임 `bits.rs`(`BitObj`, 타입 배열과 같은 포인터·길이 자리), 검사기 `check/bits.rs`(`#bits.new`/`#bits.set`; 이름 `#bit.`는 비트 연산자가 이미 씀), 코드 생성 `native/func/bits.rs`(get·set·length 인라인, 리터럴 `true`/`false`는 or / and-not 하나). Node 쪽은 `tests/diff/driver.mjs`의 작은 `BitSet` 클래스. 시험: golden `bitSet`, `tests/diff/bitset`, `check_errors::bit_sets_refuse_what_differs`. 숫자: 소수 체 5M에서 `boolean[]`보다 1.4배 빠르고 Go 비트 배열의 1.35배, 2억에서 `boolean[]`보다 1.27배 빠르고 Go 비트 배열의 1.37배(Go `[]bool`보다 0.89배), 메모리 2억에서 29 MiB(`boolean[]` 263, Go `[]bool` 197).
- **문자열 (TS 정확한 UTF-16 함수 자체를 빠르게, 새 이름 없음 — 09-naming 3번):** 큰 발견 — `indexOf`/`lastIndexOf`/`includes`/`startsWith`/`endsWith`에 위치를 주면 호출마다 문자열 앞부분을 처음부터 다시 훑어서, `text.indexOf(w, at + 1)` 반복이 O(n²)였다(700 KB·2만 번에 4.5초, 한글 8.6초; 30만 줄은 5분 넘게 안 끝남). 이제 1~3 ms. 같은 결과(`tests/diff/string-scan`, 런타임 단위 시험이 순진한 UTF-16 기준과 모든 위치를 비교). 바뀐 것: `s.length`를 한 번 세어(벡터화된 한 번 훑기, 할당 없음) 문자열에 두고(`StrObj.len16`, 문자열의 둘째 낱말) `+=`가 갱신, 컴파일된 코드가 직접 읽음; ASCII 판정은 `길이 == 바이트 길이`; 긴 비ASCII 문자열은 64 단위마다 체크포인트 + 마지막 변환 기억; 짧은 비ASCII 문자열 `slice`/`substring`은 UTF-16 사본 없이 훑어서. 문자열 객체는 48바이트 그대로(캐시 필드를 둘 더한 첫 판은 ASCII `slice`·`startsWith`·`toUpperCase`가 20~50% 느려져 A/B로 잡고 고침). A/B 표는 README.
- **바이트 기반 문자열 도우미 — 만들어 재 보고 뺌:** `str.byteLen`·`str.byteAt`·`str.sliceBytes`·`str.find`를 만들어 같은 프로그램에서 TS 함수와 비교(30만 줄, 최소 15번). `byteLen` 1 ms 대 `length` 3 ms(타이머 해상도 수준; 캐시 전엔 7~10 ms였음), `find`는 `Option` 때문에 줄마다 32/38 대 16/18, 전체 텍스트 한글 36 대 80이었으나 스캔 기억 뒤 `indexOf` 34로 이점 사라짐, `byteAt`은 같거나 느림(한글 59 대 31), `sliceBytes`는 22 대 11. 넷 다 언어에 없음. `str.lines`는 안 만듦(`split("\n")`이 이미 `memmem`이고 같은 부분 문자열을 할당; Rust `lines`는 `\r`과 마지막 빈 줄도 버려서 속도가 아니라 의미 변경).
- **남은 후보:** 문자열 보기(slice가 부모 바이트를 공유; Go는 복사 안 해서 split·slice·startsWith가 아직 Go의 10배 안팎 — 남은 차이 대부분이 부분 문자열 할당), `boolean[]` 2억에서 Go보다 65 MiB 더 쓰는 이유 조사, `BitSet` 안쪽 루프의 포인터·길이 다시 읽기(Cranelift에 루프 불변 끌어올리기 없음), 지역 변수 `.length`를 루프 밖으로 끌어올리기.

## 끝난 묶음 9: 이름 규칙·이름 바꾸기·빠른 덤 (2026-12-16, 사용자 지시)

규칙은 `docs/rules/09-naming.md`(llms.txt와 `marmot init`의 AGENTS.md에도 한 줄). 옛 이름은 **모두 지움**(별칭 없음, `marmot fix` 대응 없음).
- **이름 규칙:** TS/JS 내장은 TS 이름·TS 동작 그대로(`fs` 안에서도 Node 이름은 Node처럼 동작하거나 쓰지 않음). 우리 덤은 소문자 이름공간 + camelCase. `Fast`는 결과가 TS-정확한 것과 다를 수 있을 때만. 새 타입은 PascalCase. 이름은 JS 라이브러리·제안에서 가져오지 않고 영역별로(숫자·행렬 NumPy, 문자열·정수·Option/Result·파일 Rust, 겹치면 Rust).
- **바뀐 이름:** `str.len`→`str.charCount`, `str.slice`→`str.sliceChars`, `str.compare`→`str.cmp`, `json.parse`→`json.fromStr`, `json.stringify`→`json.toString`, `simd.min/max`→`simd.minimum/maximum`, `simd.minOf/maxOf`→`simd.amin/amax`, `fs.readText`→`fs.readToString`, `fs.writeText`→`fs.writeString`(Rust의 `fs::write`는 Node의 `fs.write`와 부딪쳐서 `writeString`; `readToString`과 짝), `fs.readLines`→`fs.lines`(Node `FileHandle.readLines`와 같은 이름을 피함), `fs.createWriteStream`→`fs.createWriter`, `fs.createAppendStream`→`fs.appendWriter`, 타입 `WriteStream`→`BufWriter`(Rust), 메서드 `write`→`writeStr`, `end`→`finish`(Node의 `write`는 boolean을, `end`는 스트림을 돌려줘서 동작이 다름), `writeLine`은 그대로. `rand.uuid`는 지우고 TS 그대로의 `crypto.randomUUID()`(효과 `rand`, 권한 `rand`; 전역이라 시험에서 시드되지 않음 — 시드된 v7은 `rand.uuidV7(clock)`).
- **새로 넣은 것(A/B로 이득 확인):** `for (…) xs.push(리터럴)` 루프를 채우기 한 번으로(`src/fill.rs`, 런타임 `marmot_arr_push_n`; 0을 빈 배열에 넣을 땐 0으로 채워진 메모리를 그대로 받음), `list.sortByKey(xs, key)`(안정 정렬, 키는 원소당 한 번; int·number·string 키), `simd.sumFast`(CPU 벡터 폭 합, 끝자리가 CPU마다 다를 수 있음), `wrapAdd`/`wrapMul`(64비트 감김 정수; 결과가 2^53을 넘을 수 있음 — 해시·카운터용).
- **안 한 것 (묶음 10에서 뒤집음):** `BitSet`과 바이트 기반 문자열 도우미를 "이득이 작다"며 미뤘으나, 소유자 규칙("이미 빨라도 더 빠르게; 측정 잡음 안일 때만 뺀다")으로 묶음 10에서 만들어 재 봄.
- **알려진 것:** `ranges` 등 분석은 `fill`을 보지 않는다(`fill`은 코드 생성 직전 IR에서만 바뀜). `tests/diff/driver.mjs`의 Node 대응(`list.sortByKey`, `simd.sumFast`)은 perf용 모양.

## 끝난 묶음 6: 런타임 오류 메시지 (2026-12-16, 사용자 지시)

기록과 고른 이유는 08 8장 *런타임 오류 메시지: 값과 호출 경로*, 읽는 법은 `docs/rules/08-runtime-errors.md`(llms.txt·`marmot init`의 AGENTS.md에서 가리킴). Windows에서만 시험(관련 시험만; 전체는 CI).
- **한 것:** (1) 멈춤·잡히지 않은 예외·스택 넘침에 `    at 함수 (파일:줄:열)` 호출 경로(열 개까지, 그 뒤 `...`). 호출 때 비용 0: 컴파일러가 `set_srcloc`으로 위치를 달고 함수 표(`native/frames.rs`)를 쓰고, 런타임(`marmot-rt/src/frames.rs`)이 실패 때만 스택을 훑는다. (2) 피연산자·받은 값을 메시지에: `marmot_panic(code, a, b)`, 덧셈·뺄셈·곱셈·음수·`intDiv`·`%`, 정확하지 않은 `int`, `with`·`toFixed`·`repeat`·기수, 십진수 연산, 타입 배열, 테이블 행. (3) `main(): int`에서 잡히지 않은 예외가 `0`으로 조용히 끝나던 것을 고침(이제 보고 + 종료 코드 1). (4) `marmot test`는 멈춘 시험에 호출 경로를, 예외로 끝난 시험에는 던진 `파일:줄:열`을 보여 준다. (5) golden 12개의 기대 stderr 갱신, 새 golden `runtimeTrace`(메서드·클로저·깊은 재귀·예외·행 읽기·잡힌 예외).
- **속도:** 같은 기계에서 옛 빌드와 번갈아 잰 recursion 중앙값 154/179/175 → 157/170/174 ms(차이 없음), 프로그램 크기 +10 KB(6 MB 중). 표는 `tests/perf/README.md` *Batch 6*.
- **안 한 것 / 다음 후보:** 프로그램이 읽는 `error.stack`(오류 값에 필드를 더하면 모든 `new Error`가 커짐), 다시 던져도 처음 던진 자리를 유지(지금은 다시 던진 자리), Linux·macOS 스택 넘침 메시지, 다른 OS에서 스택 훑기(x86-64·aarch64 call 판별 코드는 넣었으나 Windows x64에서만 시험), 파일 이름을 `marmot check`와 같은 경로로(지금은 모듈 id), `json.encode`의 "union variant" 정지에 값 모양 넣기.

## 끝난 일: 검증된 크레이트 도입 (2026-12-16, 사용자 지시)

런타임(`marmot-rt`)에서 직접 짠 코드를 크레이트로 바꿈. 관련 시험(`marmot-rt` 단위, `golden`, `node_diff`, 새 `tests/diff/string-search-numbers`)만 로컬에서 돌렸고 전체는 CI.
- **ryu-js**: `js_num`(Number.prototype.toString)의 직접 짠 자릿수 + `even_tie`/`trim_zeros`를 `ryu_js::Buffer::format_finite`로 대체(ECMAScript 명세 알고리즘).
- **memchr**: `includes`·`indexOf`·`lastIndexOf`·문자열 `split`을 `memmem`으로; `utf16_len`은 ASCII면 바이트 길이.
- **foldhash**: `Map`의 `ints`/`strs` 색인과 런타임 내부 `HashMap`들을 `foldhash::fast::RandomState`로(순서는 `keys` Vec이 정하므로 출력 결정성 그대로).
- **건너뜀**: `regress`(이미 사용 중), `hashbrown`(표준 `HashMap`이 이미 hashbrown이라 이득 없음; 해서만 foldhash 붙임), `gemm`(묶음 5).
- 눈에 띄는 속도 변화는 없음(5개 perf 프로그램은 잡음 안). 알려진 병목: `Map.delete`가 O(n)(`values_mut`로 뒤 색인을 당김) — 묶음 5 후보.

## 끝난 묶음 4: 성능 기초 (2026-12-16, 사용자 지시)

기록과 고른 이유는 08 8장 *성능 기초*, 규칙은 `docs/rules/04-standard-functions.md`(타입 배열·`simd`)·`05-capabilities.md`(`ffi`), 표는 `docs/builtins/typed-arrays.md`·`docs/builtins/simd.md`, 숫자는 `tests/perf/README.md` *Batch 4*. Windows에서만 시험(관련 시험만; 전체는 CI). 커밋 `22cad3b`(mimalloc), `f40370c`(배열 인라인·`none` 하나), `e49cf54`(참조 세기 인라인·레코드 할당 한 번), `d0bfe1f`(구간 분석으로 넘침 검사 없앰), `9d91ab1`(타입 배열·simd·FFI).
- **한 것:** 런타임 할당기 mimalloc; 배열 읽기·쓰기·`push`와 `xs[i] ?? d`·`if (xs[i])`를 기계어 안에서(`RVec` 고정 배치); `dup`/`drop` 인라인; `int` 지역 변수 구간 분석(`native/func/ranges.rs`)으로 ±2^53 안이 보이는 `+ - *`는 검사 없이; 타입 배열 9종(TS/Node와 같은 결과, `tests/diff/typed-arrays`), `simd` 이름공간(4줄 고정 덧셈 순서), C 함수에 타입 배열 포인터. 지나가며: `new Map<K, V>()` 타입 인자가 키 규칙 검사를 안 거치던 구멍.
- **숫자(같은 기계·같은 때, 중앙값 ms, 전→후):** strings 460→214, sort 315→276, counting 314→254, recursion 1519→782, numeric 5504→282(19.5배, 이제 Node 526보다 빠름). 이날 기계가 2026-12-15 표보다 약 1.8배 느렸다(Node 열 비교) — 같은 표 안에서만 비교.
- **언박싱 범위:** 값은 원래 i64 워드(정수 그대로, `number`는 비트, 참거짓)라 지역 변수·필드·배열 원소의 `int`/`number`/`boolean`은 이미 박싱이 없었다. 남은 박싱은 `Option`(`T | undefined`)이 레코드인 것 — `xs[i]`의 즉시 사용은 이번에 레코드 없이 했고, 일반 `Option`/`T | null`의 널 포인터 표현은 묶음 5로.
- **안 한 것 / 다음 후보(묶음 5):** `Option`·`T | null`을 널 포인터로(트리 `recursion`의 남은 시간 대부분), Perceus 빌림 추론(묶음 0–6 뒤로 미룸, 사용자 지시), 코드 생성 단계의 기호 범위 검사 제거(`i < xs.length` 사실 — 지금은 검사기의 선형 증명(`#arr.get`)과 즉시 사용 융합만), 타입 배열 콜백 메서드(`map` …)·`subarray` 뷰·워커 메시지·`json.decode`, C가 쓰는 버퍼, 레코드 256필드 이상에서 불멸 비트와 겹침(전부터), 다른 OS CI 확인.

## 끝난 묶음 3: 효과 추론과 패키지 권한 (2026-12-15, 소유자 결정)

기록과 고른 이유는 08 8장 *효과 추론과 패키지 권한*, 규칙은 `docs/rules/05-capabilities.md` *Effects and permissions*, 오류 쪽 `docs/errors/E304.md`. Windows에서만 시험(관련 시험만; 전체는 CI). 커밋 `cf3b34d`~.
- **한 것:** (1) 화살표 함수가 능력을 붙잡을 수 있음(전에는 E301 — 함수 값이 효과를 낼 길이 없었음), golden `capClosures`. (2) 새 능력 `env: Env`(`env.get`)·`proc: Proc`(`proc.run`, 셸 없음), golden `envProc`. (3) `crates/marmot/src/effects.rs`: 표시 없는 효과 추론(Koka식 고정점, 함수 타입 매개변수 = 효과 변수, 따라갈 수 없는 함수 값은 같은 매개변수 개수의 모든 함수 값으로 묶음), 경로·URL·이름을 글자 조각으로 추적(매개변수는 부르는 곳에서 채움, 재귀 묶음에서만 넓힘). `marmot check --effects`와 LSP hover가 보여 줌. (4) `marmot.json` `"permissions"`(Deno 이름 `read`·`write`·`net`·`env`·`run`·`ffi` + `clock`·`rand`·`db`, 패키지는 `"packages"`), 컴파일 때 검사, 빠지면 E304 + `marmot.json`을 고치는 기계 적용 고치기 하나(`Edit.other_file`, `marmot fix`가 씀). (5) C 선언은 `ffi` 뒤 능력 매개변수로 효과를 선언. (6) 시험 함수가 `clock`(2026-01-01T00:00:00Z에 고정)·`rand`(고정 시드, `fastrand`)를 받음 — 능력 값 1이 가짜 표시. (7) `marmot init`이 빈 `"permissions"`, `apps/todo-api/marmot.json`, llms.txt·init AGENTS.md·README·AGENTS.md 갱신.
- **결정:** 능력 = 할 수 있는 권한(그대로), 추론 = 실제로 하는 일(더 잘게), 권한 = 패키지의 허락 목록. `marmot.json`이 없으면 검사 안 함, 있는데 `"permissions"`가 없으면 아무것도 허락 안 함. 권한은 프로젝트의 `marmot.json`에만(패키지가 스스로 못 줌). 효과는 프로젝트 + 인자가 정해지기 전에 거쳐 간 패키지의 권한이 필요, 콜백 효과는 콜백을 쓴 쪽 것. `log`는 권한 없음. 시험 파일은 권한 검사 밖. 런타임 샌드박스 없음.
- **안 한 것 / 다음 후보:** 리다이렉트 검사(서버가 고름 — 문서에만), 레코드 필드 문자열 추적(`this.dir`은 모름), 함수 단위 권한(지금은 패키지 단위), 08 3.3.6의 "GET 처리 함수가 `db.write`면 오류" 같은 효과 규칙, `clock`을 시험에서 움직이기(`advance`; 지금은 멈춘 시계), `--effects`의 JSON 출력, 패키지가 자기 `marmot.json`에 필요한 권한을 적고 `marmot add`가 보여 주기(지금은 E304가 알려 줌), LSP 코드 액션으로 E304 고치기. 다른 OS CI 확인 안 함.
- **로컬 주의:** 이 작업 폴더는 일부 파일이 CRLF로 체크아웃되어 있어 `init_command` 시험이 템플릿 줄바꿈 때문에 로컬에서만 실패했었다(인덱스는 LF, CI 무관) — 템플릿 두 파일을 LF로 바꿔 해결(내용 변화 없음).

## 끝난 묶음 0: 이름 `mmx` → `marmot`, 영어 진단 (2026-12-15, 소유자 결정 2026-12-14)

- 목표(08 맨 위): AI 에이전트가 쓰는 언어가 먼저, AI 소프트웨어를 만드는 언어가 다음. 자리는 "TypeScript를 위한 Mojo"(이벤트 루프·`Promise`·npm 없음).
- 이름: 모든 `mmx`를 `marmot`으로(CLI, 크레이트, `marmot.json`·`marmot.lock`, `MARMOT_*`, 런타임 기호 `marmot_*`, VS Code 확장 — `*.marmot.ts`를 `files.associations`로 가져가 VS Code 내장 TS 검사가 오류를 내지 않게). 오류 코드 `MARMOT-E###`(번호 그대로).
- 진단·CLI 출력·런타임 메시지를 영어로(약 1,100줄). `--format json`에 `end_line`·`end_column`, 고치기 `edit`에 `applicability`(`machine-applicable`/`changes-ts-behavior`)와 `note`를 더했다.
- 문서: `docs/marmot-rules.md`·`docs/reference/`는 영어, 나머지(소유자가 읽음)는 한국어.
- 아직 안 한 것: .vsix를 다시 만들지 않음(`editors/vscode`에서 `npm run package`), LSP 코드 액션(고치기를 편집기에서 적용)은 없음, 다른 OS CI는 보지 않음(Windows에서만 시험).
- 추적하지 않던 `crates/marmot/src/loops.rs`(`while` 검사기 초안)는 묶음 1에서 완성했다.

## 끝난 묶음 1: `while`·`do...while`과 경고 (2026-12-15, 소유자 결정 2026-12-14)

자세한 기록은 08 8장 *반복문 `while`과 경고*, 규칙은 `docs/marmot-rules.md` 3절 *Loops*·*Warnings and `--strict`*. 요약:
- `while`·`do...while`·`while (true)`를 TS와 똑같이 돌린다(네이티브 `run_loop`·`run_do`, 누수 0·검사 모드 통과).
- 끝남 검사 `loops.rs`: 조건에서 측정값을 추측하거나 `decreases(식);`(반복문 본문 첫 문장), 몸통 한 바퀴를 갈래마다 기호로 따라감. 보이면 LSP hover, 못 보이면 경고 E400. `while (true)`는 경고 없음.
- 진단에 경고 등급(`Diagnostic.warning`): 글·JSON(`severity`)·LSP·종료 코드(경고는 실패 아님)·`--strict`. E405도 경고, 기저 경우 없는 재귀만 오류.
- 남은 일: 측정값 추론 넓히기(사전식 `decreases(a, b)`, `?:` 값 따라가기, `Map` 크기), LSP 코드 액션으로 `decreases` 넣기, `--strict`를 `marmot.json` 설정으로, 다른 OS CI 확인, .vsix 다시 만들기.

## 끝난 묶음: 메모리·FFI 안전 시험 (2026-12-13, 커밋 `8c5a8d8`~`7a61c5f`)

자세한 기록은 08 8장 *메모리·FFI 안전 시험*. 요약:
- 검사 모드 `MARMOT_RC_CHECK=1`(푼 값은 메모리를 돌려주지 않고 독 표시 → 다시 쓰면 종료 코드 102), 요청·워커 메시지 단위 누수 검사(`MARMOT_LEAK_CHECK=1`). golden 전체를 두 모드로, 서버 시험·`marmot test`를 검사 모드로 돌린다.
- `marmot-rt` 단위 시험 + Miri(`MIRIFLAGS="-Zmiri-ignore-leaks -Zmiri-permissive-provenance" cargo +nightly-x86_64-pc-windows-gnu miri test -p marmot-rt`).
- ASan·페이지 힙은 건너뜀(이유는 08). 관리자 권한 컴퓨터에서 `gflags /p /enable … /full`로 golden 돌리기가 남음.
- 무작위 프로그램 `crates/marmot-cli/tests/random_programs.rs`(시드 생성기, 네이티브 두 모드 + Bun 차등). 손으로 돌린 묶음: 시드 1000~1299 통과(생성기 확장 전), 확장 뒤 1~40 통과. 더 돌리기: `MARMOT_RANDOM_PROGRAMS=300 MARMOT_RANDOM_SEED=2000 cargo test -q --test random_programs`(Windows에서 프로그램당 몇 초 — 새 실행 파일 검사 때문).
- FFI 경계 `tests/ffi/edges` + `crates/marmot-cli/tests/ffi.rs`(PATH의 gcc·ar).
- 찾아 고친 버그 6개: (1) `equals(x, x)`에서 `&mut` 두 개(Miri), (2) 좁힌 유니온 펼치기가 네이티브에서 실패, (3) 문자열 리터럴 유니온에 문자열 메서드 없음, (4) `marmot run`이 `--link`를 못 받음, (5) 멈춘 요청마다 스레드가 쌓임(Windows는 `ExitThread`로 고침, Linux·macOS는 그대로 — 남은 일), (6) `[{…}, r]`이 `R[]`이 아니라 유니온 배열.
- 남은 일: Linux·macOS에서 멈춘 스레드 정리(5), 페이지 힙, 생성기에 워커·HTTP 핸들러·decimal 넣기.

## 끝난 묶음: 줄어드는 재귀 (2026-12-13, 커밋 `728578d`, Dafny식)

자세한 기록은 08 8장 *줄어드는 재귀*, 규칙은 `docs/marmot-rules.md` 3절. 요약:
- 자기 재귀를 받는다: 모든 자기 호출에서 같은 측정값이 줄어야 한다(구조: 매개변수의 일부 / 정수: `n`·`xs.length`·`한계 - i`가 0 이상이고 1 이상 줄어듦). 못 보이면 `MARMOT-E405`, 인자마다 이유를 말한다. 상호 재귀·자기를 워커로 시작하기는 E401 그대로.
- 철자 `decreases(식);`(본문 첫 문장, 표준 함수, 실행 때 아무것도 안 함). 구현 `crates/marmot/src/decreases.rs`, 검증기 `check_fn` 끝에서 부른다(호출 이름은 모듈 붙은 이름 `파일#f`로 비교).
- 런타임: `main`을 256 MiB 스택 스레드에서, 서버·워커 스레드 64 MiB. Windows에서 스택 넘침은 `marmot: stack overflow (recursion too deep)` + 101.
- 시험: `check_errors.rs`의 `decreasing_recursion`, golden `tests/native/recursion`(Bun과 같음), `crates/marmot-cli/tests/deep_recursion.rs`.
- 작업 중 찾아 고친 것(커밋 전): 처음 붙였을 때 검사가 아무것도 거부하지 않았다(호출 이름이 `파일#f`라 짧은 이름과 비교가 늘 틀림); 자기 호출을 E401에서 빼자 `workers.start(자기)`도 빠져나갔다(다시 E401).
- 남은 일: 사전식 측정(`decreases(m, n)`, 아커만), 상호 재귀(함께 줄어드는 측정), Linux·macOS의 스택 넘침 메시지(지금은 OS 신호), 측정값 추론을 더 넓히기(사실 셋 이상의 합, `Map` 크기).

## 끝난 묶음: TS와 다르게 도는 마찰 줄이기 (사용자 지시 2026-12-13 "3가지 다 넣고 재귀작업 다음으로 하자")

세 가지를 모두 넣었다. 자세한 설계와 고른 이유는 08 8장 *TS와 다르게 도는 마찰 줄이기*, 규칙은 `docs/marmot-rules.md` 3절 *값 바꾸기*·1절 `marmot fix`·7절. Windows에서만 시험.
1. **숫자** (커밋 9f9c8cf): 모든 `int`는 TS 수가 정확히 담는 값. 리터럴 E213(TS가 읽는 값으로 고치기), `+ - *`·`intDiv` 결과는 실행 중 멈춤(`int result not exact as a TS number`), `toInt`·`json.decode`·C 반환값도 같은 규칙, 2^53 위는 TS처럼 찍음.
2. **값 의미**: 지역 변수에서 `push`·`unshift`·`pop`·`shift`·`splice`·`sort`·`reverse`·`xs[i] = v`·`p.f = v`·`new Map`·`m.set`·`delete`·`clear`. 바뀌는 것은 그 변수 하나(Perceus가 혼자면 제자리). TS와 결과가 다를 수 있으면 거부: `crates/marmot/src/mutation.rs`(E217, E403, 언제나 새 값을 돌려주는 함수는 고정점으로 계산). golden `tests/native/mutation`(Bun과 같음), 시험 `local_changes_agree_with_ts`.
3. **고칠 코드 + `marmot fix`**: `Diagnostic.edit`(자리 + 글·소스 조각), `diag::apply_edits`, `marmot fix 파일…`(회차마다 다시 검사). 시험 `crates/marmot-cli/tests/fix_command.rs`, `exact_edits_keep_the_ts_meaning`.
- 작업 중 찾아 고친 것: 음수 리터럴의 E213 문구가 `-`를 빠뜨림; 복합 대입 `x /= y`에 틀린 바꾸기가 붙을 수 있었음(옛 값의 자리를 문장 전체로 둠); 값 없는 `return;`(낮추기가 버림)이 든 `forEach`를 `for...of`로 바꿔 뜻이 바뀔 뻔함(바꿀 자리 안에 바꾸기 없는 오류가 있으면 바꾸기를 거둠); 사용자 함수의 결과를 모두 "공유된 값"으로 봐서 `const xs = evens(10); xs.push(…)`가 거부됨(새 값을 돌려주는 함수 계산).
- 남은 일: LSP 코드 액션(같은 `edit`을 VS Code "빠른 수정"으로), 두 단계 이상 필드 대입(`q.p.x = v`를 바로 받기), `xs[i] += …`, 매개변수 바꾸기의 바꾸기(새 이름 짓기), 반복문 안 담기·바꾸기의 더 정밀한 판단(지금은 같은 반복이면 거부), `const ys = xs; xs = [...xs]; xs.push(…)`처럼 다시 묶어 떼어 놓은 뒤의 바꾸기(지금은 거부). 깊은 재귀 스택 넘침은 Windows 메시지로 다룸; 꼬리 호출을 반복으로 바꾸기는 하지 않음.

## 끝난 묶음: 검토에서 찾은 버그 넷과 README (사용자 지시 2026-12-13 "4가지와 readme")

넓은 레코드(필드 65개 이상, 커밋 `fb8a8b4`), UTF-16 단위의 `split("")`·`replaceAll("")`·정규식과 가르기 멈춤, `str.cmp`를 UTF-16 순서로(문자열 `<` 바꾸기가 정확해짐), `dec.round`, README의 "기본 불변" 문구. 자세한 것은 08 8장 *검토에서 찾은 버그 넷과 README*.
- 다음으로 제안된 것 중 AI 작성 7과제 다시 재기는 아직 하지 않음(사용자 확인 전). `while`은 묶음 1에서 넣었다.

## 끝난 묶음: 검토 지적 해결 (사용자 지시 2026-12-14 "검토 지적 만 해결")

E217이 `some(xs)`·`ok`·`unwrapOr`·`[xs].filter`·`[...[xs]]`로 붙잡은 값을 놓치던 것, 2^53 위 `intDiv`(이제 TS `Math.trunc(a/b)`와 같음), 실수 찍기의 반 동점(JS처럼 짝수), `for`의 `i++`·`range`의 2^53 검사, `json.decode`의 반올림(이제 오류), `marmot fix`가 TS 동작을 바꾸는 고치기를 `주의:`로 알림, 낡은 문서(builtins 18·58줄, 한 장 요약, 08). 모두 실제 프로그램으로 먼저 확인했다. 자세한 것은 08 8장 *검토 지적 해결*.
- 남긴 것: `-0`(`toFloat(0 * -1)`이 `0`; `1.0 / …`·`Math.atan2`에서만 보임). 막는 비용이 커서 문서로만 알림(한 장 요약 7절, `toFloat` 설명).

## todo-api를 만들며 드러난 불편·빠진 기능 (2026-12-13, 이번 작업의 핵심 결과)

`apps/todo-api`(GET·POST·PATCH·DELETE, SQLite)는 검증기를 한 번에 통과했고 동작도 맞았다. 대신 아래가 걸렸다. 위가 더 급하다. **1~10, 12~15는 고쳤거나 문서로 정리했다(위 9·10).** 남은 것은 11.

1. (고침) **`db`에 지우기가 없다.** `DELETE`를 `deleted: boolean` 필드로 흉내 내고, 읽는 곳마다 걸러야 했다(`live()` 도우미). `db.delete(t, id): Result<T, DbError>`가 필요하다.
2. (고침) **`db`에 조건 조회가 없다.** 목록·검색은 `db.all` 뒤 메모리에서 `filter` — 행이 많으면 요청마다 전부 읽는다. 최소한 정렬·개수 제한, 나아가 필드 같음 조건.
3. (고침) **JSON 본문을 타입으로 바로 읽을 수 없다.** `json.fromStr` → `json.get` → `kind` 검사를 필드마다 손으로 쓴다(`field()` 도우미, 타입 검사 분기). 런타임에는 이미 타입 설명으로 JSON을 값으로 바꾸는 코드(함수 진입점)가 있으니 `json.decode<T>(text): Result<T, string>`을 열면 줄 수가 크게 준다.
4. (고침) **응답이 늘 JSON이고 헤더를 못 준다.** `204 No Content`, `201`의 `Location`, CORS, 텍스트·HTML 응답이 안 된다. 요청 헤더도 못 읽는다(인증 토큰, `Content-Type` 검사 불가).
5. (고침) **`handle` 안에서 실행 중 멈춤이 서버 전체를 끝낸다.** int 넘침·DB 오류가 나면 프로세스가 101로 끝난다. 그 요청에만 500을 돌려주고 계속 받는 쪽이 맞다.
6. (고침) **테스트 함수가 능력을 받을 수 없다.** `test…(): Check[]`는 매개변수가 없어서 `db`를 쓰는 `handle`을 `marmot test`로 시험할 수 없다. 지금은 밖에서 HTTP로만(Rust 시험) 확인한다. 테스트용 메모리 `db`를 넘겨주는 길이 필요하다.
7. (고침) **필드 경로로는 타입이 좁혀지지 않는다.** `if (r.value.kind !== "string") return …; r.value.value`가 E201이라 `const j = r.value;`를 한 번 더 써야 한다(좁히기는 `const`·매개변수만).
8. (고침) **라우트 인자 꺼내기가 번거롭다.** `http.match`가 `Map`을 돌려줘서, 패턴에 있어 반드시 있는 `:id`도 `unwrapOr(m.value.get("id"), "")`로 꺼낸다.
9. (문서로 정리) **길이 검사 단위가 헷갈린다.** "제목 1~200자"를 `title.length`(UTF-16)로 쓸지 `str.charCount`(코드 포인트)으로 쓸지 매번 골라야 한다(이모지는 2로 셈).
10. (고침) **로그를 남길 수 없다.** `handle`에는 stderr도 `console`도 없다(전역 I/O 금지). 요청 로그용 능력(예: `log: Log`)이 필요하다.
11. (고침) **요청을 하나씩만 처리한다.** 느린 요청 하나가 모두를 막는다(동시성 없음 — 1단계 결정 Q10). 작은 내부 도구에는 충분.
12. (문서로 정리) **`json.encode`의 필드 순서가 이름 순이다**(`{"done":…,"id":…,"title":…}`). JS `JSON.stringify`는 적은 순서라 TS 습관과 다르다(결정론 때문에 고른 규칙이지만 문서에 더 드러낼 것).
13. (고침) **id 만들기:** `rand.uuid()`뿐이라 정렬용으로 `clock` 능력과 `createdMs` 필드를 따로 둬야 했다.
14. (고침) **실행 파일 크기:** Windows 기준 디버그 빌드 `marmot`로 69MB, 릴리스 16MB, 디버그 정보를 떼면 7.1MB. `marmot build`가 떼는 선택(`-s`)이 있으면 좋다.
15. (문서로 정리) (언어 밖) Windows Git Bash의 `curl -d '한글'`은 UTF-8이 아니게 보내 400이 난다 — 서버는 맞게 거부한 것. 파일로 보내면(`--data-binary @body.json`) 된다.

## 끝난 묶음 2a: TS 문법·타입 열기 (2026-12-15, 사용자 지시)

원칙: marmot이 받는 TS 문법은 Node와 같은 결과, 다르게 돌 것은 고치기가 달린 오류. 기록은 08 8장 *TS 문법·타입 열기*, 표는 `docs/ts-syntax.md`(영어), 규칙은 `docs/marmot-rules.md`.
- `number` = JS 수(`float`). 정수 리터럴·길이는 `int`이고 섞이면 실수로, `/`는 늘 실수.
- `null`·`undefined`는 타입을 둘로(`T | null`, `T | undefined` = `Option<T>`), 런타임 표현은 `Option`과 같음. `?.`·`??`·`??=`·있음 검사 뒤 좁히기.
- 참거짓 조건, 문자열+수, 문자열 비교, 비트 연산·`**`, `interface`(+`extends`), 구조적 타입(레코드 복사), `enum`, 튜플, `as`(넓히기)·`as const`·`satisfies`, 구조 분해, 선택·기본값 매개변수, 맨 위 화살표 함수, 안쪽 함수(붙잡기 없음).
- 거부 + 고치기: `async`/`await`/`Promise`(지움), npm `import`(`marmot add`), 상대 경로 확장자, `T | null | undefined`, `null`↔`undefined` 바꾸기, `xs[i].f` → `xs[i]?.f`.
- Node 대조 도구: `tests/diff/*.marmot.ts` + `crates/marmot-cli/tests/node_diff.rs`(Node 22.6+ `--experimental-transform-types`; 누수·검사 모드도). 2b·2c는 여기에 파일만 더하면 된다.
- 다음: ~~**2b** 클로저·함수 식·예외~~(끝, 아래), **2c** 남은 내장 함수·서로 부르는 재귀. 2a에서 남긴 것: 숫자 `switch`, 반복문 몸통에서 값을 넣은 `let`의 좁히기, 배열의 구조적 타입, `enum` 거꾸로 찾기, `xs[i]`를 `T`로 보기. 다른 OS CI는 보지 않음(Windows에서만 시험).

## 끝난 묶음 2b: 클로저와 예외 (2026-12-15, 사용자 지시)

기록은 08 8장 *클로저와 예외*. 새 크레이트 없음.
- 클로저: 붙잡기는 값 복사, 붙잡은 뒤 그 변수를 바꾸면 E218(그래서 TS와 결과가 같음). 함수를 담는 재귀 타입 E406. 구현은 `crates/marmot/src/closures.rs`(끌어올리기 `lift`, `finally` 풀기 `split_finally`).
- 예외: `Error`와 하위 클래스만 던짐(E201), `catch (e)`는 `Error`, `instanceof`로 좁힘. 구현은 `crates/marmot/src/errors.rs`(표준 `Error`, 오류 클래스 준비, 던짐 분석, ANF 풀기)와 `native/func.rs`(부른 뒤 예외 칸 검사, `catch`로 점프), 런타임 `marmot_throw`·`marmot_exc_*`.
- 2c로 남긴 것: 던지는 콜백을 받는 표준 함수(지금 E102), `finally`를 건너뛰는 `return`·`break`(E102), 오류 클래스 메서드·`stack`·`cause`, 던질 수 있는 조건의 `do...while`, 이름 붙은 함수 식(E113), `const` 클로저 직접 호출 최적화.

## 끝난 묶음 2c (a): 남은 TS 내장 동작 (2026-12-15, 커밋 `a3b5bad`)

모두 Node와 같은 결과이고 `tests/diff/`에 Node 대조 파일이 있다(`switch-enum`, `set-map`, `sort-order`, `closures-state`, `parse-number`).
- 숫자 `switch`(`===`, NaN은 어느 `case`와도 안 맞음), `enum` 거꾸로 찾기(`Level[n]`), `String(x)`와 `"a" + undefined`(템플릿과 같은 ToString), `forEach`(그 자리에 쓴 화살표 함수; Array·Map·Set).
- `Map<number, V>`와 `Set<T>`(= 값 없는 Map, `Map<T, never>`; SameValueZero: `-0`은 `0`, NaN은 한 키). 키는 `int`·`float`·`string`. `new Set()`은 E217에서 새 값으로 본다(`mutation.rs` `fresh`).
- `Number(s)`·`parseInt(s, radix?)`·`parseFloat(s)`·`Number.parseInt/parseFloat`: 인자는 `string`(다른 타입은 E201), 결과는 `number`이고 실패하면 NaN, Node와 같다. 구현은 `syntax.rs` `call`이 `str.parseNumber`·`str.parseInt`·`str.parseFloat` 표준 호출로 바꾸고, 런타임 `marmot_str_to_number`·`marmot_parse_int`·`marmot_parse_float`. `toInt`·`str.toFloat`는 그대로 `Option`을 돌려준다.
- 공유 가변 변수 클로저: `crates/marmot/src/cells.rs`가 붙잡힌 뒤 다시 대입되는 `let`을 칸(cell)으로 만든다. **`let count = 0; const inc = () => count++;`는 E218이 아니고 통과하며 TS와 같은 결과를 낸다**(2026-12-15 확인, `marmot run`이 `2` 출력). E218은 붙잡힌 변수를 제자리에서 바꿀 때(`xs.push`, `p.f = v`, `m.set`)와 함수 값을 담은 공유 변수에만 남는다.
- 위 작업이 끝나기 전 상태(이전 세션이 한도에서 멈춤)로는 `cargo build`가 안 됐었다(`to_int32` 중복, `key_kind` 인자). 지금은 검증 명령 종료 코드 0.

## 끝난 묶음 2c (b): 남은 내장 함수·서로 부르는 재귀·fix·llms.txt·init (2026-12-15)

모두 Windows에서만 시험. 기록은 08 8장 *서로 부르는 재귀와 남은 내장 함수*.
- **내장 함수** (Node 대조 `tests/diff/search-positions`, `number-format`, `arrays-more`): 문자열·배열 `indexOf`/`lastIndexOf`/`includes`/`startsWith`/`endsWith`의 시작 위치 인자, 리터럴 깊이 `flat(n)`(0~8, `flat()` 반복으로 낮춤), 전역 `isNaN`/`isFinite`(숫자 인자는 `Number.isNaN`으로 낮춤), `toString(radix)`(V8 `DoubleToRadixCString` 이식), `toPrecision`, `toExponential`. 크레이트를 더하지 않았다: ryu-js는 이미 있는 `js_num`(수→글)이 Node와 같아 쓰지 않았고, `toPrecision`/`toExponential`은 `toFixed`처럼 정확한 10진 전개(`{:.800e}`)에서 반올림. **알려진 구멍:** 2^53 이상 수의 `toString(radix)`는 기수가 2의 거듭제곱이 아니면 V8이 자릿수를 채우는 규칙(Node 24에서 여러 문턱을 맞춰 보았으나 일치하는 단순 규칙이 없음)을 못 맞춰 실행을 멈춘다(RangeError 메시지). `JSON.stringify`는 TS 호환 세션에서 지원.
- **서로 부르는 재귀:** E401은 "워커를 고리 안에서 시작"만 남았다. `decreases::check_group`(호출 그래프의 강연결 묶음): 모든 멤버에서 **같은 매개변수 자리**(부분/`int` 값/길이)가 멤버 사이의 모든 호출에서 줄어야 한다. 못 보이면 경고 E405, 묶음 전체가 기저 경우 없이 서로만 부르면 오류. `decreases(식)`은 자기 호출에만. `number` 매개변수는 줄어듦을 보일 수 없다(`int`를 권하는 문구). 한계: 자리가 함수마다 다르게 줄거나(아커만식) 사전식 측정은 경고로 남는다. golden `tests/native/mutualRecursion`, Node 대조 `tests/diff/mutual-recursion`, `check_errors.rs` `mutual_recursion`.
- **`marmot fix`**: 새로 정확한 고치기가 붙은 것: `throw "text"`/숫자/불리언 → `throw new Error(…)`(E201), `s[i]` → `s.at(i)`(E107), `s.charCodeAt(i)` → `s.codePointAt(i)`, `s.substr(a, n)`(음수 아닌 리터럴) → `s.slice(a, a + n)`(E205). TS 동작이 바뀌는 것은 `주의:`로 알린다. 시험 `fix_command.rs` `marmot_fix_rewrites_string_and_throw_habits`. 고치기가 없는 것(이유): `x!`(대체값을 모름), `a || b`(`??`와 뜻이 다름), `x++`를 식 안에서 쓴 것(문장 끌어올리기 필요), `xs.fill(v)`, `Array.from`/`Object.keys`/`JSON.parse`(받는 값 타입을 몰라 정확하지 않음), E218(`xs.push(x)` → 다시 묶기는 IR에서 원문 조각을 만들기 어려움).
- **`llms.txt`**(저장소 루트, 영어) + **`marmot init [dir]`**(`crates/marmot-cli/src/init.rs`, 템플릿 `crates/marmot-cli/templates/`): `main.marmot.ts`(첫 줄 `// marmot: TS syntax, no async/Promise/npm`), `main.test.marmot.ts`(리터럴 입력·기대 출력), `AGENTS.md`, `intent.md`, `VERIFIED.md`(검증 영수증 틀), `marmot.json`. 있는 파일은 그대로 둔다. 시험 `init_command.rs`(검증 통과·결정적).
- **하지 않은 것:** 2a에서 남은 "반복문 몸통에서 값을 넣은 `let`의 좁히기"는 흔한 모양(`let best: T | undefined = undefined; for … best = it;`)이 이미 통과해서 어떤 모양이 남았는지 못 찾아 건드리지 않았다.

## 끝난 묶음 TS 호환: `for`·`xs[i]`·`JSON.stringify` (2026-12-15, 커밋 `e97dbfc`, `63be303`)
- **`for`**: 일반 C식(`init; test; update` 아무 식). 세는 모양이면 `ForRange`, 아니면 `if(true){init; while(test){body; update}}`(`continue`는 앞에 update를 넣음). 몸통이 `i`·끝값을 바꾸거나 시작이 float이면 일반 모양으로 내림. 증명 못 한 종료는 경고 E400(`j += i`, `i *= 2`, `i /= 2`, float 끝값; 바깥 반복문의 사실을 쓰지 않음). `try…finally` 안의 `continue`는 E402.
- **`xs[i]`**: `ForRange`가 `0 <= i < xs.length`를 증명하면 원소 타입 그대로(`#arr.get`). 아니면 `T | undefined` 그대로 두되 `if`/`!`/비교/산술은 TS처럼(숫자 Option은 NaN, `===`·`!==`는 Option 비교). 안쪽 줄(`grid[r][c]`)의 범위 밖 읽기는 TS의 TypeError처럼 멈춤(종료 코드 101, TS와 달리 `catch` 못 함). 사실은 세는 `for`에서만(`if (i < xs.length)`, `<=`, `const n = xs.length`는 아님). 구현 `check/index.rs`.
- **`JSON.stringify`**: Node와 같은 출력(키 순서는 객체 리터럴에서; `check/json_out.rs`가 설명 문자열을 만들고 `marmot-rt/src/stringify.rs`가 찍음). 순서를 모르는 모양만 E108: 매개변수·변수의 2키 이상 레코드, 스프레드, `Map`, 최상위 undefined 값, replacer, 리터럴 아닌 `space`. 바뀌지 않는 `const` 리터럴은 그 순서를 따름.
- **아직 막힌 것**: `grid[r][c] = v`(E106), 증명 못 한 `xs[i]`를 `T` 자리에 바로 넘기기(E201, `?? 기본값` 고침), `new Array(n).fill(x)`(E103), `int[]`에 float 저장(E201, `number[]`로 선언).
- **성능**: `tests/perf/programs/numeric`을 자연스러운 TS로 바꿈(`i <= n`, `if (flags[i])`). 출력은 Node·Go와 같음. 안쪽 `flags[j]`는 증명 못 해 Option 읽기라 1511ms → 2173ms(3회 중앙값, 이 기계). 안쪽 반복문 범위를 증명하면 줄일 수 있음.

## 끝난 일: AI 7과제 시험 다시 재기 (2026-12-15, 사용자 지시, 컴파일러는 바꾸지 않음)

- 하네스 `benchmarks/ai-authoring/`(영어 README): 12-12의 과제 7개·판정 테스트·TS 참고 풀이를 태그 `legacy-ts`에서 가져와 Node 24로 다시 씀(Bun 없음). marmot 참고 풀이 7개를 새로 씀. `harness/check-references.ts`로 두 언어 14개 모두 100% 통과.
- 방식: 과제×언어마다 새 `claude -p --model claude-opus-5-5` 세션 하나, 저장소 밖 빈 폴더(`%TEMP%/marmot-ai-bench/…`). marmot 쪽은 `marmot init`이 만드는 것 + `llms.txt`와 그 문서들, TS 쪽은 `TASK.md`·엄격 tsconfig·`node_modules`. 둘 다 `node run-tests.mjs`(숨은 테스트, 실패 이름·메시지만)로 스스로 돌리며 고친다. 주 지표 = 처음 시작부터 숨은 테스트 전체 통과까지 걸린 시간, 시도 횟수, 토큰.
- 결과(`results/2026-12-15-report.md`, 표 `results/2026-12-15-opus-scoreboard.md`, 원자료 `runs/2026-12-15-opus/`): 둘 다 7/7 통과. 통과까지 시간 합 marmot 4분36초 대 TS 3분7초(약 1.5배), 시도 18 대 8, 토큰 1,796k 대 385k(4.7배). marmot은 오류를 모두 `marmot check`에서 잡아 숨은 테스트 첫 실행이 7/7 통과(TS 6/7). `marmot fix`는 한 번도 쓰이지 않음.
- 하네스 버그 하나를 찾아 고침: 판정기가 경고(`"WARNING"`)를 오류로 셈 → marmot t6를 새 세션으로 다시 잼(무효 세션 기록은 `t6_docs_index.voided-harness-bug/`).
- **다음 고칠 것(보고서 마지막 절, 순서대로):** (1) `string | null` 값과 문자열 리터럴의 `===`가 E209(문구도 레코드 얘기라 틀림) — TS와 뜻이 같으니 받기, (2) `Result`에 `.ok`를 쓰면 E205 "필드를 타입에 더하라"는 틀린 안내 + E206 연쇄 — 모양 설명과 기계 고치기, (3) 문자열 `for...of`가 E402 + E200 연쇄 — 코드 포인트 반복으로 받기, (4) `replace(정규식)` E201에 안내 없음, (5) `slice(0, s.length - 1)` 줄어듦 인식, (6) `marmot --version`, (7) 처음 읽을 문서 줄이기(최대 63k자를 읽음) 뒤 같은 하네스로 다시 재기(`harness/run-all.ts <새 id>`).

## 끝난 일: AI가 올바른 코드에 닿는 시간 줄이기 (2026-12-15, 사용자 지시; 7과제 다시 재기는 **하지 않음**, 소유자가 따로 정함)

보고서 "다음 고칠 것" 1~7과 같은 종류를 함께 고침. 다시 재는 방법: `run-all.ts <새 id> --model claude-opus-5-5`(README 참고), 이번 변경은 아직 안 잼.

- **TS와 뜻이 같은 코드 받기:** `T | null`/`T | undefined`를 `T` 값과 `===`/`!==`(숫자·불·리터럴 합집합 포함, null과 undefined끼리는 계속 오류), 문자열 `for...of`와 `[...s]`(코드 포인트), `[...m.keys()]`·`[...m.values()]`·`for (… of m.keys()/values()/entries())`, `xs.slice()`·`[...xs].sort(cmp)`·`xs.slice().reverse()`(새 복사본이라 `toSorted`/`toReversed`로 바꿔 돌림), `s.replace(/re/, t)`·`replaceAll(/re/g, t)`(런타임 `marmot_re_replace`, `$1 $& $$ $\` $'`, 플래그는 `g`만, 이름 붙은 그룹은 E115), `slice(0, s.length - 1)` 줄어듦 인식(반복·재귀), `xs.length > 0 ? xs[0] : d`처럼 조건으로 범위가 보이는 `xs[i]`(`cond_facts`, 함수 안에서 안 바뀌는 `int`·배열만), 그 값에 `?? d`/`unwrapOr`를 써도 오류 아님.
- **오류 문구·연쇄:** E209를 경우별로(null/undefined 섞임, 레코드 합집합, 레코드·배열), `Result`의 `.ok`/`.isErr`·Option의 `.some`은 E205가 모양을 말하고 `(r.kind === "ok")` 기계 고치기를 주며 같은 변수의 E206 연쇄를 없앰, 모르는 문자열 필드(`.error.message`)는 값 그대로 쓰라는 고치기, E402 뒤 E200 연쇄 없앰(루프 변수는 타입 없이 선언).
- **고치기(edit):** 타입 불일치 E201에 정확한 고치기 — 숫자→문자열 템플릿, `ok(v)`/`err(e)`, 없을 수 있는 값은 `?? 기본값`(기본값은 짐작이라 "TS 동작이 달라짐" 표시), 리터럴 합집합은 허용 단어 목록. 모르는 메서드·함수는 가장 가까운 이름 제안, 인자 수 오류는 매개변수 목록. 고치기 없는 오류 105/317곳 중 고빈도만 고침; 나머지(드문 문법 오류 대부분)는 메시지 안내만.
- **`marmot --version`**(커밋 12자리, 날짜 없음 — 같은 커밋이면 같은 글), **`marmot explain E209`**(오류 코드 한 쪽짜리 설명, `docs/errors/E###.md`, 손으로 쓴 15개는 나쁜/좋은 예제를 시험이 컴파일해 확인).
- **문서 쪼개기:** `docs/marmot-rules.md`(48k자)는 목차가 되고 `docs/rules/01…07`로 나뉨, 오류 코드 표는 `docs/errors/README.md`(시험 `rules_sync`가 `diag::CODES`와 대조), `docs/builtins/`(string, array, math, number, …)와 `docs/syntax/`(accepted, refused)로 나뉨, 옛 이름은 목차로 남김. 각 오류는 끝에 `= explain: marmot explain E209 (docs/errors/E209.md)` 한 줄만.
- **llms.txt 1.5k자, init의 AGENTS.md 1.2k자**(처음에 읽을 것 없음, 오류가 안내). **결정:** `marmot init`이 `VERIFIED.md`를 더는 만들지 않음(TS 풀이자는 안 하는 일이고 완료 증거는 두 명령의 종료 코드), 시험은 `intent.md`의 예제만 필수.
- **CI가 한 번 깨졌다가 고침(744cbb5 → 다음 커밋):** 오류 설명 쪽의 `rules_sync` 시험이 줄바꿈이 CRLF인 내 작업 폴더에서 예시 블록을 못 찾고 **말없이 건너뜀** → CI(LF)에서 처음 검사되어 E204 예시(문자열끼리 `<`, 이제 `str.cmp`로 바뀌어 오류 아님)가 틀린 게 드러남. 고침: 줄바꿈 무관하게 예시를 찾고, 손으로 쓴 쪽(15개)은 예시가 없으면 **실패**, 개수(15)도 고정. E204·E400 예시를 지금 동작에 맞게 고침. (`.gitattributes`에 이미 `* text=auto eol=lf`가 있음.)
- 새 Node 대조 시험 `tests/diff/`: `null-literal-eq`, `regex-replace`, `iteration-idioms`, `index-guards`.
- **아직 안 한 것:** 고치기가 없는 드문 오류들, `Array.from`, `Object.keys`, `Math.max(...xs)`, `[...m.entries()]`, 숫자 `int` 아닌 `i`(`number`)의 범위 증명(`i: number`는 소수일 수 있어 못 증명), 정규식 `i`·`m` 플래그, `s.match`.

## 끝난 묶음 8: JSON·파일 입출력 속도 (2026-12-16, 사용자 지시, 브랜치 `json-io-b`)

- **측정 먼저**: 레코드 10만 개(필드 6개, 중첩 1, 배열 1)를 JSON 한 파일 / JSONL(줄마다 하나)로 쓰고 읽는 `tests/perf/programs/iofile`·`iolines`·`iolines2`(Node와 같은 소스, 필드를 이름순으로 선언해 `json.encode` 순서와 같게). Go(`encoding/json`)·Rust(`serde_json`+`BufWriter`, `tests/perf/rust-io`) 버전. 병목: 쓰기는 값마다 할당(`to_string`, `js_num` String, `serde_json::Value::from(x).to_string()`)과 객체마다 만드는 `(키, 텍스트)` 쌍 벡터, 읽기는 텍스트→`serde_json::Value` 나무→marmot 값 두 번 훑기.
- **쓰기(커밋 `e18bc89`)**: `json.toString(json.encode(v))`는 컴파일러가 한 호출(`marmot_json_encode_text`)로 바꿔 `Json` 나무 없이 값에서 곧장 버퍼로 쓴다. 정수는 `itoa`, 실수는 `ryu-js`(JS와 같은 자릿수)를 버퍼에 바로, 문자열 이스케이프는 이스케이프 없는 구간을 통째로 복사(`quote_json`). DB 행 쓰기와 `JSON.stringify(리터럴)`(`stringify.rs`)도 같은 쓰기 함수를 쓴다. `JSON.stringify(레코드변수)`는 여전히 E108(키 순서를 모름) — `json.toString(json.encode(x))`가 정답.
- **읽기(커밋 `1a36c69`, `507dc25`)**: `json.decode<T>`와 DB 행 읽기는 `decode.rs`의 serde `DeserializeSeed`로 형식 설명을 따라 한 번에 값을 만든다. 공용체·`Map`·리터럴·`decimal`·`Option`은 그 값만 나무로 읽어 옛 `decode_at`에 맡긴다. 어디서든 실패하면 문서 전체를 옛 경로로 다시 읽어 **경로가 정확한 오류**를 그대로 낸다(그래서 오류 메시지·마지막 키 우선·숫자 정밀도·키 순서가 옛 경로와 같음; 시험 `one_pass_decode_agrees_with_the_tree_path`).
- **`sonic-rs`: 써 보고 버림(소유자 결정)**. 같은 코드에서 엔진만 바꿔 10만 레코드 12 MB를 6번 돌린 결과 serde_json 70 ms / sonic-rs 67–69 ms(2–4 %, 잡음 안). 구문 분석만 하면 10 ms(`IgnoredAny`)라 시간은 구문 분석이 아니라 marmot 값 할당(레코드·문자열 하나당 `Rc` + `String` 두 번)에 있다. 크레이트 여러 개와 CPU별 SIMD 코드만 늘어서 의존성·코드 모두 뺐다. `simd-json`은 입력을 바꿔서 처음부터 제외.
- **줄 쓰기·읽기(커밋 `5b97c89`)**: `fs.createWriter(path)` / `fs.appendWriter(path)` → `Result<BufWriter, FsError>`, `w.writeStr(text)`·`w.writeLine(text)`(넣은 바이트 수)·`w.finish()`(`Result<int, FsError>`, 쓴 바이트 수). 1 MiB 단위로 파일에 쓰고, `finish()`를 안 불러도 프로그램이 끝날 때(`atexit`)와 다른 `fs` 호출 전에 비운다. `BufWriter`은 숫자(런타임 목록 번호)라 자동 해제는 없지만 데이터는 아님(`json.encode`·`equals`·워커 메시지·`json.decode` 불가). `fs.lines(path)` → `Result<string[], FsError>`: 1 MiB 이상은 `memmap2`로 매핑하고 `memchr`로 줄을 나눈다(읽기만 하면 12 MB에서 `fs::read`보다 약 3 ms 빠름; 잡음 경계). 효과 검사: `lines`는 `read`, 쓰기 스트림은 `write` 권한(E304 시험 추가). 시험 golden `tests/native/fileStreams`, Node 쪽은 `tests/diff/driver.mjs`의 `fs` 흉내.
- **하지 않은 것**: 줄을 하나씩 늦게 주는 이터레이터(`for (const line of …)`는 배열을 도는 것: 줄 문자열은 어차피 줄마다 새로 만들어야 해서 속도는 같고 메모리만 다름), 줄 읽고 바로 디코드하는 `fs.readJsonLines<T>`(줄 문자열 10만 개 ≈ 10 ms만 아낌), `tiny_http`→`astra`, UTF-16 길이 변환 가속(선택 항목, 측정상 필요 없음). 같은 시각에 다른 세션이 `tests/perf/jsonfile`·`jsonl`·`rust/`를 따로 만들고 있었으니 합칠 때 겹침 주의.
- **속도**(같은 기계·같은 실행, 7회 중앙값 ms, 프로세스 전체; 이 기계는 시작만 60 ms 걸림): iofile marmot 174 / node 425 / go 249 / rust 134, iolines 203 / 460 / 294 / 140, iolines2(새 API) 174 / 476 / 257 / 135 — 출력은 넷 모두 같음. 같은 실행의 옛 빌드: iofile 800, iolines 548. 쓰기만: iofile 508→142, iolines 400→165, 읽기만: iofile 323→109, iolines 228→112. 기존 7개 프로그램은 잡음 안(strings 26/89/63, sort 23/211/37, counting 42/107/37, recursion 99/208/81, numeric 56/251/37, matmul 53/512/157, mlp 74/549/154: marmot/node/go). Go 대비 marmot: iofile 0.7×, iolines 0.7×, iolines2 0.7×, Rust 대비 1.2–1.4×.

## 끝난 묶음 7: Go 따라잡기 속도 작업 (2026-12-16, 사용자 지시, 커밋 `7ea4bb6` … `b1db200`)

목표를 Node에서 Go로 바꾼 세션. Node는 출력이 같은지 보는 기준으로만 남음(출력은 전부 Node와 같음, `tests/diff/`에 새 시험 5개). 같은 기계에서 옛 빌드와 새 빌드를 번갈아 재서 비교(이 기계는 실행마다 2~3배 흔들림). 로컬에서는 관련 시험만 + 공유 코드(배열 모양·할당 세기·main 종료)를 건드린 항목은 golden 전체와 `node_diff`를 돌림.

| 항목 | 결과 | 한 일 |
|---|---|---|
| 1 `charAt(i) === "a"` 비교 | 유지(변형) | 비교만 따로 만들지 않고 `charAt`이 ASCII 글자 하나를 **공유 문자열 128개**에서 돌려줌(할당 없음). 변수에 담아 여러 번 비교하는 보통 코드에도 듣는다. strings 85→66 |
| 1+ `s.codePointAt(i) ?? 0` | 유지 | `Option` 레코드를 안 만들고 한 번 호출(`marmot_str_code_point_or`). strings 66→32 |
| 2 `acc += x` 제자리 덧붙이기 | 유지 | 이 함수가 혼자 가진 문자열이면 그 자리에서 이어 붙임(`marmot_str_append`), 아니면 새 문자열. strings 32→23. ASCII 색인 표시는 덧붙인 뒤에도 유지(안 그러면 `acc.length`가 매번 O(n): 200k번 덧붙이기 10 s→11 ms) |
| 3 ASCII 표시 | 이미 있었음 + 유지 보강 | 문자열마다 색인 캐시(ASCII면 바이트 위치)가 이미 있었음. 덧붙일 때 안 지우도록만 고침 |
| 4 작은 문자열(SSO) | 안 함 | strings가 이미 Go보다 빠름(26 vs 61). 문자열 표현을 통째로 바꾸는 위험이 이득보다 큼 |
| 5 `m.set(k, (m.get(k) ?? 0) + 1)` | 일부 유지 | 한 번 찾기로 합치기까지는 안 가고, `m.get(k) ?? 숫자` 쪽만 `Option` 없이 한 번 찾기(`marmot_map_get_or`). counting 92→54. 두 번째 찾기를 없애는 것은 해시가 짧은 키에서 싸서 안 함 |
| 6 정렬 `(a, b) => a - b` / `b - a` | 유지 | 컴파일 때 알아보고 `marmot_arr_sort_num`: NaN·-0이 없으면 숫자 순서와 같으므로 정수 비교 정렬(`sort_unstable`)로 바로 정렬, 있으면 예전 V8 TimSort. sort 125→24 |
| 7 map/filter/reduce 안쪽 화살표 | 이미 있었음 | `list_map`/`reduce`가 이미 화살표 함수를 반복문 안에 펼침. 바꿀 것 없음 |
| 8 끝날 때 힙 안 비우기 | 유지 | `main`에서 반복문·화살표 함수 밖의 지역값 정리는 `marmot_drop_exit`(검사 모드 `MARMOT_LEAK_CHECK`/`MARMOT_RC_CHECK`일 때만 실제로 비움). 출력·flush 같음. 트리 만들기 115→80 |
| 9 Cranelift inliner | 안 함 | 손으로 한 단계 펼친 fib로 재면 43→33 ms(이득은 있음). 하지만 ① 런타임 오류의 호출 사슬(`frames.rs`)이 반환 주소로 함수를 찾아서 펼친 함수는 사슬에서 사라지고 이름이 틀리게 나옴 ② 함수를 하나씩 바로 정의하는 구조를 "전부 만들고 → 펼치고 → 정의"로 바꿔야 함. 이득 대비 부작용이 커서 뒤로 미룸 |
| 10 fib의 `+` 넘침 검사 | 해당 없음 | fib의 `number`는 float이라 처음부터 넘침 검사가 없음 |
| 11 `boolean[]` 1바이트 | 유지 | 글자 그대로 `[...]` 리터럴로 만든 `boolean[]`은 `heap` 낱말이 2(PACKED)이고 원소가 1바이트. 컴파일된 코드는 읽기·쓰기·push에서 두 모양을 다 알고(`arrays.rs` `by_form`), 런타임의 나머지 함수는 `arr()`/`arr_mut()`에서 처음 만질 때 8바이트 모양으로 바꿈(`collections::unpack`). 복사·해제·워커 복사·check 모드 poison도 처리. numeric 133→66 |
| 12 `flags[j]` 범위 검사 없애기 | 안 함 | 증명하려면 "배열 길이 ≥ n+1"을 push 반복문에서 기호로 따라가야 함. 재보니 시브의 남은 시간은 메모리 쪽이었고(1바이트 이후 `Uint8Array` 버전과 6 ms 차이) 검사 몇 개의 값어치가 작음 |
| 13 `i * i` 넘침 검사 | 이미 있었음 | 묶음 4의 구간 분석이 이미 없앰(기계어에 `imul` 하나) |

그 밖에 재다가 찾은 것(둘 다 유지): ① 배열 안쪽 쓰기가 전역 카운터(`marmot_reused_inline`)를 늘려서 모든 쓰기가 앞 쓰기를 기다림 → `MARMOT_LEAK_CHECK`일 때만 세게 함(sieve 70→43 ms). ② 할당·해제마다 `LIVE` 원자 덧셈 + 스레드 로컬 → 같은 조건일 때만(트리 만들기 75→48 ms). ③ `memory.rs`에서 정렬 코드가 `rc_check` 함수 안에 들어가 있던 것을 바로잡음(동작 같음, 들여쓰기만 큰 diff).

**perf 표**(Go 포함, 9회 중앙값 ms, marmot/node/go): strings 26/85/61, sort 20/168/35, counting 40/101/40, recursion 108/188/105, numeric 66/237/36. 같은 실행의 옛 빌드: 99/122/93/159/133. Go 대비 marmot 배수: strings 0.4×, sort 0.6×, counting 1.0×, recursion 1.0×, numeric 1.8×. (Go 쪽 숫자도 실행마다 흔들림: 이 날 recursion Go가 80~105.)

**남은 것**: numeric(`flags.push` 5M번과 시브 안쪽 쓰기에서 형태 분기·유일성 검사가 매번), recursion의 트리 만들기(레코드 할당 한 번 ≈ 40 ns), 항목 9, 항목 4. 알려진 이전부터의 차이: `charAt`이 UTF-16 짝 반쪽을 돌려줄 때 Node는 `"\ud83d"`, marmot는 `�`(문자열이 UTF-8이라서); 배열 리터럴 `[-0]`의 `-0`이 marmot에서 `0`.
**주의**: `cargo build -p marmot-cli`만으로는 `target/debug/libmarmot_rt.a`가 안 갱신됨 — 런타임을 고친 뒤 golden을 돌리려면 `cargo build -p marmot-rt -p marmot-cli`.

## 끝난 묶음 5b: 행렬 곱과 텐서 모양 (2026-12-16, 사용자 지시, 커밋 `7b1df8e` `690c9e5` + 문서·perf)

기록과 고른 이유는 08 8장 *행렬 곱과 텐서 모양*, 규칙은 `docs/builtins/simd.md`·`docs/builtins/tensor.md`·`docs/errors/E220.md`. Windows에서만 시험(관련 시험만: `check_errors`, `tensor_shapes`, `rules_sync`, `node_diff`, golden `matmul`·`tensorShapes`·`simd`; 전체는 CI).
- **`simd.matmul(a, b, m, k, n)`**: 정해진 순서 커널(`crates/marmot-rt/src/typed/matmul.rs`: 4×8 타일, `pulp` 디스패치)로 TS 3중 반복문과 **비트까지 같은** 결과. 라이브러리 `gemm`·`matrixmultiply`는 FMA·블록으로 마지막 비트가 다르고 CPU마다 달라서 기본으로 못 씀(측정은 perf README). 대신 `simd.matmulFast`가 `gemm`(`std` 기능만, 병렬 없음, 약 2배 빠름)을 쓰되 결과가 CPU 의존이라 이름을 따로 줌.
- **`Tensor<[R, C]>` + `tensor.*`**: 크기를 타입의 숫자 튜플로. 구현은 기존 제네릭 단일화 + 크기를 `Ty::StrLit("\u{1}n")`로 담는 것(`Ty::dim`/`any_dim`), `widen`이 크기를 유지, `sub_d`가 `number` 크기를 받아들이고 반대는 거부, `Tensor` 앱 타입과 별칭을 풀어 비교. 함수는 내장 마르못 모듈 `std/tensor`(`tensor_prelude.marmot.ts`, `tensor.rs`가 프로그램이 `tensor.`/`Tensor<`를 말할 때 붙임). `check/shapes.rs`: E220 문구와 고치기(`tensor.transpose`), `number`→고정 크기 자리의 실행 때 검사 끼워 넣기(`tensor$check`). `N extends number` 허용. 레코드 리터럴은 `Tensor`가 아님(내장 모듈만 만듦).
- **시험**: `tests/diff/matmul`(Node + 프로그램 안 반복문과 같은 비트), `tests/diff/tensor`(Node의 `driver.mjs` 함수와 같은 출력), golden `matmul`·`tensorShapes`, `crates/marmot/tests/tensor_shapes.rs`, `rules_sync`(E220 페이지, 손으로 쓴 페이지 수 17).
- **perf**(Go 포함, 중앙값 ms): matmul 197/1647/487, mlp 234/1718/473 (marmot/node/go), 다섯 기존 프로그램은 잡음 안. 표는 `tests/perf/README.md` *Batch 5b*.
- **안 한 것**: `if (x.shape[0] === 784)` 좁히기, 3차원 이상·방송·`reshape`·뷰, 크기 식(`N + 1`), 정수·`Float32Array` 텐서, `tensor.` 호출의 `marmot fix`·LSP hover 확인(내장 모듈이라 되는지 눈으로 안 봄), 텐서 JSON/`equals` 시험, 학습(기울기), 다른 OS(`gemm`·`pulp`는 Linux·macOS·ARM에서 처음 돔 — CI는 Windows 하나). `tensor_prelude`의 진단은 사용자 파일에 안 나옴(시험 `the_built_in_module_is_clean`이 지킴).
- **로컬 주의**: 새 실행 파일 `marmot`를 부른 시험은 `cargo build -p marmot-cli`로 바이너리를 다시 만들어야 한다(`cargo test -p marmot`만으로는 `target/debug/marmot`이 갱신 안 됨).

## 끝난 묶음 5: 성능 (2026-12-16, 커밋 `cbaa9fb` `5032cdb` `b240e95` `b70af2d`)

- **IMMORTAL 비트 충돌 고침(`cbaa9fb`):** 불멸 표시를 16번 비트에서 62번 비트로 옮김. 필드 256개 이상인 레코드가 불멸으로 잘못 읽히던 문제(시험 `tests/native/wideRecord300`).
- **빈 값이 있는 참조형(`T | null`, `Option`)을 포인터 하나로(`5032cdb`):** 힙 값의 Option은 값 자체이고, 없으면 프로세스 하나의 불멸 표지(`marmot_none_rec`)다. `int`/`float`/`bool`의 Option은 예전 `{kind,value}` 레코드 그대로. JSON 모양은 안 바뀜. **되돌림 규칙:** 프로그램이 Option 값의 `.kind`/`.value`를 직접 읽거나 Option을 겹치면 컴파일러가 처음부터 예전 레코드 방식으로 다시 만든다(`build_object` 재시도). 시험 `tests/native/nullableOption`, `tests/diff/nullable-option`.
- **`Map.delete` O(1)(`b240e95`):** 지운 자리는 색인에서 바로 빼고 묘비로 남겼다가, 순서대로 읽을 때(또는 묘비가 절반을 넘을 때) 정리. 삽입 순서는 Node와 같음. 20만 번 지우기: Node 90초 → 1.2초(`tests/diff/map-delete`).
- **빌림 추론(`b70af2d`, `native/borrow.rs`):** 읽기만 하는 매개변수는 참조 카운트 없이 넘긴다(Lean 4 방식 고정점). 읽기만 = 필드·색인 기준, `#nil.*` 읽기, 빌림 매개변수로 넘김. 진입 함수·값으로 쓰이는 함수·C 외부 함수는 소유. 레코드를 만드는 함수의 레코드 매개변수는 소유로 둠(메모리 재사용과 겹침). 시험 `tests/diff/borrowed-params`.
- **안 한 것:** (3) 경계 검사 제거 — `numeric`이 이미 Node보다 빠르고 `xs[i]` 검사는 기계어 비교 한 번이라 이득 대비 흐름 분석 비용이 커서 미룸(설계 메모: `FnGen`에 `(xs, i)` 안쪽 사실을 `if`·`while` 조건에서 만들고 대입·루프에서 지움, `calls.rs`의 `index_parts` 빠른 경로와 `arr_assign`에서 씀). (5) AI 계산(gemm 계열, 텐서 모양 검사)은 묶음 5b에서 함(위).
- 성능(같은 기계·같은 실행, ms, 중앙값): recursion 318→182, 나머지는 잡음 안. `tests/perf/README.md` 참고.
- 다른 OS 확인 안 함(CI는 Windows 하나). 데이터 심볼 `marmot_none_rec` 가져오기는 Linux PIC에서 처음 돈다.

## 남은 일 (다음 세션)

1. ~~성능 시험~~ — **끝(2026-12-15)**: `tests/perf/`(프로그램 5개를 marmot·Node·Go로, `node tests/perf/run.mjs`, 결과 `tests/perf/README.md`). `s[i]`·`charAt`·`at`·`slice`·`substring`·`length`의 O(n²)는 문자열마다 UTF-16 색인 캐시(ASCII면 바이트 위치, 아니면 `u16` 벡터)로 고쳤다. 남은 격차는 묶음 4에서 줄임(위 *끝난 묶음 4*): `numeric`은 `flags[j]`의 `Option` 경로가 원인이었고 고침, mimalloc 켬.
2. ~~큰 파일 쪼개기~~ — **끝(2026-12-15, 순수 이동)**: 줄을 옮기고 `mod`/`use`/`pub(crate)`만 더했다(바뀐 줄은 `pub(crate)`와 rustfmt가 긴 시그니처를 접은 것뿐, 검증 명령·golden·Node 대조 그대로 통과). 주의: 시험 이름이 `rt_tests::tests::…`로 바뀌어 `stops("rt_tests::tests::…")` 문자열도 맞췄다. 파일 지도는 아래 "파일 지도".
2b. **다음 단계 — 작은 TS 호환 세션, 그다음 AI 7과제 시험:** (a) `JSON.stringify`를 Node와 똑같이(지금은 키 순서가 달라 E108), (b) `for` 반복문의 `<=`·`i--`·`i += k` 모양, (c) `arr[i]`를 `??` 없이 쓸 수 있게 하되 TS와 결과가 같게(범위 밖이면 `undefined`가 되는 TS 결과를 지키는 방법을 08에서 먼저 정할 것). 문서(08·`docs/marmot-rules.md`·`docs/ts-syntax.md`)와 `tests/diff/`를 같은 변경에서 고친다. ~~끝나면 AI 7과제 시험~~ — **끝(2026-12-15)**, 위 *AI 7과제 시험 다시 재기*. 다음은 그 보고서의 "다음 고칠 것" 1~7.
   - **1000줄 가까운/넘는 다른 파일:** `crates/marmot/src/decreases.rs` 1012줄, `crates/marmot/src/native/mod.rs` 995줄(이번에 안 건드림), 시험 `crates/marmot/tests/check_errors.rs` 909줄. 나머지는 모두 900줄 아래.
3. 내장 함수 남은 것: 2^53 이상 수의 `toString(radix)`, `Number(x)`의 문자열 아닌 인자, `Object.keys` 같은 전역 도우미, 날짜, `flat(Infinity)`. 하나 더할 때마다 `docs/ts-syntax.md`·`docs/builtins.md`·`docs/marmot-rules.md`·`reference.rs`를 함께 고치고 `tests/diff/`에 Node 대조 파일을 더한다.
4. 서로 부르는 재귀 넓히기(함수마다 다른 자리·사전식 측정), 2b에서 미룬 것(던지는 콜백, `finally`를 건너뛰는 `return`, 오류 클래스 메서드), LSP 코드 액션으로 `marmot fix`의 고치기를 편집기에서 적용.
5. 아래 "남은 일 (순서)"의 2~6(다른 OS CI 확인, 크로스 컴파일 등).

## 남은 일 (순서)

0. **기능 확장 차례(소유자 결정 2026-12-13, 08 8장 *기능 확장*, AGENTS.md):** ~~C 함수 부르기~~(끝 `603bfcb`: `declare function` + `ffi: Ffi`, `marmot build --link`, E303) → ~~패키지 관리~~(끝 `279f762`: `marmot add`·`marmot fetch`, `crates/marmot-cli/src/packages.rs`, 적재기는 `marmot:이름/…` 경로) → ~~상속 없는 `class`~~(끝: 구문 낮추기 `P`·`P.new`·`P.m`, class 타입은 이름으로 구분, E119, golden `tests/native/classes`) → ~~메시지 주고받기~~(끝: 처음엔 `workers.start/postMessage/receive`, 묶음 6에서 TS `Worker`로 바뀜, golden `tests/native/workers`) → ~~요청 동시 처리~~(끝: 아래 1) → ~~VS Code~~(끝: `marmot lsp` + `editors/vscode`, 08 8장 기록) — **기능 확장 차례는 모두 끝났다.** 아래는 그때 적어 둔 메모(기록용). 원래 문장: VS Code 지원(`marmot lsp`: Rust `tower-lsp-server`로 검증기 감싸기 — 진단·hover 타입·정의로 가기·완성; 확장은 `vscode-languageclient` 작은 TS 클라이언트, VS Code 내장 TS 문법으로 색칠, `.marmot.ts` 등록, `vsce`로 .vsix만 만들고 마켓 게시는 안 함). `async`/`await`·디버거는 이 차례에 없다. 시험은 Windows에서만, 단계마다 커밋·푸시·짧은 보고.
   - `class` 구현 메모: oxc `Class` 노드를 `syntax.rs`에서 읽어 (1) 필드들로 레코드 타입 별칭 `type 이름 = { … }`, (2) 메서드마다 맨 위 함수 `이름$메서드(this: 이름, …)`, (3) `new 이름(…)`은 생성자 본문을 필드 값 레코드를 돌려주는 함수로 낮추면 검증기·네이티브는 그대로 쓴다(재귀·부작용 검사도 그대로). `x.m(a)`는 검증기의 메서드 해석(`ExprKind::Method`)에서 받는 값 타입이 그 클래스면 `이름$메서드(x, a)` 호출로 바꾼다. 필드 대입(`this.a = …`)은 생성자 안에서만, 나머지는 E106; `with`식 갱신은 `{ ...this, a }`. `extends`·`abstract`·`protected`·`static`·getter/setter는 새 오류 코드(E1xx)로 거부하고 합성을 권한다. `implements I`는 그 레코드가 `I`의 부분 타입인지 검사. 오류 코드를 더하면 `diag.rs`·`docs/marmot-rules.md` 표를 함께 고친다(`rules_sync` 시험).
   - 메시지 주고받기 메모: 런타임 값은 `Rc`라 스레드를 못 넘으니 `json.encode`처럼 타입 설명으로 `serde_json::Value`(또는 글)로 바꿔 넘기고 받는 쪽에서 `decode`로 새로 만든다(구조적 복제). 워커 = 자기 스레드에서 `export function` 하나를 도는 것; 시작은 능력(예: `workers: Workers`)이 필요. 이름은 웹의 `postMessage`·`onmessage`를 따르되 검증기가 볼 수 있게 함수형으로 설계할 것. 런타임 전역 `DB` 연결은 이미 `Mutex`라 워커끼리 공유된다(공유 메모리를 막는 규칙과 맞는지 판단 필요 — DB는 바깥 자원).
   - VS Code 메모: `marmot lsp`(새 의존성 `tower-lsp-server`, `tokio`)는 `marmot::check_source`·진단(`diag.rs`의 위치)을 감싼다. 확장은 저장소에 `editors/vscode/`(package.json·작은 `extension.ts`), `vsce package`로 .vsix. 하드 제약 1(MCP·HTTP 데몬 금지)과 부딪히지 않게 LSP는 표준 입출력만 쓴다.
1. ~~불편 11(요청 동시 처리)~~ — **끝(요청 스레드 여럿 + 요청마다 DB 트랜잭션, 시험 `crates/marmot-cli/tests/concurrent.rs`, 08 8장 기록).** 처음 적었던 방식: 메시지 주고받기(워커) 다음에 한다. 요청마다 일꾼 스레드 여럿(각자 자기 Rc 힙)이 나눠 받되, **DB를 처음 건드린 요청은 그 요청이 끝날 때까지 DB 잠금을 쥔다**(읽기든 쓰기든). 그래서 DB를 쓰는 요청끼리는 차례대로라 `get` 뒤 `update`가 덮어써지지 않고(직렬화 보장, 검증기가 따질 것 없음), DB를 안 쓰는 요청(계산·`net.get` 등)만 함께 돈다. 메모리 DB도 연결 하나라 그대로. 이유: 검증기가 경쟁 상태를 증명할 수 없으니 런타임이 막는 가장 단순한 방법. 하드 제약 4(1단계 동시성 없음)는 언어에 동시성을 드러내지 않으므로(프로그램 쪽은 그대로 순차) 이 방식과 맞다 — AGENTS.md·08에 같이 적을 것.
2. CI는 Windows 하나로 줄였다(2026-12-15, 소유자 지시: Windows만 시험). 이번 변경들(불편 1~15) 뒤 다른 OS 결과는 보지 않았다. 링크 옵션(`-Wl,--gc-sections -s`, macOS `-Wl,-dead_strip`)이 다른 OS에서 처음 돈다.
3. 다른 운영체제용으로 만들기(크로스 컴파일 — 대상별 런타임 라이브러리와 링커), MSVC 대상.
4. TS 내장 함수 다음 후보(지금은 "제외"): `toPrecision`·`toExponential`·`toString(radix)`, `indexOf`·`includes`의 시작 위치 인자, `flat(depth)`, 날짜 계산.
5. 08 8장 1단계 남은 항목과 성공·중단 기준 판단(1-5 재측정은 2026-12-15에 함: `benchmarks/ai-authoring/results/2026-12-15-report.md`; 08에는 아직 옮기지 않음).
6. 미룬 것: 링커(lld)를 `marmot`와 함께 배포, `decimal`의 i128 넘는 값.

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

- 개발 컴퓨터: Windows, Rust 호스트 `x86_64-pc-windows-gnu`. ring·SQLite는 PATH의 gcc로 컴파일된다. Bun·Node가 깔려 있어 golden 기대 출력을 JS로 확인할 때 쓸 수 있다(저장소에는 넣지 않음).
- golden 만들기: `tests/native/<이름>/main.marmot.ts` + `expected.json`(`entry`, `runs[{args, stdout, stderr, code}]`). 근삿값 수학 함수(`sin`·`exp` …)는 엔진·OS마다 끝자리가 달라 `toFixed`로 자리를 정해 찍는다.
- 커밋 작성자는 noreply 주소(`git -c user.name=officialjaykoo -c user.email=259229632+officialjaykoo@users.noreply.github.com commit`), 강제 푸시 금지, 기능마다 커밋·푸시, 짧게 보고.
- 대화 용량이 85%를 넘으면 이 문서를 갱신하고 멈춘다.

## CI 복구 (2026-12-16)

- 실패 원인: 묶음 4 끝 이후 `ryu-js`·`memchr` 커밋(CI 49655684836)부터 `cargo clippy -D warnings`의 `sliced_string_as_bytes`가 `crates/marmot-rt/src/strings.rs` 168·430행에서 걸렸다(`x[a..].as_bytes()`). 묶음 5 커밋 3개(49668467769, 49669419329)는 같은 오류 때문에 빨갛게 보였을 뿐 다른 실패는 없었다.
- 고침: `&x.as_bytes()[a..]`로 바꿈(같은 바이트, 같은 동작). 커밋 "Runtime: fix clippy sliced_string_as_bytes in string search". CI 49672294244 초록(fmt·clippy·build·test 모두 통과).
- 성능(Go 포함, 7회 중앙값, ms; 이 기계가 이날 느렸음 — Node도 전보다 2배 느려 잡음 큼, 같은 실행끼리만 비교): strings 274/240/115, sort 392/537/99, counting 298/308/111, recursion 446/570/245, numeric 301/614/103 (marmot/Node/Go). 출력은 모두 같음.

## 끝난 묶음 2b: 문자열 보기(view)와 배열 속 레코드 인라인 (2026-12-16)

- 문자열: `slice`/`substring`/`trim`/`split` 조각/`fs.lines` 조각이 원본 문자열의 바이트를 가리킴 (복사 없음). 규칙: 단일 자르기는 64바이트 미만이면 복사, 원본 64KiB 이하는 항상 보기, 더 큰 원본은 원본의 1/8 이상일 때만 보기; `split`/`fs.lines`는 16바이트부터 보기(원본 64MiB 이하). 보기는 보기를 가리키지 않음. 결과(UTF-16 길이·인덱스)는 전과 같음.
- 배열: 필드가 모두 int/float/bool인 레코드 배열은 필드를 한 덩어리로 저장(`INLINE`). `for of`, `xs[i].f`, 람다 매개변수(`map`, `sortByKey`, `filter`, …)에서 `p.f` 읽기만 하면 레코드 객체 없이 바로 읽음. 다른 쓰임은 일반 레코드 배열로 풀어서 처리(`bool[]` 바이트와 같은 방식).
- 숫자(최소 ms, 오래된→새): 문자열 splitLines 133→79, 큰 `slice` 소비 파서 26→0, recarr build 91→32(Go의 0.44배), indexed 29→14, inline 배열 스캔 0.71배. 나쁜 쪽: 인라인이 아닌 배열 읽기 약 +10%, recarr forOf 31→43. 자세한 표는 `tests/perf/README.md`.
- 하지 않은 것: 레코드 머리 3→2워드(침습적), 완전한 요소 참조 분석, 작은 문자열 인라인 저장, `fs.jsonLines` 보기.
- 도구: `node tests/perf/ab.mjs <프로그램> --old <옛 libmarmot_rt.a> --old-marmot <옛 marmot.exe>` 로 옛/새를 번갈아 재고 Go와 비교.

## 끝난 묶음 12: 코어에서 무거운 셋을 공식 패키지로 (2026-12-16, 사용자 지시)

목표: 표준 라이브러리가 자라지 않게, 무겁고 드물게 쓰는 셋을 코어 밖 git 패키지로. **옮기기만 하고 지우지 않음**(소유자 규칙): 함수·시험·문서·예제가 새 패키지에서 같은 시험을 통과한 뒤에야 코어에서 뺐다. 패키지 저장소는 로컬 폴더(`C:\marmot-sqlite`, `C:\marmot-http-server`, `C:\marmot-tensor`, 각각 git, 태그 `v0.1.0`)이고 **GitHub에는 만들지도 올리지도 않았다** — 주소는 `crates/marmot/src/official.rs` 한 곳(`https://github.com/officialjaykoo/marmot-…`, 소유자가 정하면 거기만 바꿈).

- **설계(패키지가 네이티브 코드를 나르는 법):** 패키지 자신의 `marmot.json`에 `provides`(검사기가 받아들이는 기능 `db`/`http-server`/`tensor`), `prelude`(tensor 모듈의 marmot 소스), `native: { modules: [...rs], cargo: native/Cargo.toml }`. 네이티브 모듈은 **런타임의 모듈**(`use super::*;`, `#[no_mangle] extern "C" marmot_*`, `pub(crate) fn register()`)이다. `marmot build`가 패키지를 쓰는 프로그램에서만(`crates/marmot-cli/src/native.rs`) 런타임 크레이트를 캐시에 복사하고, 확장 지점 `src/ext.rs`를 패키지 모듈을 선언하는 생성 파일로 바꾸고, 패키지의 `[dependencies]`와 `Cargo.lock` 항목을 합쳐 `cargo build --release`(코어와 같은 LTO)를 돌린다. 캐시 키 = 런타임 소스 + 패키지 내용 해시 + `rustc -vV` + 대상. 패키지를 안 쓰는 프로그램은 옆의 코어 `libmarmot_rt.a`만 링크한다. 고르지 않은 길: Rust 정적 라이브러리 둘을 따로 링크(std 중복 기호), C FFI(값을 못 돌려줌: 배열·레코드), 동적 라이브러리(실행 파일이 하나가 아님). 대가: 첫 빌드에 cargo와 런타임 소스가 필요(`MARMOT_RT_SRC`), 패키지가 런타임 내부 이름을 쓰므로 런타임과 같이 움직임(`typed.rs`의 `pub(crate)` 몇 개를 열었음).
- **런타임 쪽:** `db.rs`→`marmot-sqlite/native/db.rs`(JSON 풀기 `marmot_json_decode` 등은 코어 `jsondecode.rs`), `http.rs`→`marmot-http-server/native/server.rs`(코어에는 `threads.rs`: `flag`·`end_thread`·충돌 훅), gemm 부분(`fast_product`, 새 기호 `marmot_simd_matmul_fast`)→`marmot-tensor/native/gemm.rs`. 코어에 `hooks.rs`(`UNIT_HOOKS`: 요청·워커 메시지 한 단위의 DB 트랜잭션을 DB 패키지가 끼움)와 `ext.rs`(비어 있음). 코어 런타임 의존성에서 `rusqlite`·`tiny_http`·`form_urlencoded`·`percent-encoding`·`gemm`이 빠짐.
- **컴파일러 쪽:** `official.rs`(패키지 표, 이름→기능), `Program.features`·`used_features`, `program::Extensions`, `check_program_ext`/`check_source_ext`(시험은 `Extensions::all_official()`), 새 오류 **MARMOT-E305**(패키지 없이 `Db`/`table`/`handle`/`HttpRequest`/`http.*`/`simd.matmulFast`/`tensor.`/`Tensor<`; 메시지·힌트에 정확한 `marmot add …` 줄; 파일·기능마다 한 번). 검사 규칙(진입점 모양, 효과 추론 `db.read/db.write`, 권한 `db`, 모양 E220)은 코어에 남음 — 언어가 아직 패키지에서 능력 타입을 선언하는 수단이 없어서 검사기 후크는 코어에 둔다(안 옮긴 것). 텐서 모듈 소스는 패키지(`tensor.marmot.ts`)에서 읽음.
- **옮긴 시험(패키지에서 통과):** sqlite — golden `dbOps`·`regexDb`·`wideRecordCopy`, `marmot test` store (`bash tests/run.sh`: 4 통과). tensor — `tensor_shapes.rs`의 모든 경우(`tests/check.cases`), golden `matmul`(빠른 쪽 포함)·`tensorShapes`, Node 비교 `tests/diff/tensor`(출력 같음), 성능 프로그램 `perf/mlp` (30 통과). http-server — `todo_api.rs`(예제 `examples/todo-api`)·`concurrent.rs`(`tests/rust`, 서버를 띄워 HTTP로 호출, MARMOT_LEAK/RC_CHECK 켠 채) 3 통과. 코어에는 `matmul` golden의 정확한 쪽, E305 시험(`check_errors::official_package_names_need_their_package`)이 남음.
- **문서:** 새 `docs/rules/10-packages.md`(패키지·공식 패키지·네이티브), E305 쪽, 참조 문서·규칙·llms.txt·`marmot init`의 AGENTS.md가 패키지로 안내. 각 패키지에 README·참조·규칙 문단·E220 쪽(`docs/`).
- **고친 것:** 같은 패키지를 동시에 `marmot add`하면 캐시 폴더 이름 바꾸기가 접근 거부로 실패하던 경합(내용 해시가 같은 폴더가 이미 있으면 그대로 씀).
- **안 한 것/남은 것:** (1) 공식 패키지 GitHub 저장소 만들기·올리기·태그(소유자 결정), (2) 패키지의 `Cargo.lock`은 이전 작업공간 잠금 전체를 그대로 둠(필요한 것만 줄이기), (3) 네이티브 패키지 빌드는 Windows(gnu)에서만 시험, Linux·macOS는 CI에서 코어만, (4) 사용하지 않는 네이티브 패키지는 링크 안 함(검사기가 쓴 기능을 기록) — 패키지 파일을 import하는 일반 네이티브 패키지는 같은 경로지만 시험 안 함, (5) LSP는 패키지 기능을 같은 방식으로 받음(시험 안 함). 숫자(크기·시간)는 아래 표.

**묶음 12 숫자** (Windows gnu, 같은 기계, 관련 없는 일은 돌리지 않고 잼; 코어만 쓰는 프로그램):

| | 전 | 후 |
|---|---|---|
| 처음부터 릴리스 빌드 전체(`cargo build --release`, 의존성 포함) | 733 s | 633 s |
| 런타임만 다시(`-p marmot-rt`, 파일 하나 건드림) | 118 s | 91 s |
| 컴파일러+CLI 다시(`-p marmot-cli`; 전의 값은 의존성 일부도 다시 빌드한 값) | 496 s | 486 s |
| `libmarmot_rt.a` | 18,489,274 B | 14,335,138 B |
| `marmot.exe` | 11,282,130 B | 11,349,368 B |
| hello world 실행 파일 | 6,299,648 B | 3,759,616 B (−40%) |
| 보통 프로그램(`examples/t5_csv_summary`) | 6,319,104 B | 3,774,976 B |
| todo-api(sqlite+http-server 패키지 포함) | 6,320,640 B | 6,073,344 B |

패키지를 쓰는 프로그램의 첫 빌드: 런타임 한 번 빌드(sqlite 패키지 4분 3초, 캐시에 남아 다음부터 1초). 전 숫자는 `C:\marmot-baseline`(HEAD `44a486a`의 작업트리) 빌드.
