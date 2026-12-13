# 이어받기 문서 (2026-12-13, 메모리·FFI 묶음과 줄어드는 재귀 뒤)

다음 작업 세션이 처음 읽을 문서다. 결정의 근거는 `docs/spec/08-redesign.md`(8장 기록, 9장 Q1~Q19)에 있다.

## 지금 상태

- main 최신 커밋 기준. 태그 **`legacy-ts`**(`6118fd6`) = TS 뒷단과 옛 TS 구현을 지우기 직전 상태.
- 흐름은 하나: **TS 문법(`.mmx.ts`, oxc) → Rust 컴파일러 `mmx`(검증) → 네이티브 실행 파일(Cranelift + 런타임 `crates/mmx-rt`, Perceus 참조 카운트)**. TS 출력·Bun·Node는 없다.
- 완료 판정: `cargo fmt --check && cargo clippy --all-targets -q -- -D warnings && cargo build -q && cargo test -q` 종료 코드 0 (golden 비교 `crates/mmx-cli/tests/golden.rs`가 약 45초).
- 2026-12-13에 끝낸 것 (소유자 결정 묶음):
  1. TS 걷어내기: golden 저장(`tests/native/`), TS 코드 생성·옛 TS 구현·Bun 설정 삭제, `mmx run/build/test` 네이티브만, 함수 진입점(`mmx run 파일 함수 '<json>'`)과 `mmx test`도 네이티브. `handle`·`http.match`는 `MMX-E216`.
  2. 제약 풀기: `int`는 64비트(넘치면 `mmx: int overflow`로 멈춤, 종료 코드 101), 문자열 `.length`는 UTF-16 단위(TS와 같음; 코드 포인트는 `str.len`).
  3. 문서: 옛 문서는 `docs/archive/`, README·AGENTS.md·08·`docs/marmot-rules.md` 갱신.
  4. TS 내장 함수(같은 이름·같은 동작): String·Array·Math·Number. 표는 `docs/builtins.md`. 원본을 바꾸는 메서드는 금지(E106)하고 ES2023 새 값 메서드(`toSorted`·`toReversed`·`toSpliced`·`with`)로 — 08 Q19. golden `tests/native/builtin*`의 기대 출력은 같은 프로그램을 JS 엔진(Bun)으로 돌린 결과와 같다.
  5. 불변 규칙 점검: `check_errors.rs`의 `immutability_is_enforced` + golden `aliasing`. 빈틈 하나(화살표 함수 안에서 바깥 `let` 다시 묶기)를 E210으로 막았다.
  6. 다른 운영체제: Linux(x86-64·ARM64)·macOS(Apple 실리콘·Intel). CI(`.github/workflows/check.yml`)가 5개 대상에서 검증 명령 전체를 돌린다. `benchmarks/`는 지웠다(태그 `legacy-ts`).
  7. API 레퍼런스: `mmx doc`이 `docs/reference/`를 컴파일러 정의에서 만든다(시험이 최신인지·예가 검증기를 통과하는지 확인).
  8. HTTP 서버 `handle`·`http.match`(`tiny_http`, E216 없앰)와 첫 실제 프로그램 `apps/todo-api`(시험 `crates/mmx-cli/tests/todo_api.rs`).
  9. 아래 불편 1~6을 고침(소유자 지시, Windows에서만 시험; 다른 OS CI는 이번에 보지 않음): `db.delete`, `db.findBy`, `json.decode<T>`(자리를 말하는 오류, 리터럴 타입 검사), 응답 `status`·`headers`·`body`와 `http.json`·`http.text`·`http.empty`, 요청 `headers`, 요청 하나가 멈춰도 서버는 500을 주고 계속(일꾼 스레드), 테스트 함수의 `db: Db`(테스트마다 새 메모리 DB). todo-api를 이것들로 다시 쓰고 끝까지(curl) 확인했다.
  10. 나머지 불편 7~15(소유자 지시 "전부"): 필드 경로 좁히기, `http.match`의 결과가 패턴에서 나온 레코드(`m.value.id`), 길이 단위 고르는 법 문서, 로그 능력 `log: Log`, JSON 키 순서 문서(레코드는 이름 순 — 이유), `rand.uuidV7(clock)`(시각 순 id, `uuid` 크레이트), 실행 파일 줄이기(링크 때 떼기 + 릴리스 LTO: todo-api 7.5MB → 5.4MB), Windows curl 한글 우회법 문서. **11(동시 처리)은 하지 않았다** — 아래 남은 일 1.

