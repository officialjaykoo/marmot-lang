# MarmotLang (`marmot`)

> **AI가 짠 코드를 실행 전에 보장하는 언어: TS처럼 쉽게 쓰고, Rust만큼 믿을 수 있고, Go 정도로 빠르다.**
>
> *A language that verifies AI-written code before it runs: written like TypeScript, as dependable as Rust, about as fast as Go.*

```
TS 문법 (.marmot.ts) ──► Rust 컴파일러 marmot (oxc 파서 → Marmot IR → 검증) ──► 네이티브 실행 파일 (Cranelift + 런타임)
```

## 현재 상태 (2026-12-15)

- **목표 (소유자 결정 2026-12-14):** AI 에이전트가 코드를 쓰는 언어, 그리고 AI 소프트웨어를 만드는 데 쓰는 언어(둘이 부딪치면 앞의 것). "TypeScript를 위한 Mojo": 네이티브, 검증, AI를 위해 — Bun·Deno 복제가 아니라 이벤트 루프·`Promise`·npm은 없다.
- 이름은 `marmot`(옛 `mmx`, Intel MMX와 겹쳐 2026-12-15에 바꿈). 오류는 `MARMOT-E###` 코드와 영어 메시지, `--format json`은 범위와 기계가 적용할 수 있는 고치기를 준다.
- 1단계 진행 중. `marmot check`·`ir`·`build`·`run`·`test`가 여러 파일(import), 사용자 제네릭, 상속 없는 `class`, 표준 라이브러리(TS 내장 함수 이름 그대로), 정규식, 능력 `Fs`·`Db`·`Net`·`Rand`·`Clock`·`Log`·`Ffi`·`Workers`를 다룬다. `examples/`의 과제 6개가 판정 호출 golden을 모두 통과한다.
- 기능 확장(소유자 결정 2026-12-13): C 함수 부르기(`declare function` + `ffi: Ffi`), git 기반 패키지(`marmot add`, `marmot.json`·`marmot.lock`), 상속 없는 `class`, 공유 없는 워커(`workers.start`·`postMessage`·`receive`, 값은 복사), HTTP 요청 동시 처리(요청마다 DB 트랜잭션 하나). 줄어드는 자기 재귀(`decreases`, 소유자 결정 2026-12-13). `while`·`do...while`(끝남을 못 보이면 경고, `--strict`에서 오류; 소유자 결정 2026-12-14).
- **소유자 결정 2026-12-13:** TS 출력(TS 뒷단)·Bun·옛 TS 구현을 지웠다(태그 `legacy-ts`). `int`는 64비트에 저장하되 값은 TS 수가 정확히 담는 것만(그 밖은 컴파일 오류나 실행 중 멈춤 — TS와 조용히 다른 수는 없음), 문자열 `.length`는 TS와 같은 UTF-16 길이. HTTP 서버 진입점 `handle`·`http.match`는 `tiny_http`로 다시 들어왔다. 첫 실제 프로그램: [`apps/todo-api`](apps/todo-api/main.marmot.ts)(SQLite를 쓰는 할 일 REST API). Windows에서 curl로 한글을 보낼 때는 `-d '…'` 대신 UTF-8 파일(`--data-binary @body.json`)을 쓰거나 먼저 `chcp 65001` — 아니면 콘솔 코드 페이지로 보내져 서버가 400으로 거부한다(올바른 거부).
- 기준 문서: [`docs/spec/08-redesign.md`](docs/spec/08-redesign.md), 규칙 한 장 요약: [`docs/marmot-rules.md`](docs/marmot-rules.md), 남은 일: [`docs/HANDOFF.md`](docs/HANDOFF.md).

## 한눈에

```ts
type Line = { sku: string; qty: int; unit_price: decimal };
type InvoiceError = "EMPTY_INVOICE" | "INVALID_QUANTITY";

export function total(lines: Line[]): Result<decimal, InvoiceError> {
  if (lines.length === 0) {
    return err("EMPTY_INVOICE");                 // throw 대신 Result
  }
  let sum = dec.fromInt(0);
  for (const l of lines) {
    sum = dec.add(sum, dec.mul(l.unit_price, dec.fromInt(l.qty)));   // decimal은 정확한 소수
  }
  return ok(sum);
}
```

