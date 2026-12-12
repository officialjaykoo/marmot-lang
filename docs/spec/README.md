# MarmotLang 명세 문서 (Markdown 단일 원천)

이 폴더의 Markdown 파일이 MarmotLang의 **유일한 기준 명세**다. 어떤 AI 코딩 도구나 편집기로도 읽을 수 있으며, 고칠 때는 여기서 고친다.

| # | 파일 | 내용 |
|---|------|------|
| 00 | [00-project-design.md](00-project-design.md) | 프로젝트 방향·구조 설계서 v0.4 (범용의 범위와 한계 포함) |
| 01 | [01-mmx-ir-schema-and-samples.md](01-mmx-ir-schema-and-samples.md) | MMX-IR 스키마 명세: 문서 종류 5개, 연산자 18개, 참조 샘플 |
| 02 | [02-cli-verifier-transpiler-design.md](02-cli-verifier-transpiler-design.md) | `mmx` CLI·정적 검증기·트랜스파일러 구현 설계 |
| 03 | [03-benchmark-protocol.md](03-benchmark-protocol.md) | 4자 비교 벤치마크(Go/Pivot) 프로토콜 — 백엔드 시나리오 1~5, 범용 시나리오 6 |
| 04 | [04-dev-execution-guide-and-checklist.md](04-dev-execution-guide-and-checklist.md) | 에이전트 실행 지침, 마일스톤 M0~M11 기록, 작업 지시 프롬프트 |
| 05 | [05-general-purpose-extension.md](05-general-purpose-extension.md) | 범용 언어 확장(M11) 상세 명세 |
| 06 | [06-self-hosting.md](06-self-hosting.md) | 셀프 호스팅 계획 (결정 D1~D7 확정, 구현 전): 부족한 기능, 부트스트랩 단계 S0~S5, 명세 수정 목록과 반영 상태 |
| 07 | (예약, 없음) | VM 설계 문서로 예약됐던 번호. 08 문서를 채택하면 쓰지 않는다 (08 문서 Q14) |
| 08 | [08-redesign.md](08-redesign.md) | **새 설계 계획 (초안, 코드 변경 전):** TS 문법 부분집합 + 실행 전 검증, Rust 컴파일러(oxc → MMX-IR → 검증 → TS/Cranelift), Perceus 메모리, 단계별 중단 기준, 미해결 질문. 결정 전까지 00~06이 유효 |

## 저장소의 다른 문서

| 문서 | 역할 |
|------|------|
| [`AGENTS.md`](../../AGENTS.md) | 모든 AI 에이전트·사람이 따르는 하드 제약과 작업 루프 (`CLAUDE.md`·`GEMINI.md`는 이 파일을 가져오기만 함) |
| [`README.md`](../../README.md) | 프로젝트 소개·빠른 시작 (영문) |
| [`docs/cli-reference.md`](../cli-reference.md) | `mmx` 명령·옵션·종료 코드·진단 코드 레퍼런스 (영문) |
| [`docs/mmx-ir-reference.md`](../mmx-ir-reference.md) | MMX-IR 문서 종류·타입·연산자·표현식 레퍼런스 (영문) |
| [`benchmarks/results/final_benchmark_report.md`](../../benchmarks/results/final_benchmark_report.md) | 백엔드 시나리오 1~5 4자 비교 결과 (스크립트 `benchmarks/score.ts`가 생성) |
| [`benchmarks/results/general_benchmark_report.md`](../../benchmarks/results/general_benchmark_report.md) | 범용 시나리오 6 기준선 결과 (스크립트 `benchmarks/score-general.ts`가 생성) |

## 변환·개정 기록

- 2026-12-11: 원본 Word(`.docx`) 설계 문서 5개를 Markdown으로 옮기고, 같은 날 **범용 언어(v0.4) 기준으로 개정**했다. 원본 `.docx`는 내용이 모두 이 폴더에 옮겨진 것을 확인한 뒤 삭제했다.
- 01·02·04 문서에 있던 특정 AI 도구 이름은 도구 중립 표현으로 바꿨다. 00 문서의 역사 기록 속 도구 이름은 그대로 둔다.
- 00 문서는 v0.3 → v0.4로 개정하면서 파일 이름에서 버전 표기를 뺐다 (`00-project-design.md`).
- 원본 문서의 빈 표 칸(00 문서 4.2절, 02 문서 3.2절)은 실제 코드 기준으로 채웠다.
- 작업 계획 메모(`PLAN.md`)의 진행 기록은 04 문서 4장과 00 문서 6장에 합치고 삭제했다.
- 2026-12-11: 셀프 호스팅 계획(06 문서)을 추가하고, 같은 날 결정 D1~D7을 확정했다. 결정에 따라 00(1.1절 장기 목표, 2장 원칙 2, 6장 진행 기록, 7장 한계, 8장 비목표), 01(7장 버전 정책), 03(4장 셀프 호스팅 성능 목표), 04(1장 하드 제약, 4장 진행 기록), 05(1.2절 비목표)와 루트 `AGENTS.md`(하드 제약 4)를 고쳤고, 고친 곳마다 06 문서로 연결했다. 아직 없는 기능에 대한 명세 수정은 구현 단계에서 한다 (06 문서 8장 "상태" 열).
- 2026-12-12: AI 작성 벤치마크(첫 시도 통과 marmot 2/7, TS 7/7) 결과를 받아 새 설계 계획(08 문서)을 추가했다. 문서만 추가했고 00~06과 `AGENTS.md`는 아직 고치지 않았다 — 고칠 목록은 08 문서 10장.
- 문서와 코드의 일치(연산자·문서 종류·CLI 명령)는 `tests/agent-env/spec-sync.test.ts`가 검사한다.