- 2026-12-13 기능 확장 차례 끝(소유자 지시, Windows에서만 시험): 상속 없는 `class`(`0965bbd`), 워커 메시지 주고받기(`0624ab6`), HTTP 요청 동시 처리 + 요청마다 DB 트랜잭션(`678b9bd`), README 맞춤(`de79b36`), VS Code(`mmx lsp` + `editors/vscode`, `e7ba6c6`). 설계 근거는 08 8장 *기능 확장*.
- 다음 후보: 아래 "남은 일" 2~6. VS Code 확장을 실제 편집기 화면에서 눈으로 본 것은 아님(서버는 JSON-RPC 시험, .vsix는 설치까지 확인). 확장 개선 후보: 이름 바꾸기·참조 찾기, 열린 파일이 아닌 import된 파일의 진단, 서식.

## 끝난 묶음: 메모리·FFI 안전 시험 (2026-12-13, 커밋 `8c5a8d8`~`7a61c5f`)

자세한 기록은 08 8장 *메모리·FFI 안전 시험*. 요약:
- 검사 모드 `MMX_RC_CHECK=1`(푼 값은 메모리를 돌려주지 않고 독 표시 → 다시 쓰면 종료 코드 102), 요청·워커 메시지 단위 누수 검사(`MMX_LEAK_CHECK=1`). golden 전체를 두 모드로, 서버 시험·`mmx test`를 검사 모드로 돌린다.
- `mmx-rt` 단위 시험 + Miri(`MIRIFLAGS="-Zmiri-ignore-leaks -Zmiri-permissive-provenance" cargo +nightly-x86_64-pc-windows-gnu miri test -p mmx-rt`).
- ASan·페이지 힙은 건너뜀(이유는 08). 관리자 권한 컴퓨터에서 `gflags /p /enable … /full`로 golden 돌리기가 남음.
- 무작위 프로그램 `crates/mmx-cli/tests/random_programs.rs`(시드 생성기, 네이티브 두 모드 + Bun 차등). 손으로 돌린 묶음: 시드 1000~1299 통과(생성기 확장 전), 확장 뒤 1~40 통과. 더 돌리기: `MMX_RANDOM_PROGRAMS=300 MMX_RANDOM_SEED=2000 cargo test -q --test random_programs`(Windows에서 프로그램당 몇 초 — 새 실행 파일 검사 때문).
- FFI 경계 `tests/ffi/edges` + `crates/mmx-cli/tests/ffi.rs`(PATH의 gcc·ar).
- 찾아 고친 버그 6개: (1) `equals(x, x)`에서 `&mut` 두 개(Miri), (2) 좁힌 유니온 펼치기가 네이티브에서 실패, (3) 문자열 리터럴 유니온에 문자열 메서드 없음, (4) `mmx run`이 `--link`를 못 받음, (5) 멈춘 요청마다 스레드가 쌓임(Windows는 `ExitThread`로 고침, Linux·macOS는 그대로 — 남은 일), (6) `[{…}, r]`이 `R[]`이 아니라 유니온 배열.
- 남은 일: Linux·macOS에서 멈춘 스레드 정리(5), 페이지 힙, 생성기에 워커·HTTP 핸들러·decimal 넣기.

## 끝난 묶음: 줄어드는 재귀 (2026-12-13, 커밋 `728578d`, Dafny식)

