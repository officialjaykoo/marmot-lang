# AI 작성 강점 벤치마크 (marmot vs TypeScript)

**질문:** AI가 marmot(MMX-IR)으로 프로그램을 쓰면 TypeScript로 쓸 때보다 오류가 적고 고치기 쉬운가?

같은 모델에게 같은 요구사항을 주고, 한 번은 marmot으로, 한 번은 TypeScript로 쓰게 한 뒤 **같은 판정 테스트**로 채점한다. 결과는 `benchmarks/results/ai_authoring_report.md`.

## 1. 과제 (7개)

요구사항 원문은 `tasks/<과제>/task.md`(영어, 두 언어 공통). 판정 테스트는 `tasks/<과제>/cases.ts`.

| # | 과제 | 종류 | 핵심 |
|---|------|------|------|
| t1 | `invoice_total` | 함수 | 소수(decimal) 합계·할인 쿠폰, 오류 코드 4종 |
| t2 | `top_words` | 함수 | 텍스트 → 단어 빈도, 정렬(빈도 내림·단어 오름), 상위 N |
| t3 | `apply_events` | 함수 | 주문 상태 기계, 이벤트 목록 접기, 잘못된 전이 |
| t4 | `check_config` | 함수 | 검증 전 JSON 문자열 검사, 오류 목록(경로·코드) |
| t5 | `csv_summary` | CLI + 파일 | CSV 읽기 → 분류별 개수·합계 JSON 파일, 종료 코드 1·2 |
| t6 | `docs_index` | CLI + 파일 | 폴더의 `.md` 파일 제목 모아 `INDEX.md` 쓰기 |
| t7 | `notes_api` | HTTP API + DB | 메모 만들기·읽기·목록·수정(버전 충돌 409) |

## 2. 진입점 약속 (두 언어 공통 기준)

판정 테스트는 언어를 모른다. 각 언어의 **어댑터**(`harness/adapter-*.ts`)가 제출물을 아래 모양(`harness/types.ts`의 `TaskInstance`)으로 바꾼다.

| 종류 | marmot | TypeScript (`index.ts`) |
|------|--------|-------------------------|
| 함수 | `kind: "fn"` 문서, `id` = 함수 이름 | `export async function <이름>(args)` |
| CLI | `kind: "command"` 문서, `id` = 명령 id | `export async function <명령 id>({ args, flags, workspaceDir })` → `{ exitCode, stdout, stderr }` |
| HTTP | `endpoint` + `model`(sqlite) | `export function createApp(db: Database)` (`bun:sqlite`) → `{ fetch(req) }` |

- 도메인 오류: 함수는 `code` 속성이 있는 오류를 던진다(marmot은 선언한 오류가 그렇게 된다). CLI는 종료 코드 1(입력·도메인 오류) 또는 2(인자 오류 `INVALID_ARGUMENTS`), 표준출력 비움, 표준에러에 `{"error":{"code","message"}}` 한 줄. HTTP는 `{"error":{"code","message"}}`, 본문 검증 실패는 400 `VALIDATION_ERROR`.
- 파일: CLI의 파일 경로는 작업 폴더(marmot은 환경변수 `WORKSPACE_DIR`의 `fs` 능력, TS는 `workspaceDir`) 기준. 절대 경로·`..`는 `PATH_OUTSIDE_WORKSPACE`(종료 코드 1).
- 테스트는 오류 **코드**만 비교하고 문구는 비교하지 않는다. 소수는 숫자 값으로 비교한다(`"5.50"`과 `"5.5"`는 같음).

## 3. 절차 (한 과제 × 한 언어 = 한 시행)

