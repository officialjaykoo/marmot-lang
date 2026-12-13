# 이어받기 문서 (2026-12-13)

다음 작업 세션이 처음 읽을 문서다. 결정의 근거는 `docs/spec/08-redesign.md`(8장 "네이티브 출력 넓히기" (1)~(9))에 있다.

## 지금 상태

- 커밋 `6118fd6` (main). 태그 **`legacy-ts`** = 같은 커밋 — TS 뒷단과 옛 TS 구현을 지우기 직전의 상태. 되돌아볼 때 이 태그를 본다.
- `bun run check` 종료 코드 0, 테스트 334개 통과.
- 네이티브(`mmx build --target native`)가 다루는 것: 언어 전체(문자열·`float`·`decimal`·배열·Map·레코드·유니온·`switch`·제네릭·화살표 함수), 정규식(`regress`), 능력 `Fs`·`Rand`·`Clock`·`Net`(`ureq`+`rustls`/ring)·`Db`(`rusqlite` bundled), 진입점 `main(): int|boolean`과 `main(cli, …능력): Exit`(`db`는 `--db` 파일, 없으면 메모리).
- 네이티브가 아직 못 하는 것(위치와 함께 거부): `handle`(HTTP 서버 진입점), `http.match`, 함수 진입점(`mmx run 파일 함수 '<json>'`), `assertEqual`·`assertTrue`(`mmx test`).
- 런타임: `crates/mmx-rt`(정적 라이브러리 `libmmx_rt.a`, `cargo build`가 `mmx` 옆에 만듦). 값은 모두 `Rc`, 제자리 수정은 `Rc::make_mut`, 레코드는 `Rc<[i64]>`(머리 3단어). 링크는 rustc 없이 C 링커 직접(`crates/mmx-cli/build.rs`가 링커·인자를 적어 둠; windows-gnu는 Rust에 딸린 mingw gcc). `MMX_LINKER`, `MMX_RT_LIB`로 바꿀 수 있다.

## 소유자 결정 (2026-12-13)

1. **TS를 싹 걷어낸다** — `handle`을 기다리지 않는다.
2. `handle`(HTTP 서버)과 `http.match`는 지금 언어에서 뺀다. 쓰면 "아직 지원 안 함" 오류. 나중에 `tiny_http`로 네이티브 재도입.
3. TS 때문에 생긴 제약을 푼다: 정수는 진짜 i64, 문자열 길이 허용.
4. 그다음 묶음: TS 내장 함수를 같은 이름·같은 동작으로 채운다.
5. 라이브러리: 정규식 `regress`(Rust regex·fancy-regex 금지), HTTP 클라이언트 `ureq`+`rustls`(OpenSSL 금지), DB `rusqlite` bundled, HTTP 서버는 나중에 `tiny_http` 후보.
6. 런타임은 Rust 표준 라이브러리 위에 얇게(직접 만든 자료구조·알고리즘 대신 표준·검증된 크레이트).

## 남은 순서

### 1. TS 걷어내기 (태그 `legacy-ts`는 이미 붙음)

1. **golden 먼저:** 네이티브로 도는 테스트 프로그램(`tests/mmx/native.test.ts`의 PROGRAMS·ARGS·REUSED, net 테스트)과 `examples/t1~t7` 중 네이티브로 도는 것의 **지금 출력**(stdout·종료 코드·stderr)을 기대 출력 파일로 저장한다. 위치 예: `tests/native/<이름>/main.mmx.ts` + `expected.stdout` (+ `args`, `expected.code`). 저장 직후 네이티브 결과가 그것과 같은지 확인한다.
2. **Rust 쪽:** `crates/mmx/src/ts.rs`(TS 코드 생성)와 `std/ts/rt.ts`를 지운다. `mmx build`는 기본이 네이티브(`--target` 옵션 제거 또는 native만), `mmx run`은 네이티브로 빌드해 실행, `mmx test`는 네이티브로(아래). 함수 진입점은 네이티브로 옮기거나, 쓸 곳이 없으면 빼고 문서에 적는다(판단).
3. **`mmx test` 네이티브화:** `assertEqual`(=`equals`)·`assertTrue`를 런타임 함수로, 테스트 함수들을 차례로 부르는 진입 코드를 생성. 지금 동작은 `tests/mmx/test-command.test.ts`와 08의 `mmx test` 기록 참고.
4. **TS·Bun 쪽 삭제:** `src/`(옛 TS 컴파일러·검증기), `tests/`의 TS 테스트, `fixtures/`, `benchmarks/`(Bun 하네스 — 쓸 데가 남는지 판단, 애매하면 지우지 말고 목록), `package.json`·`bun.lock`·`biome.json`·`tsconfig.json`·`node_modules`, `scripts/`, `schemas/`, `dist/`. **애매한 파일은 지우지 말고 목록으로 보고.**
5. **테스트는 `cargo test` 하나로:** golden 비교 테스트를 Rust 통합 테스트로(예: `crates/mmx-cli/tests/native.rs`가 `mmx` 바이너리로 빌드·실행해 기대 출력과 비교, `MMX_LEAK_CHECK=1`로 남은 값 0 확인). net 테스트는 Rust로 작은 서버를 띄우거나(표준 `TcpListener`로 충분) 빼고 목록에.
6. **완료 판정 명령 교체:** `bun run check` → `cargo fmt --check && cargo clippy --all-targets -q -- -D warnings && cargo test -q` 같은 하나. `AGENTS.md` 하드 제약 8(완료 판정)·2(Bun)·3(생성 TS 타입 우회 금지 — TS 출력이 없어지므로 문구 정리)도 함께 고친다.
7. **`handle`·`http.match` 빼기:** 검사기에서 "아직 지원 안 함" 오류(새 코드 E1xx/E2xx 중 판단, 08 Q15 규칙). `examples/t7_notes_api.mmx.ts`는 `handle`을 쓰므로 예제에서 빼거나 보관(판단·보고).