자세한 기록은 08 8장 *줄어드는 재귀*, 규칙은 `docs/marmot-rules.md` 3절. 요약:
- 자기 재귀를 받는다: 모든 자기 호출에서 같은 측정값이 줄어야 한다(구조: 매개변수의 일부 / 정수: `n`·`xs.length`·`한계 - i`가 0 이상이고 1 이상 줄어듦). 못 보이면 `MMX-E405`, 인자마다 이유를 말한다. 상호 재귀·자기를 워커로 시작하기는 E401 그대로.
- 철자 `decreases(식);`(본문 첫 문장, 표준 함수, 실행 때 아무것도 안 함). 구현 `crates/mmx/src/decreases.rs`, 검증기 `check_fn` 끝에서 부른다(호출 이름은 모듈 붙은 이름 `파일#f`로 비교).
- 런타임: `main`을 256 MiB 스택 스레드에서, 서버·워커 스레드 64 MiB. Windows에서 스택 넘침은 `mmx: stack overflow (recursion too deep)` + 101.
- 시험: `check_errors.rs`의 `decreasing_recursion`, golden `tests/native/recursion`(Bun과 같음), `crates/mmx-cli/tests/deep_recursion.rs`.
- 작업 중 찾아 고친 것(커밋 전): 처음 붙였을 때 검사가 아무것도 거부하지 않았다(호출 이름이 `파일#f`라 짧은 이름과 비교가 늘 틀림); 자기 호출을 E401에서 빼자 `workers.start(자기)`도 빠져나갔다(다시 E401).
- 남은 일: 사전식 측정(`decreases(m, n)`, 아커만), 상호 재귀(함께 줄어드는 측정), Linux·macOS의 스택 넘침 메시지(지금은 OS 신호), 측정값 추론을 더 넓히기(사실 셋 이상의 합, `Map` 크기).

## 다음 묶음: TS와 다르게 도는 마찰 줄이기 (사용자 지시 2026-12-13 "3가지 다 넣고 재귀작업 다음으로 하자")

세 가지: (1) Swift식 값 의미(TS의 바꾸기 습관 허용), (2) 고칠 코드를 정확히 보여 주는 오류 + `mmx fix`, (3) TS와 숫자가 조용히 달라지는 곳은 컴파일 오류나 분명한 실행 중 멈춤. 08·README·AGENTS·marmot-rules·`mmx doc`·todo-api(간단해지면)·시험. Windows에서만.

정한 설계:
1. **숫자 (먼저)**: 지금 조용히 다른 곳은 큰 정수뿐(`/`·int+float·비트 연산·`**`는 이미 컴파일 오류). 불변식 "모든 `int` 값은 TS 수(double)가 정확히 담는 값": 정수 리터럴이 double로 정확하지 않으면 E213(고칠 코드: TS가 반올림한 값), `+ - *`·`intDiv`·단항 `-` 결과가 ±2^53 밖이고 double로 정확하지 않으면 실행 중 멈춤(101, `mmx: int result not exact as a TS number`), `toInt`는 그런 값이면 `none`, `json.decode`는 오류, C가 돌려준 int는 멈춤. 저장은 64비트 그대로(2^60처럼 정확한 값은 됨). 소유자 결정 "int 64비트"의 뜻을 08에 고쳐 적음. golden `int64`·`ffiC`·`numbers` 손보기.
2. **값 의미**: 함수 안 지역 변수(`const`·`let`, 매개변수·반복 변수·전역 아님)에 `xs.push(…)`·`unshift`·`pop()`·`shift()`(문장이나 `const x = xs.pop();`, 값은 `Option<T>`)·`splice`·`sort(cmp?)`·`reverse()`(문장만)·`xs[i] = v`(0 ≤ i ≤ length, 끝이면 덧붙임, 그 밖은 멈춤)·`p.f = v`·`p.f += …`·`p.f++`(깊이 1)·Map `m.set`·`m.delete`·`m.clear`(문장만)을 허용. syntax.rs에서 그 변수를 다시 묶는 `Assign`(표시 `mutation`)으로 낮추고 런타임의 "혼자면 제자리" 함수를 쓴다. **TS와 같은 결과를 보장하는 규칙**(검증기, 새 파일 `crates/mmx/src/mutation.rs`): (a) 바꾸는 변수의 초깃값·다시 묶는 값은 새 값이어야 함(리터럴, `[...x]`, `{ ...x }`, `map`·`filter`·`slice`·`concat`·`toSorted`·`split` 등 새 배열을 주는 메서드, `map.empty()`) — 아니면 오류, 고칠 코드 `[...식]`; (b) 그 변수(참조 타입 값)를 다른 곳이 붙잡는 읽기(다른 변수에 담기, 배열·레코드에 넣기, 결과가 참조 타입인 호출의 인자, `{ ...p }`는 깊이 1이라 괜찮음)가 그 뒤에 바꾸기가 올 수 있는 자리면 오류(TS에선 함께 바뀜) — `return`·결과가 값 타입인 호출·`.length`·원소 읽기·템플릿은 괜찮음; (c) `for…of xs` 안에서 `xs`를 바꾸면 오류(TS는 늘어난 원소도 돎), `for (…; i < xs.length; …)` 안도 E403; (d) 매개변수를 바꾸면 오류(부른 쪽이 봄), 고칠 코드 `const ys = [...xs];`; (e) 화살표 함수 안에서 바깥 변수를 바꾸면 E210 그대로. 루프 안의 읽기와 바꾸기는 순서와 상관없이 겹친다고 본다(안전한 쪽).
3. **고칠 코드 + `mmx fix`**: `Diagnostic`에 기계가 적용할 수 있는 바꾸기(`edit: 위치 + 새 글`)를 더한다. TS 습관 오류마다 정확한 바꾸기: `==`→`===`, `var`→`let`, `T | null`→`Option<T>`, `int / int`→`toFloat(a) / toFloat(b)`, int+float→`toFloat(n)`, 문자열 `<`→`str.compare(a, b) < 0`, `String(x)`→`` `${x}` ``, `forEach`→`for…of`, `p.a.b = v`→`p.a = { ...p.a, b: v }`, 새 값이 아닌 초깃값→`[...식]`, 매개변수 바꾸기→복사 등. `mmx fix <파일>…`이 바꾸기를 적용하고 다시 검사(결정론, 바뀐 곳 수를 알림). LSP 코드 액션은 다음에.
4. 문서·시험: check_errors(허용·거부·메시지), golden(`tests/native/mutation`, Bun과 같음), `mmx fix` 시험(바뀐 파일이 검사를 통과), rules_sync.

