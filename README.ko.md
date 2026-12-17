# MarmotLang (`marmot`)

[English](README.md) · **한국어**

> **AI가 쓴 코드를 실행 전에 검증하는 언어. TypeScript처럼 쓰고, Rust처럼 믿을 수 있고, Go만큼 빠르다.**

marmot은 TypeScript 문법(`.marmot.ts` 파일)을 읽고, 엄격하게 검사한 뒤, 네이티브 실행 파일 하나로 만듭니다. AI 에이전트가 코드를 쓰도록 만들었기 때문에 모든 오류에 고정된 코드와 소스 위치가 있고, 가능하면 `marmot fix`가 그대로 적용하는 정확한 고침도 함께 나옵니다.

```
.marmot.ts  ──►  marmot (oxc 파서 → 검증기)  ──►  네이티브 실행 파일 (Cranelift + 런타임)
```

## 왜 쓰나

- **문법이 같으면 결과도 같다.** marmot이 받아들이는 TS 문법은 TS/Node와 똑같이 동작합니다. 다르게 동작할 코드는 **고침이 붙은 컴파일 오류**입니다. 같은 문법인데 뜻이 다른 일은 없습니다.
- **실행 전에 검사한다.** 타입, 값이 없는 경우와 `Result`, `switch`의 빠진 경우, 값을 누가 바꿀 수 있는지, 함수가 바깥세상에 무엇을 하는지, 재귀와 반복문이 끝나는지까지 봅니다. 오류마다 "TS에서는 이런 뜻, marmot에서는 이렇게, 고치려면 이렇게"를 알려 줍니다.
- **빠르고 작다.** 실행 파일 하나, 따로 깔 런타임 없음, 이벤트 루프 없음, npm 없음. 메모리는 참조 카운트(Perceus)이고 GC는 없습니다.
- **오프라인.** LLM API도, MCP도, 빌드 중 네트워크도 쓰지 않습니다. 같은 입력이면 출력도 바이트까지 같습니다.

## Hello, world

```ts
// hello.marmot.ts
// marmot: TS syntax, no async/Promise/npm
export function main(cli: Cli): Exit {
  const name = cli.args[0] ?? "world";
  return { code: 0, stdout: `Hello, ${name}!\n`, stderr: "" };
}
```

```bash
marmot check hello.marmot.ts          # hello.marmot.ts: no errors
marmot run hello.marmot.ts marmot     # Hello, marmot!
marmot build hello.marmot.ts          # a native executable
```

## 설치

Rust와 C 링커(`gcc` 또는 `clang`)가 필요합니다. 다른 링커는 `MARMOT_LINKER`로 지정합니다.

```bash
git clone https://github.com/officialjaykoo/marmot-lang
cd marmot-lang
cargo build --release                 # target/release/marmot (+ the runtime library)
```

`target/release`를 `PATH`에 넣으세요. `marmot init [dir]`은 새 프로젝트를 만듭니다: `main.marmot.ts`, 테스트, `intent.md`, `AGENTS.md`, `marmot.json`.

지금은 Windows(`x86_64-pc-windows-gnu`)만 시험합니다. Linux(x86-64, ARM64)와 macOS(Apple 실리콘, Intel)는 설계상 지원하지만 돌려 보지는 않았습니다. `marmot`은 실행 중인 컴퓨터용 실행 파일만 만듭니다(크로스 컴파일 없음).

## 명령

| 명령 | 하는 일 |
|---|---|
| `marmot check f.marmot.ts` | 검사만 (`--format json`은 위치와 고침, `--effects`는 함수별 효과, `--strict`는 경고를 오류로) |
| `marmot fix f.marmot.ts` | 오류가 가진 정확한 고침을 적용 |
| `marmot run f.marmot.ts [args]` · `marmot build` · `marmot test` | 실행, 실행 파일 만들기, `*.test.marmot.ts` 시험 |
| `marmot explain E209` | 오류 코드마다 짧은 설명 한 쪽 |
| `marmot add <git url>@<tag>` | 패키지 추가 (`marmot.json`, `marmot.lock`) |
| `marmot doc` · `marmot lsp` | API 레퍼런스 만들기 · 언어 서버 (VS Code 확장은 [`editors/vscode`](editors/vscode/README.md)) |

## 핵심 규칙

