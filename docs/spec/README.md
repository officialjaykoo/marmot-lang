# MarmotLang 명세 문서 (Markdown 단일 원천)

이 폴더의 Markdown 파일이 MarmotLang의 명세다. 어떤 AI 코딩 도구나 편집기로도 읽을 수 있으며, 고칠 때는 여기서 고친다.

**기준 문서는 [08. 새 설계 계획](08-redesign.md)이다 (2026-12-12 확정, 구현 전).** 00~06은 이전 설계(v0.4: JSON IR + TS 트랜스파일러) 기록이며, 각 문서 맨 위에 대체 여부와 아직 유효한 부분을 표시했다. 08과 다르면 08이 우선한다.

## 기준 설계

| # | 파일 | 내용 |
|---|------|------|
| 08 | [08-redesign.md](08-redesign.md) | **새 설계 (확정):** TS 문법 부분집합 + 실행 전 검증, Rust 컴파일러(oxc → MMX-IR → 검증 → TS 오라클 / Cranelift), Perceus 메모리, 단계별 성공·중단 기준, 결정 Q1~Q18, 이전 문서 반영 내역(10장) |

## 이전 설계 기록 (v0.4)

| # | 파일 | 내용 | 상태 |
|---|------|------|------|
| 00 | [00-project-design.md](00-project-design.md) | 프로젝트 방향·구조 설계서 v0.4 | 대체됨 (원칙 3·5, `decimal` 규칙, 벤치마크 방법은 유효) |
| 01 | [01-mmx-ir-schema-and-samples.md](01-mmx-ir-schema-and-samples.md) | JSON IR(`.mmx.json`) 스키마 명세 | 대체됨 (기존 구현·픽스처 참고용) |
| 02 | [02-cli-verifier-transpiler-design.md](02-cli-verifier-transpiler-design.md) | TS로 만든 `mmx` CLI·검증기·트랜스파일러 구현 설계 | 대체됨 (진단 형식·결정론 규칙·종료 코드는 출발점으로 유효) |
| 03 | [03-benchmark-protocol.md](03-benchmark-protocol.md) | 4자 비교 벤치마크(Go/Pivot) 프로토콜 | 일부 대체 (측정 방법 유효, 판정은 08 8장) |
| 04 | [04-dev-execution-guide-and-checklist.md](04-dev-execution-guide-and-checklist.md) | 예전 에이전트 실행 지침, 마일스톤 M0~M16·S0~S1 기록 | 대체됨 (규칙은 `AGENTS.md`, 진행 기록으로 보존) |
| 05 | [05-general-purpose-extension.md](05-general-purpose-extension.md) | 범용 언어 확장(M11) 상세 명세 | 대체됨 |
| 06 | [06-self-hosting.md](06-self-hosting.md) | 셀프 호스팅 계획 S0~S5 | **보류** (08 Q13) |

07번 문서는 없다: VM 설계 문서로 예약했던 번호인데, 3단계 Cranelift 네이티브 출력이 그 자리를 대신해 쓰지 않기로 했다 (08 Q14).

## 저장소의 다른 문서

| 문서 | 역할 |
|------|------|
| [`AGENTS.md`](../../AGENTS.md) | 모든 AI 에이전트·사람이 따르는 하드 제약과 작업 순서 (`CLAUDE.md`는 이 파일을 가리키는 한 줄 포인터) |
| [`README.md`](../../README.md) | 프로젝트 소개와 현재 상태 |
| [`benchmarks/results/ai_authoring_report.md`](../../benchmarks/results/ai_authoring_report.md) | AI 작성 벤치마크(marmot vs TS) 결과 — 재설계의 근거 |
| [`benchmarks/ai-authoring/README.md`](../../benchmarks/ai-authoring/README.md) | 위 벤치마크의 설계·재실행 방법 (08 1단계에서 다시 씀) |
| [`docs/cli-reference.md`](../cli-reference.md) | 이전 설계 참고용: 기존 `mmx` 명령·종료 코드·진단 코드 (영문) |
| [`docs/mmx-ir-reference.md`](../mmx-ir-reference.md) | 이전 설계 참고용: JSON IR 문서 종류·타입·연산자 (영문) |
| [`benchmarks/results/final_benchmark_report.md`](../../benchmarks/results/final_benchmark_report.md) | 이전 설계: 백엔드 시나리오 1~5 4자 비교 결과 (`benchmarks/score.ts`가 생성) |
| [`benchmarks/results/general_benchmark_report.md`](../../benchmarks/results/general_benchmark_report.md) | 이전 설계: 범용 시나리오 6 기준선 결과 (`benchmarks/score-general.ts`가 생성) |

## 변환·개정 기록

- 2026-12-11: 원본 Word(`.docx`) 설계 문서 5개를 Markdown으로 옮기고, 같은 날 **범용 언어(v0.4) 기준으로 개정**했다. 원본 `.docx`는 내용이 모두 이 폴더에 옮겨진 것을 확인한 뒤 삭제했다.
- 01·02·04 문서에 있던 특정 AI 도구 이름은 도구 중립 표현으로 바꿨다. 00 문서의 역사 기록 속 도구 이름은 그대로 둔다.
- 00 문서는 v0.3 → v0.4로 개정하면서 파일 이름에서 버전 표기를 뺐다 (`00-project-design.md`).
- 원본 문서의 빈 표 칸(00 문서 4.2절, 02 문서 3.2절)은 실제 코드 기준으로 채웠다.
- 작업 계획 메모(`PLAN.md`)의 진행 기록은 04 문서 4장과 00 문서 6장에 합치고 삭제했다.
- 2026-12-11: 셀프 호스팅 계획(06 문서)을 추가하고, 같은 날 결정 D1~D7을 확정했다. 결정에 따라 00(1.1절 장기 목표, 2장 원칙 2, 6장 진행 기록, 7장 한계, 8장 비목표), 01(7장 버전 정책), 03(4장 셀프 호스팅 성능 목표), 04(1장 하드 제약, 4장 진행 기록), 05(1.2절 비목표)와 루트 `AGENTS.md`(하드 제약 4)를 고쳤고, 고친 곳마다 06 문서로 연결했다.
- 2026-12-12: AI 작성 벤치마크(첫 시도 통과 marmot 2/7, TS 7/7) 결과를 받아 새 설계 계획(08 문서)을 추가했다.
- 2026-12-12: 08 문서의 Q1~Q18을 모두 확정했다. `AGENTS.md` 하드 제약을 새 방향으로 다시 쓰고, `README.md`를 새 정의로 바꾸고, 00~06과 `docs/*-reference.md` 맨 위에 대체·보류 표시를 달았다. `GEMINI.md`는 내용 없는 가져오기 파일이라 삭제했다. 자세한 내역은 08 문서 10장.
- 이전 구현의 문서·코드 일치(연산자·문서 종류·CLI 명령)는 `tests/agent-env/spec-sync.test.ts`가 검사한다.
