# MarmotLang 명세 문서

이 폴더의 Markdown 파일이 MarmotLang의 명세다. 어떤 AI 코딩 도구나 편집기로도 읽을 수 있으며, 고칠 때는 여기서 고친다.

**기준 문서는 [08. 새 설계 계획](08-redesign.md)이다.** 흐름은 하나: TS 문법(`.marmot.ts`, oxc) → Rust 컴파일러 `marmot`(검증) → 네이티브 실행 파일(Cranelift + 런타임 `crates/marmot-rt`). TS 출력과 옛 TS 구현은 소유자 결정(2026-12-13)으로 지웠다(태그 `legacy-ts`).

| 문서 | 내용 |
|------|------|
| [08-redesign.md](08-redesign.md) | 설계: 정의, 문법, 컴파일러 구조, 메모리, 단계와 중단 기준, 결정 Q1~Q18, 소유자 결정, 구현 기록 |
| [../marmot-rules.md](../marmot-rules.md) | 언어 규칙 한 장 요약 (검증기 오류 코드 표와 같음 — `crates/marmot/tests/rules_sync.rs`가 확인) |
| [../reference/README.md](../reference/README.md) | API 레퍼런스 (`marmot doc`이 컴파일러 정의에서 생성, 시험이 최신인지 확인) |
| [../builtins.md](../builtins.md) | TS 내장 함수 목록과 상태(지원 / 금지+대안 / 제외) |
| [../HANDOFF.md](../HANDOFF.md) | 다음 작업 세션이 처음 읽을 문서 |
| [`../../AGENTS.md`](../../AGENTS.md) | 모든 AI 에이전트·사람이 따르는 하드 제약과 작업 순서 |

## 기록 보관 (`docs/archive/`)

00~06(v0.4: JSON IR + TS 트랜스파일러 설계), 옛 CLI·MMX-IR 레퍼런스, HTTP 서버 예제 `t7_notes_api.mmx.ts`는 [`../archive/`](../archive/)에 기록으로만 둔다. 07번은 쓰지 않는다(08 Q14).