- **문법:** TS 부분집합(`.marmot.ts`). `any`·`null`·`throw`·`interface`·`enum`·상속(`extends`)·`async`가 없다. `class`는 상속 없이 필드(읽기 전용)와 메서드만 둔다(값은 `new`로만 만들고, 고친 값은 새 인스턴스). TS처럼 보이는데 다르게 동작하는 것은 없다(같은 이름이면 같은 동작, 다르면 다른 이름).
- **동시성:** 언어에는 공유 메모리·`async`가 없다. 병렬 일은 워커(자기 스레드·자기 힙, 메시지는 복사)로, HTTP 서버는 요청 여럿을 함께 받고 요청 하나의 DB 일은 트랜잭션 하나로 묶는다.
- **검증 (`marmot check`):** 타입, `Option`·`Result` 처리, 빠짐없는 `switch`, 값 바꾸기(지역 변수의 `push`·`p.f = v`는 그 변수만 바꾸고, 같은 값을 다른 이름도 붙잡으면 거부 — TS와 결과가 같은 곳만), 부작용(능력 매개변수), 종료(`for`는 범위가 정해짐; `while`·재귀는 줄어드는 값 — 트리의 자식, 길이를 확인한 `xs.slice(1)`, `if (n <= 0) return` 뒤의 `n - 1`, `while (i < n)`의 `n - i`, 이진 탐색의 `hi - lo` — 을 검사기가 스스로 찾고, 못 찾으면 Dafny처럼 본문 첫 문장에 `decreases(hi - lo);`를 적는다. 못 보이면 경고(`--strict`에선 오류), 기저 경우 없는 재귀는 오류; 서로 부르는 재귀는 없음). 오류마다 "TS에선 이렇게 하지만 여기선 이렇게"와 고친 코드를 보여 주고, TS 습관(`==`, `var`, `T | null`, `int / int`, `String(x)`, `forEach` …)은 정확히 바꿀 글을 보여 준다 — `marmot fix`가 그대로 적용한다.
- **출력:** Cranelift 목적 파일을 C 링커로 런타임 정적 라이브러리(`crates/marmot-rt`, Rust 표준 라이브러리 위의 얇은 층)와 묶은 실행 파일 하나.
- **값은 등 뒤에서 바뀌지 않는다:** 지역 변수는 TS처럼 `xs.push(x)`·`p.f = v`로 바꿀 수 있지만 바뀌는 것은 그 변수 하나다. 그 값을 붙잡은 다른 변수·필드·함수는 바뀐 것을 보지 않는다(TS에선 함께 바뀌는 자리는 검사기가 거부하므로 결과는 TS와 같다). 매개변수로 받은 값은 바꿀 수 없다.
- **메모리:** Perceus 참조 카운트. 공유된 값은 바뀌지 않으므로 순환이 생기지 않고, 혼자 쓰는 값은 제자리에서 고친다(`xs.push(x)`도 새로 만들지 않음).
- **원칙:** 오프라인 도구(LLM API·MCP 없음), 결정론적 출력, `decimal`은 부동소수점으로 바꾸지 않음, MIT 라이선스.

## 쓰기

```bash
cargo build                                    # target/debug/marmot 와 런타임 libmarmot_rt.a
target/debug/marmot check examples/t2_top_words.marmot.ts
target/debug/marmot fix 내파일.marmot.ts                # 오류의 "고치기 (marmot fix)"를 그 파일에 적용 (예: tests/fix/before.marmot.ts → after.marmot.ts)
target/debug/marmot run examples/t2_top_words.marmot.ts top_words '{"text":"aa bb aa","limit":2}'
target/debug/marmot run examples/t5_csv_summary.marmot.ts sales.csv
target/debug/marmot test tests/test-command
```

네이티브 링크에는 C 링커(gcc·clang)가 필요하다(`MARMOT_LINKER`로 바꿀 수 있음).