### 2. TS 때문에 생긴 제약 풀기

- **정수 i64:** ±2^53 검사(`mmx_panic(1)`, 컴파일러의 `check_range`) 대신 i64 넘침 검사(Cranelift `sadd_overflow` 등 또는 trap). 넘치면 지금처럼 `mmx: int overflow`로 멈추는 쪽을 권함(판단·문서화). `float` 변환·`json` 숫자(정수가 2^53을 넘으면 정밀도) 규칙도 문서화.
- **문자열 길이:** `.length` 허용, 단위는 코드 포인트를 권함(`str.len`과 같게 — 08 Q7 갱신). `s[i]`는 판단.
- 08 Q6·Q7, `docs/marmot-rules.md` 표·오류 코드 표를 함께 고친다.

### 3. 문서

- `docs/spec/00~06`은 `docs/archive/`로 옮기기 권함(지우기도 가능, 판단). `docs/cli-reference.md`, `docs/mmx-ir-reference.md`가 옛 구현용이면 함께.
- `README.md`·`AGENTS.md`·08·`docs/marmot-rules.md`를 "TS 문법(`.mmx.ts`, oxc) → Rust 컴파일러 → 네이티브 실행 파일" 하나로 갱신하고, 이 결정을 **owner decision 2026-12-13**으로 08에 기록.

### 4. 다음 묶음: TS 내장 함수 채우기 (아직 안 함)

- 목록 기준: TypeScript `lib.es5.d.ts`~`lib.es2023.*.d.ts`. 범위: Array(map/filter/reduce/find/findIndex/some/every/includes/indexOf/slice/concat/join/sort/reverse/flat/flatMap/at …), String(split/trim/includes/startsWith/endsWith/replace/replaceAll/padStart/padEnd/slice/toUpperCase/toLowerCase/repeat/at …), Math, Number(parseInt/parseFloat/toFixed/isInteger …), JSON.parse/stringify, Map/Set, Object.keys/values/entries, Date는 최소.
- 항목마다 상태(지원 / 금지+대안 / 제외)를 docs의 표로. 금지 항목은 오류 메시지에 대안.
- 원본을 바꾸는 메서드(push, sort, reverse, splice …)는 불변 규칙에 맞게 처리(새 값 버전만 허용 등) — 판단·문서화.
- 동작 기준은 ECMAScript 명세. tc39/test262에서 옮길 수 있는 것을 golden 테스트로(아이디어·입출력만). AssemblyScript std 구성 참고.
- 구현은 Rust 표준 라이브러리 위에 얇게.

### 5. 그 뒤

- (b) `handle` 네이티브 재도입 (`tiny_http`), `http.match` 함께.
- (c) 기본 불변 규칙(값은 바뀌지 않음, `let` 다시 묶기만)이 검증기에 실제로 다 들어가 있는지 확인하고 빠진 곳 보고.
- 미룬 것: MSVC 대상 링크, 링커(lld)를 `mmx`와 함께 배포, `decimal`의 i128 넘는 값.

## 알아 둘 것

- 개발 컴퓨터: Windows, Rust 호스트 `x86_64-pc-windows-gnu`. ring·SQLite는 PATH의 gcc로 컴파일된다.
- 배터리로 돌면 CPU가 1.2GHz로 내려가 시간 제한 테스트가 실패할 수 있다(옛 TS 테스트에서 있었음).
- 커밋 작성자는 noreply 주소(`git -c user.name=officialjaykoo -c user.email=259229632+officialjaykoo@users.noreply.github.com commit`), 강제 푸시 금지, 기능마다 커밋·푸시, 짧게 보고.
- 대화 용량이 85%를 넘으면 이 문서를 갱신하고 멈춘다.
