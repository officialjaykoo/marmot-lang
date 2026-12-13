# MarmotLang (`mmx`)

> **AI가 짠 코드를 실행 전에 보장하는 언어: TS처럼 쉽게 쓰고, Rust만큼 믿을 수 있고, Go 정도로 빠르다.**
>
> *A language that verifies AI-written code before it runs: written like TypeScript, as dependable as Rust, about as fast as Go.*

```
TS 문법 (.mmx.ts) ──► Rust 컴파일러 mmx (oxc 파서 → MMX-IR → 검증) ──► 네이티브 실행 파일 (Cranelift + 런타임)
```

## 현재 상태 (2026-12-13)

- 1단계 진행 중. `mmx check`·`ir`·`build`·`run`·`test`가 여러 파일(import), 사용자 제네릭, 표준 라이브러리, 정규식, 능력 `Fs`·`Rand`·`Clock`·`Net`·`Db`를 다룬다. `examples/`의 과제 6개가 판정 호출 golden을 모두 통과한다.
- **소유자 결정 2026-12-13:** TS 출력(TS 뒷단)·Bun·옛 TS 구현을 지웠다(태그 `legacy-ts`). `int`는 진짜 64비트, 문자열 `.length`는 TS와 같은 UTF-16 길이. HTTP 서버 진입점 `handle`·`http.match`는 네이티브 HTTP 서버가 생길 때까지 없다(`MMX-E216`).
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

- **문법:** TS 부분집합(`.mmx.ts`). `any`·`null`·`throw`·클래스·상속이 없다. TS처럼 보이는데 다르게 동작하는 것은 없다(같은 이름이면 같은 동작, 다르면 다른 이름).
- **검증 (`mmx check`):** 타입, `Option`·`Result` 처리, 빠짐없는 `switch`, 불변, 부작용(능력 매개변수), 종료. 오류마다 "TS에선 이렇게 하지만 여기선 이렇게"와 고친 코드를 보여 준다.
- **출력:** Cranelift 목적 파일을 C 링커로 런타임 정적 라이브러리(`crates/mmx-rt`, Rust 표준 라이브러리 위의 얇은 층)와 묶은 실행 파일 하나.
- **메모리:** Perceus 참조 카운트. 기본 불변이라 순환이 없고, 혼자 쓰는 값은 제자리에서 고친다.
- **원칙:** 오프라인 도구(LLM API·MCP 없음), 결정론적 출력, `decimal`은 부동소수점으로 바꾸지 않음, MIT 라이선스.

## 쓰기

```bash
cargo build                                    # target/debug/mmx 와 런타임 libmmx_rt.a
target/debug/mmx check examples/t2_top_words.mmx.ts
target/debug/mmx run examples/t2_top_words.mmx.ts top_words '{"text":"aa bb aa","limit":2}'
target/debug/mmx run examples/t5_csv_summary.mmx.ts sales.csv
target/debug/mmx test tests/test-command
```

네이티브 링크에는 C 링커(gcc·clang)가 필요하다(`MMX_LINKER`로 바꿀 수 있음).

## 검증 (완료 판정 명령)

```bash
cargo fmt --check && cargo clippy --all-targets -q -- -D warnings && cargo build -q && cargo test -q
```

## 문서

- [08 설계 (기준)](docs/spec/08-redesign.md) · [규칙 한 장 요약](docs/marmot-rules.md) · [TS 내장 함수 표](docs/builtins.md)
- [작업 규칙 `AGENTS.md`](AGENTS.md) — 모든 AI 도구와 사람이 따르는 하드 제약과 작업 순서 (`CLAUDE.md`는 이 파일을 가리키기만 함)
- [AI 작성 벤치마크 보고서](benchmarks/results/ai_authoring_report.md) — 재설계의 근거 (하네스는 TS 출력 시절 것이라 지금은 돌지 않음)
- 옛 설계 기록: [`docs/archive/`](docs/archive/)

## 라이선스

MIT ([LICENSE](LICENSE))