- **보통의 TypeScript로 쓴다.** 거부되는 것: `any`, `unknown`, `as`, `@ts-ignore`, `var`, `==`, `async`/`Promise`, npm `import`, 클래스 상속(`class X extends Error`만 예외). TS에 없는 이름은 `int`, `decimal`, `Result<T, E>`, `equals(a, b)`, `decreases(n)` 정도입니다.
- **바깥세상과의 일은 능력(capability) 매개변수로만 한다:** `fs: Fs`, `net: Net`, `clock: Clock`, `rand: Rand`, `log: Log`, `env: Env`, `proc: Proc`. `console`, `fetch`, `process`, `Date.now`, `Math.random`은 없습니다. 검증기가 함수마다 효과를 알아내고, `marmot.json`이 있으면 그 `"permissions"`가 허락해야 합니다(E304).
- **값이 모르는 사이에 바뀌지 않는다.** 지역 변수의 `xs.push(x)`, `p.f = v`는 그 변수만 바꿉니다. 다른 이름이 그 변화를 볼 수 있는 곳이면 검증기가 거부합니다(E217).
- **실패는 값이다**(`Result`). **숫자는 TS와 조용히 달라지지 않는다:** `int`는 TS 숫자가 정확히 담는 값만 가집니다.
- **반복문과 재귀는 끝나야 한다:** 검증기가 줄어드는 값을 찾거나, 직접 `decreases(expr);`를 씁니다. 보이지 못하면 경고이고 `--strict`에서는 오류입니다.
- **스레드는 아무것도 공유하지 않는다:** TS의 `new Worker(...)`와 `postMessage`를 쓰고, 메시지는 옮기거나 복사합니다.

규칙 전체 한 쪽: [`docs/marmot-rules.md`](docs/marmot-rules.md). 받아들이는 TS 문법과 거부하는 문법: [`docs/ts-syntax.md`](docs/ts-syntax.md). (규칙 문서는 영어입니다.)

## 패키지와 C

- **패키지**는 `.marmot.ts` 파일이 든 git 저장소입니다: `marmot add <git url>@<tag>` 하고 `import { f } from "name/file.marmot.ts"`. 무거운 부분은 공식 패키지이고 코어에는 없습니다: `sqlite`(`db: Db`), `http-server`(`handle`, `http.*`), `tensor`(`Tensor<[R, C]>`, `simd.matmulFast`). 오류 MARMOT-E305가 정확한 `marmot add` 줄을 알려 줍니다. [`docs/rules/10-packages.md`](docs/rules/10-packages.md) 참고.

  ```bash
  marmot add https://github.com/officialjaykoo/marmot-sqlite@v0.1.0 --as sqlite
  marmot add https://github.com/officialjaykoo/marmot-http-server@v0.1.0 --as http-server
  marmot add https://github.com/officialjaykoo/marmot-tensor@v0.1.0 --as tensor
  ```
- **C 함수:** `declare function`과 능력 `ffi: Ffi`를 씁니다(`marmot build --link name`).

## 속도

손으로 쓴 Go와 같은 실행에서 번갈아 잰 값입니다(여러 번의 중앙값, 프로세스 전체 시간, x Go = marmot 시간 ÷ Go 시간, 1보다 작으면 Go보다 빠름). i3-1315U 노트북, Windows, 실행마다 흔들림 약 ±7%.

| 프로그램 | x Go |
|---|---:|
| `sort` (숫자 30만 개: `toSorted`, `map`, `filter`, `reduce`) | 0.65 |
| `strings` (40만 글자 문자열 만들고 훑기) | 0.63 |
| `counting` (`Map`에 키 40만 개) | 0.99 |
| `recursion` (`fib(35)`, 노드 2^20개 트리) | 1.03 |
| `numeric` (500만 체와 실수 합) | 1.22 |
| `sortedmap` (`BTreeMap`, 50만 번 set) | 1.9 |

다른 프로그램, 재는 방법, 버린 시도: [`tests/perf/README.md`](tests/perf/README.md) (영어).

## 더 보기

- [문서 색인](docs/README.md): 규칙, 오류 코드, TS 문법 표, TS 내장 함수, API 레퍼런스, 설계 (대부분 영어).
- [`llms.txt`](llms.txt): AI 에이전트용 짧은 요약. [`AGENTS.md`](AGENTS.md): 기여자(사람이든 AI든)의 작업 규칙.
- [`examples/`](examples/): 작은 프로그램 여섯 개(decimal 청구서 합계, 단어 세기, 이벤트 상태 기계, 설정 검사, CSV·파일 도구).
- [AI 작성 시험](benchmarks/ai-authoring/README.md): 같은 7과제를 AI 에이전트가 marmot과 TypeScript로 푼 결과.

## 라이선스

MIT ([LICENSE](LICENSE))