## todo-api를 만들며 드러난 불편·빠진 기능 (2026-12-13, 이번 작업의 핵심 결과)

`apps/todo-api`(GET·POST·PATCH·DELETE, SQLite)는 검증기를 한 번에 통과했고 동작도 맞았다. 대신 아래가 걸렸다. 위가 더 급하다. **1~10, 12~15는 고쳤거나 문서로 정리했다(위 9·10).** 남은 것은 11.

1. (고침) **`db`에 지우기가 없다.** `DELETE`를 `deleted: boolean` 필드로 흉내 내고, 읽는 곳마다 걸러야 했다(`live()` 도우미). `db.delete(t, id): Result<T, DbError>`가 필요하다.
2. (고침) **`db`에 조건 조회가 없다.** 목록·검색은 `db.all` 뒤 메모리에서 `filter` — 행이 많으면 요청마다 전부 읽는다. 최소한 정렬·개수 제한, 나아가 필드 같음 조건.
3. (고침) **JSON 본문을 타입으로 바로 읽을 수 없다.** `json.parse` → `json.get` → `kind` 검사를 필드마다 손으로 쓴다(`field()` 도우미, 타입 검사 분기). 런타임에는 이미 타입 설명으로 JSON을 값으로 바꾸는 코드(함수 진입점)가 있으니 `json.decode<T>(text): Result<T, string>`을 열면 줄 수가 크게 준다.
4. (고침) **응답이 늘 JSON이고 헤더를 못 준다.** `204 No Content`, `201`의 `Location`, CORS, 텍스트·HTML 응답이 안 된다. 요청 헤더도 못 읽는다(인증 토큰, `Content-Type` 검사 불가).
5. (고침) **`handle` 안에서 실행 중 멈춤이 서버 전체를 끝낸다.** int 넘침·DB 오류가 나면 프로세스가 101로 끝난다. 그 요청에만 500을 돌려주고 계속 받는 쪽이 맞다.
6. (고침) **테스트 함수가 능력을 받을 수 없다.** `test…(): Check[]`는 매개변수가 없어서 `db`를 쓰는 `handle`을 `mmx test`로 시험할 수 없다. 지금은 밖에서 HTTP로만(Rust 시험) 확인한다. 테스트용 메모리 `db`를 넘겨주는 길이 필요하다.
7. (고침) **필드 경로로는 타입이 좁혀지지 않는다.** `if (r.value.kind !== "string") return …; r.value.value`가 E201이라 `const j = r.value;`를 한 번 더 써야 한다(좁히기는 `const`·매개변수만).
8. (고침) **라우트 인자 꺼내기가 번거롭다.** `http.match`가 `Map`을 돌려줘서, 패턴에 있어 반드시 있는 `:id`도 `unwrapOr(m.value.get("id"), "")`로 꺼낸다.
9. (문서로 정리) **길이 검사 단위가 헷갈린다.** "제목 1~200자"를 `title.length`(UTF-16)로 쓸지 `str.len`(코드 포인트)으로 쓸지 매번 골라야 한다(이모지는 2로 셈).
10. (고침) **로그를 남길 수 없다.** `handle`에는 stderr도 `console`도 없다(전역 I/O 금지). 요청 로그용 능력(예: `log: Log`)이 필요하다.
11. (고침) **요청을 하나씩만 처리한다.** 느린 요청 하나가 모두를 막는다(동시성 없음 — 1단계 결정 Q10). 작은 내부 도구에는 충분.
12. (문서로 정리) **`json.encode`의 필드 순서가 이름 순이다**(`{"done":…,"id":…,"title":…}`). JS `JSON.stringify`는 적은 순서라 TS 습관과 다르다(결정론 때문에 고른 규칙이지만 문서에 더 드러낼 것).
13. (고침) **id 만들기:** `rand.uuid()`뿐이라 정렬용으로 `clock` 능력과 `createdMs` 필드를 따로 둬야 했다.
14. (고침) **실행 파일 크기:** Windows 기준 디버그 빌드 `mmx`로 69MB, 릴리스 16MB, 디버그 정보를 떼면 7.1MB. `mmx build`가 떼는 선택(`-s`)이 있으면 좋다.
15. (문서로 정리) (언어 밖) Windows Git Bash의 `curl -d '한글'`은 UTF-8이 아니게 보내 400이 난다 — 서버는 맞게 거부한 것. 파일로 보내면(`--data-binary @body.json`) 된다.