### VS Code

`marmot lsp`(언어 서버, 표준 입출력만 씀)를 띄우는 확장이 [`editors/vscode`](editors/vscode/README.md)에 있다: 입력하는 동안 오류(TS 습관·여기 규칙·고친 코드), 마우스를 올리면 타입·시그니처, 정의로 가기(import 너머까지), 완성(`x.` 뒤 필드·메서드, `str.` 같은 이름공간). 색칠은 VS Code 내장 TypeScript 문법. 마켓에는 올리지 않고 로컬 `.vsix`로 설치한다:

```bash
cd editors/vscode && npm install && npm run package      # marmot-lang.vsix
code --install-extension marmot-lang.vsix                 # marmot가 PATH에 있거나 설정 marmot.serverPath
```

### 지원 대상

`marmot`는 **자기가 도는 컴퓨터용** 실행 파일을 만든다(다른 운영체제용으로 만들기는 아직 없음). 아래 대상은 GitHub Actions(`.github/workflows/check.yml`)가 커밋마다 완료 판정 명령 전체를 돌려 확인한다.

| 대상 | 운영체제·CPU | 목적 파일 | 링커 (기본) | CI 실행기 |
|---|---|---|---|---|
| `x86_64-pc-windows-gnu` | Windows x86-64 | COFF | Rust에 딸린 mingw gcc | `windows-latest` |
| `x86_64-unknown-linux-gnu` | Linux x86-64 | ELF (PIC, PIE로 링크) | `cc` | `ubuntu-latest` |
| `aarch64-unknown-linux-gnu` | Linux ARM64 | ELF (PIC) | `cc` | `ubuntu-24.04-arm` |
| `aarch64-apple-darwin` | macOS Apple 실리콘 | Mach-O (PIC) | `cc`(clang, 링커가 ad-hoc 서명) | `macos-latest` |
| `x86_64-apple-darwin` | macOS Intel | Mach-O (PIC) | `cc`(clang) | `macos-15-intel` |

- 목적 파일 형식·호출 규약(Windows x64 / System V / Apple ARM64)·macOS 심볼 앞 `_`는 Cranelift가 이 컴퓨터의 대상에 맞춰 정한다. 런타임 함수는 모두 64비트 값만 주고받아 규약 차이가 드러나지 않는다.
- 런타임과 링크할 시스템 라이브러리는 `cargo build` 때 `rustc --print native-static-libs`가 알려 주는 것을 그대로 쓴다(`crates/marmot-cli/build.rs`).
- Windows MSVC 대상(`*-windows-msvc`)의 `marmot`는 아직 링크를 하지 못한다(gnu 대상을 쓴다).
- 운영체제와 상관없이 같은 것: 출력 줄바꿈은 `\n`, `fs` 경로 구분자는 `/`(Windows에서는 `\`도 받음), 절대 경로·드라이브 문자·`..`는 `OUTSIDE_ROOT`, `fs.listFiles`는 코드 포인트 순, `clock.nowMs()`는 1970년부터의 밀리초. 실행 파일 이름에는 Windows에서만 `.exe`가 붙는다.

## 검증 (완료 판정 명령)

```bash
cargo fmt --check && cargo clippy --all-targets -q -- -D warnings && cargo build -q && cargo test -q
```

## 문서

- [08 설계 (기준)](docs/spec/08-redesign.md) · [규칙 한 장 요약](docs/marmot-rules.md) · [API 레퍼런스](docs/reference/README.md) · [TS 내장 함수 표](docs/builtins.md)
- [작업 규칙 `AGENTS.md`](AGENTS.md) — 모든 AI 도구와 사람이 따르는 하드 제약과 작업 순서 (`CLAUDE.md`는 이 파일을 가리키기만 함)
- AI 작성 벤치마크(재설계의 근거): 보고서·하네스는 지웠고 태그 `legacy-ts`의 `benchmarks/`에 남아 있다
- 옛 설계 기록: [`docs/archive/`](docs/archive/)

## 라이선스

MIT ([LICENSE](LICENSE))
