# MarmotLang (`mmx`)

> **AI가 짠 코드를 실행 전에 보장하는 언어: TS처럼 쉽게 쓰고, Rust만큼 믿을 수 있고, Go 정도로 빠르다.**
>
> *A language that verifies AI-written code before it runs: written like TypeScript, as dependable as Rust, about as fast as Go.*

## 현재 상태 (2026-12-13)

- **새 설계로 1단계 진행 중.** Rust 컴파일러 `mmx`(`check`·`build`·`run`, TS 뒷단)가 돌아가고 `examples/`의 과제 7개가 판정 테스트를 통과한다. 기준 문서는 [`docs/spec/08-redesign.md`](docs/spec/08-redesign.md)이다.
- 다음 작업은 08 문서 8장의 **1단계**: 한 장짜리 언어 규칙 요약, 최소 Rust 컴파일러(`mmx check` + TS 출력), AI 작성 벤치마크 7개 재실행.
- 저장소의 TypeScript 코드(`src/`, `tests/`, `fixtures/`)는 **이전 설계(v0.4, JSON IR) 구현**이다. 참고·비교용으로만 두며 새 기능은 넣지 않는다. 1단계가 끝나면 태그를 붙이고 지운다.

## 왜 다시 설계했나

이전 설계는 프로그램을 JSON 문서(`.mmx.json`)로 쓰게 했다. 같은 AI 모델로 7개 과제를 marmot과 TypeScript로 각각 쓰게 해 본 결과([보고서](benchmarks/results/ai_authoring_report.md)):

| | marmot (JSON IR) | TypeScript |
|---|---|---|
| 첫 시도 통과 | 2/7 | 7/7 |
| 소스 분량 | 1.57배 | 1 |

실패 원인은 대부분 낯선 문법, 문서에 없는 규칙, 생성된 TS를 가리키는 오류였다. 그래서 **문법은 TypeScript의 부분집합을 그대로 빌리고, 차별점은 실행 전 검증에 둔다.**

## 새 설계 한눈에

```ts
type NoteError = "NOT_FOUND" | "VERSION_CONFLICT";

// 받은 능력(db)이 곧 부작용 목록: 이 함수는 DB 읽기만 할 수 있다
export function getNote(db: DbRead, id: string): Result<Note, NoteError> {
  const found = db.get(notes, id);          // Option<Note> — null이 없다
  switch (found.kind) {                      // 갈래를 빠뜨리면 실행 전 오류
    case "some": return ok(found.value);
    case "none": return err("NOT_FOUND");
  }
}
```

- **문법:** TS 부분집합(`.mmx.ts`). `any`·`null`·`throw`·클래스·상속이 없다. TS처럼 보이는데 다르게 동작하는 것은 없다.
- **검증 (`mmx check`, 몇 초 안에):** 타입, `Option`·`Result` 처리, 빠짐없는 `switch`, 불변, 부작용(능력 매개변수), 종료. 오류마다 "TS에선 이렇게 하지만 여기선 이렇게"와 고친 코드를 보여 준다.
- **컴파일러:** Rust. oxc 파서 → MMX-IR(내부 표현) → 검증 → TS 출력(정답 비교용) → 최종 Cranelift 네이티브 실행 파일.
- **메모리:** Perceus 참조 카운트. 기본 불변이라 순환이 없고, 혼자 쓰는 값은 제자리에서 고친다.
- **원칙:** 오프라인 도구(LLM API·MCP 없음), 결정론적 출력, `decimal`은 부동소수점으로 바꾸지 않음, MIT 라이선스.

## 문서

- [08 새 설계 계획 (기준)](docs/spec/08-redesign.md) — 정의, 문법, 컴파일러 구조, 메모리, 단계와 중단 기준, 결정 Q1~Q18
- [작업 규칙 `AGENTS.md`](AGENTS.md) — 모든 AI 도구와 사람이 따르는 하드 제약과 작업 순서 (`CLAUDE.md`는 이 파일을 가리키기만 함)
- [명세 목차 `docs/spec/`](docs/spec/README.md) — 00~06은 이전 설계 기록, 06은 보류
- [AI 작성 벤치마크 보고서](benchmarks/results/ai_authoring_report.md) — 이번 재설계의 근거
- 이전 설계 참고용: [CLI 레퍼런스](docs/cli-reference.md), [MMX-IR v0.1 레퍼런스](docs/mmx-ir-reference.md), [4자 비교 벤치마크](benchmarks/results/final_benchmark_report.md), [범용 벤치마크](benchmarks/results/general_benchmark_report.md)

## 이전 구현 실행 (참고용)

```bash
bun install
bun run check   # bunx tsc --noEmit && bunx biome check . && bun test
```

## 라이선스

MIT ([LICENSE](LICENSE))