## 남은 일 (순서)

0. **기능 확장 차례(소유자 결정 2026-12-13, 08 8장 *기능 확장*, AGENTS.md):** ~~C 함수 부르기~~(끝 `603bfcb`: `declare function` + `ffi: Ffi`, `mmx build --link`, E303) → ~~패키지 관리~~(끝 `279f762`: `mmx add`·`mmx fetch`, `crates/mmx-cli/src/packages.rs`, 적재기는 `mmx:이름/…` 경로) → ~~상속 없는 `class`~~(끝: 구문 낮추기 `P`·`P.new`·`P.m`, class 타입은 이름으로 구분, E119, golden `tests/native/classes`) → ~~메시지 주고받기~~(끝: `workers.start/postMessage/receive`, `Worker<In, Out>`, 런타임 `Plain` 복사, golden `tests/native/workers`) → ~~요청 동시 처리~~(끝: 아래 1) → ~~VS Code~~(끝: `mmx lsp` + `editors/vscode`, 08 8장 기록) — **기능 확장 차례는 모두 끝났다.** 아래는 그때 적어 둔 메모(기록용). 원래 문장: VS Code 지원(`mmx lsp`: Rust `tower-lsp-server`로 검증기 감싸기 — 진단·hover 타입·정의로 가기·완성; 확장은 `vscode-languageclient` 작은 TS 클라이언트, VS Code 내장 TS 문법으로 색칠, `.mmx.ts` 등록, `vsce`로 .vsix만 만들고 마켓 게시는 안 함). `async`/`await`·디버거는 이 차례에 없다. 시험은 Windows에서만, 단계마다 커밋·푸시·짧은 보고.
   - `class` 구현 메모: oxc `Class` 노드를 `syntax.rs`에서 읽어 (1) 필드들로 레코드 타입 별칭 `type 이름 = { … }`, (2) 메서드마다 맨 위 함수 `이름$메서드(this: 이름, …)`, (3) `new 이름(…)`은 생성자 본문을 필드 값 레코드를 돌려주는 함수로 낮추면 검증기·네이티브는 그대로 쓴다(재귀·부작용 검사도 그대로). `x.m(a)`는 검증기의 메서드 해석(`ExprKind::Method`)에서 받는 값 타입이 그 클래스면 `이름$메서드(x, a)` 호출로 바꾼다. 필드 대입(`this.a = …`)은 생성자 안에서만, 나머지는 E106; `with`식 갱신은 `{ ...this, a }`. `extends`·`abstract`·`protected`·`static`·getter/setter는 새 오류 코드(E1xx)로 거부하고 합성을 권한다. `implements I`는 그 레코드가 `I`의 부분 타입인지 검사. 오류 코드를 더하면 `diag.rs`·`docs/marmot-rules.md` 표를 함께 고친다(`rules_sync` 시험).
   - 메시지 주고받기 메모: 런타임 값은 `Rc`라 스레드를 못 넘으니 `json.encode`처럼 타입 설명으로 `serde_json::Value`(또는 글)로 바꿔 넘기고 받는 쪽에서 `decode`로 새로 만든다(구조적 복제). 워커 = 자기 스레드에서 `export function` 하나를 도는 것; 시작은 능력(예: `workers: Workers`)이 필요. 이름은 웹의 `postMessage`·`onmessage`를 따르되 검증기가 볼 수 있게 함수형으로 설계할 것. 런타임 전역 `DB` 연결은 이미 `Mutex`라 워커끼리 공유된다(공유 메모리를 막는 규칙과 맞는지 판단 필요 — DB는 바깥 자원).
   - VS Code 메모: `mmx lsp`(새 의존성 `tower-lsp-server`, `tokio`)는 `mmx::check_source`·진단(`diag.rs`의 위치)을 감싼다. 확장은 저장소에 `editors/vscode/`(package.json·작은 `extension.ts`), `vsce package`로 .vsix. 하드 제약 1(MCP·HTTP 데몬 금지)과 부딪히지 않게 LSP는 표준 입출력만 쓴다.