1. **작성:** 보조 에이전트(Agent 도구, 모델 `sonnet`) 하나에 `prompts/author.md` 틀(v2)로 지시. v1은 "두 파일만 읽어라"라고 해서 안내서가 가리키는 문서·예제를 건너뛰는 에이전트가 많았다 — 그 결과는 예비 측정으로 `runs-pilot/`·`results-pilot.jsonl`에 따로 둔다. 주는 것: 요구사항(`task.md`), 해당 언어 안내서(`context/<언어>/GUIDE.md`), 같은 예제 과제의 그 언어 풀이(`context/<언어>/example/`). 정답 코드·판정 테스트·다른 언어 자료는 주지 않는다. **에이전트는 명령을 실행하지 않는다**(검사기·tsc·테스트 금지) — 실행 전 오류와 실행 후 오류를 하네스가 따로 세기 위해서다.
2. **채점:** `bun run benchmarks/ai-authoring/harness/run-attempt.ts <언어> <과제> <회차>`
   - 제출물을 `runs/<언어>/<과제>/attempt-<회차>/`에 복사해 남긴다.
   - **실행 전 검사:** marmot = `mmx verify` + `mmx build`(생성 코드의 tsc·Biome 포함), TS = 엄격 `tsc --noEmit` + 금지 패턴(`any`, `as unknown as`, `@ts-ignore`, `@ts-expect-error`).
   - 실행 전 검사를 통과하면 **판정 테스트** 실행.
   - 결과를 `results.jsonl`에 한 줄 추가하고, 피드백 글을 출력한다.
3. **수정:** 실패하면 같은 에이전트에게(SendMessage, 맥락 유지) `prompts/repair.md` 틀로 피드백을 준다. 피드백 규칙은 두 언어 같다: 실행 전 검사가 실패했으면 그 오류만(최대 40줄), 통과했으면 실패한 테스트 이름과 메시지만. 수정은 **최대 3번**(시도 최대 4번).

## 4. 측정

| 지표 | 정의 |
|------|------|
| 첫 시도 통과 | 1회차가 실행 전 검사 + 판정 테스트 전부 통과 |
| 수정 횟수 | 통과까지 걸린 수정 횟수(0~3), 4회차에도 실패면 "실패" |
| 실행 전 잡힌 오류 | 모든 회차의 실행 전 검사 오류 수 합 (marmot 검사기 ERROR + 생성 코드 tsc·Biome / TS tsc + 금지 패턴) |
| 실행해서야 드러난 오류 | 실행 전 검사를 통과한 회차들의 실패한 판정 테스트 수 합 |
| 소스 토큰 | 최종 제출물 글자 수 ÷ 4 (기존 벤치마크와 같은 추정). marmot은 IR 안의 `tests[]`를 뺀 값도 함께 |

## 5. 공정성 규칙

- 같은 모델(`sonnet`), 같은 지시 틀, 같은 요구사항 원문, 같은 수정 규칙·횟수.
- 자료 구성도 같다: 안내서 1개 + 같은 예제 과제(`context/*/example/`)의 그 언어 풀이 1개. 안내서 길이는 같을 수 없다(marmot은 모델이 처음 보는 언어라 문서가 더 필요) — 두 자료의 토큰 수를 보고서에 적는다.
- marmot 제출물은 `custom/`(TypeScript 탈출구)을 쓰지 않는다. 모든 논리를 IR로 쓴다.
- TS는 저장소에 있는 라이브러리(`zod`, `hono`, `decimal.js`, `drizzle-orm`, `bun:sqlite`, `node:*`)만 쓴다.
- 참고 풀이(`reference/`)는 테스트가 맞는지 확인하는 용도이며, 두 언어 모두 판정 테스트를 100% 통과해야 한다. 작성 에이전트에게는 보여주지 않는다.

## 6. 다시 돌리기

```bash
# 한 시행 채점 (에이전트가 runs/<언어>/<과제>/work/ 에 쓴 뒤)
bun run benchmarks/ai-authoring/harness/run-attempt.ts marmot t1_invoice_total 1
# 참고 풀이 확인 (두 언어 × 7과제가 모두 통과해야 함)
bun run benchmarks/ai-authoring/harness/check-references.ts
# 결과 표 다시 만들기 (results.jsonl → benchmarks/results/ai_authoring_report.md 의 표 부분)
bun run benchmarks/ai-authoring/harness/score.ts
# 예비 측정 표 보기 (보고서는 건드리지 않음)
bun run benchmarks/ai-authoring/harness/score.ts results-pilot.jsonl
# 언어별 안내 자료 토큰 수
bun run benchmarks/ai-authoring/harness/context-tokens.ts
```

새로 시행하려면 `results.jsonl`과 `runs/`를 비우고 3장 절차를 과제 × 언어마다 반복한다.