1. ~~불편 11(요청 동시 처리)~~ — **끝(요청 스레드 여럿 + 요청마다 DB 트랜잭션, 시험 `crates/mmx-cli/tests/concurrent.rs`, 08 8장 기록).** 처음 적었던 방식: 메시지 주고받기(워커) 다음에 한다. 요청마다 일꾼 스레드 여럿(각자 자기 Rc 힙)이 나눠 받되, **DB를 처음 건드린 요청은 그 요청이 끝날 때까지 DB 잠금을 쥔다**(읽기든 쓰기든). 그래서 DB를 쓰는 요청끼리는 차례대로라 `get` 뒤 `update`가 덮어써지지 않고(직렬화 보장, 검증기가 따질 것 없음), DB를 안 쓰는 요청(계산·`net.get` 등)만 함께 돈다. 메모리 DB도 연결 하나라 그대로. 이유: 검증기가 경쟁 상태를 증명할 수 없으니 런타임이 막는 가장 단순한 방법. 하드 제약 4(1단계 동시성 없음)는 언어에 동시성을 드러내지 않으므로(프로그램 쪽은 그대로 순차) 이 방식과 맞다 — AGENTS.md·08에 같이 적을 것.
2. 이번 변경들(불편 1~15) 뒤 다른 OS CI 결과는 아직 보지 않았다(소유자 지시로 Windows에서만 시험). 링크 옵션(`-Wl,--gc-sections -s`, macOS `-Wl,-dead_strip`)이 다른 OS에서 처음 돈다.
3. 다른 운영체제용으로 만들기(크로스 컴파일 — 대상별 런타임 라이브러리와 링커), MSVC 대상.
4. TS 내장 함수 다음 후보(지금은 "제외"): `toPrecision`·`toExponential`·`toString(radix)`, `indexOf`·`includes`의 시작 위치 인자, `flat(depth)`, 날짜 계산.
5. 08 8장 1단계 남은 항목(1-5 재측정 등)과 성공·중단 기준 판단.
6. 미룬 것: 링커(lld)를 `mmx`와 함께 배포, `decimal`의 i128 넘는 값.

## 알아 둘 것

- 개발 컴퓨터: Windows, Rust 호스트 `x86_64-pc-windows-gnu`. ring·SQLite는 PATH의 gcc로 컴파일된다. Bun·Node가 깔려 있어 golden 기대 출력을 JS로 확인할 때 쓸 수 있다(저장소에는 넣지 않음).
- golden 만들기: `tests/native/<이름>/main.mmx.ts` + `expected.json`(`entry`, `runs[{args, stdout, stderr, code}]`). 근삿값 수학 함수(`sin`·`exp` …)는 엔진·OS마다 끝자리가 달라 `toFixed`로 자리를 정해 찍는다.
- 커밋 작성자는 noreply 주소(`git -c user.name=officialjaykoo -c user.email=259229632+officialjaykoo@users.noreply.github.com commit`), 강제 푸시 금지, 기능마다 커밋·푸시, 짧게 보고.
- 대화 용량이 85%를 넘으면 이 문서를 갱신하고 멈춘다.
