# [MarmotLang] 05. 범용 언어 확장 상세 개발 명세서 (v0.4)

> **⚠ 08 문서로 대체됨 (2026-12-12) — 이전 설계 기록.** 이 문서는 v0.4 범용 확장(M11: `fn`·`command`·`fs`·표준 라이브러리)의 JSON IR 명세다. 1.2절 비목표 중 "LLVM·VM 금지", "중첩 `Branch`/`Loop` 금지", "`custom/` 순수성 분석기 금지"는 [08 문서](08-redesign.md)와 `AGENTS.md` 하드 제약 4로 대체됐다(VM 금지는 유지, 네이티브 출력은 Cranelift, 중첩 블록 허용, `custom/` 없음). 3장 표준 함수 목록은 새 `std`를 만들 때 참고 자료로만 쓴다.

> **상위 기준 문서**: [00. 설계서 v0.4](00-project-design.md) — 범용의 범위와 한계는 00 문서 7장 참조  
> **상태**: M11로 구현 완료 (2026-12-11), 참조 픽스처 `fixtures/scenario11_general_purpose`  
> **버전 기준**: `MMX-IR schema_version: "0.1"` 하위 호환 확장 (M11 / General-Purpose Extension)  
> **준수 원칙**: [AGENTS.md](../../AGENTS.md) 8대 하드 제약 (Zero-API / Zero-MCP, Bun + Hono + Drizzle ORM + Zod + Biome 고정 스택, 엄격한 TypeScript 타입 안전성, 중첩 `Branch`/`Loop` 제어문 노드 금지, `custom/` AST 순수성 분석기 금지 및 Biome 격리 유지, 결정론적 코드 생성, 부동소수점 금융 연산 금지)

---

## 1. 배경 및 확장 목표

### 1.1 기존 범위와 한계
기존 `MarmotLang (mmx)`는 백엔드 HTTP REST API(`kind: "endpoint"`)와 CSV/DB 커서 배치 파이프라인(`kind: "job"`)을 선언적으로 기술하고 검증·트랜스파일하는 데 특화되어 있었다. 그러나 일반 소프트웨어 개발 도구(CLI 유틸리티, 코드/문서 생성기, 재사용 가능한 라이브러리 모듈, 로컬 파일 파이프라인, 단독 실행 바이너리)를 MarmotLang 자체로 구축하려면 다음 구조적 공백이 존재했다.

1. **재사용 가능한 함수/서비스 모듈 부재**: 여러 엔드포인트·잡·CLI에서 공유하는 검증/변환/영속화 파이프라인을 IR 수준에서 추출할 수 없고 `custom/`으로 우회하거나 IR을 복제해야 했음.
2. **CLI 프로그램 엔트리포인트 부재**: HTTP 서버(`server.ts`)와 배치 잡(`job`) 외에 인자·플래그·종료 코드(`exit_code`)·표준출력을 갖는 범용 명령줄 애플리케이션(`command`) 정의 및 실행/컴파일 경로가 없었음.
3. **선언적 중간 바인딩·컬렉션 변환 및 삭제 연산 부재**: 중간 계산 값을 명명하는 SSA 바인딩(`let`), 중첩 루프 없이 배열을 변환/집계하는 연산(`map`, `reduce`), SQL 완전 CRUD 중 삭제 연산(`db_delete`)이 누락되어 있었음.
4. **샌드박스 파일시스템 Capability 부재**: `custom/*.ts`의 순수성(Biome `noRestrictedImports`로 `node:fs` 차단)을 훼손하지 않으면서 컴파일러/CLI/생성기 파이프라인이 입력 파일을 읽고 결정적 산출물을 기록할 수 있는 capability 기반 파일 I/O가 없었음.
5. **범용 표준 라이브러리 및 라이브러리 내보내기 부재**: 문자열·배열·JSON·안전 정수 연산 표준 라이브러리(`str.*`, `arr.*`, `json.*`, `math.*`)와 외부 TS/Bun 패키지에서 직접 임포트 가능한 `generated/index.ts`, 단독 네이티브 바이너리 빌드(`mmx compile`)가 없었음.

### 1.2 핵심 비목표 (Strict Non-Goals — `AGENTS.md` 준수)
- **LLVM / MLIR / 커스텀 바이트코드 VM 구축 금지**: 출력 타깃은 결정적 TypeScript + `bun build --compile` 네이티브 실행 파일로 고정한다.
- **중첩 `Branch` / `Loop` AST 노드 추가 금지**: 모든 스텝은 단일 레벨 평탄 SSA 스텝 목록이며, 조건 실행은 리프 `when`, 반복/집계는 유한 선언적 `map`/`reduce` 리프 연산으로 표현한다. 반복 본문을 별도 `fn` 문서로 **참조**하는 `map`/`reduce`(M12에서 도입)는 중첩 노드가 아니므로 이 금지에 걸리지 않는다 ([06 문서](06-self-hosting.md) 결정 D2, 2026-12-11).
- **셀프 호스팅 중에도 유지:** 이 절의 비목표는 셀프 호스팅 계획([06 문서](06-self-hosting.md))에서도 그대로 유지된다. 출력 대상은 TypeScript + Bun이다.
- **TypeScript 호스트 코드 정적 데이터플로우 순수성 분석기 금지**: `custom/*.ts` 격리는 기존과 동일하게 컨텍스트 핸들 미주입 + `biome.json` 린트 규칙 + `scanCustomGuardrails`로 유지한다.
- **분산 SAGA 보상 트랜잭션 금지**: 트랜잭션은 단일 데이터베이스 ACID `transaction` 블록으로만 한정한다.

---

## 2. MMX-IR v0.1 하위 호환 스키마 확장 설계

### 2.1 신규 문서 종류 (`kind`)

#### A. 재사용 함수 모듈 — `kind: "fn"` (`ir/fns/*.mmx.json`)
HTTP 상태 코드나 라우트에 종속되지 않고 여러 `endpoint`, `command`, `job`, 다른 `fn`에서 호출 가능한 강타입 파이프라인 단위.

```json
{
  "schema_version": "0.1",
  "kind": "fn",
  "id": "validate_and_hash_spec",
  "uses": ["ir/models/workspace.mmx.json"],
  "description": "Validate semantic version and summarize tags deterministically",
  "input": {
    "name": { "type": "string", "min": 1, "max": 64 },
    "version": { "type": "string", "min": 5, "max": 32 },
    "tags": { "type": "array", "items": { "type": "string", "min": 1 } }
  },
  "output": {
    "type": "json",
    "schema": {
      "slug": { "type": "string" },
      "version": { "type": "string" },
      "tag_count": { "type": "int" },
      "digest": { "type": "string" }
    }
  },
  "steps": [ ... ],
  "tests": [
    {
      "id": "normalizes_and_hashes",
      "args": { "name": "Hello Marmot", "version": "1.2.0", "tags": ["cli", "ir", "cli"] },
      "expect": { "returns_match": { "slug": "hello-marmot", "tag_count": 2 } }
    }
  ]
}
```

- **검증 규칙**:
  - 마지막 스텝은 반드시 `return`이어야 하며(`MMX-E015`), `value` 또는 `body` 중 하나를 지정해야 한다(HTTP `status` 불필요).
  - `fn -> fn` 간 순환 호출 그래프는 정적 검증기에서 `MMX-E013`으로 탐지·차단한다.

#### B. 범용 CLI 엔트리포인트 — `kind: "command"` (`ir/commands/*.mmx.json`)
인자(`args`), 플래그(`flags`), 종료 코드(`exit_code`), 표준출력(`raw_body` 또는 `body`/`value` JSON)을 선언하는 CLI 명령 문서.

```json
{
  "schema_version": "0.1",
  "kind": "command",
  "id": "gen_artifact",
  "uses": ["ir/models/workspace.mmx.json", "ir/fns/validate_and_hash_spec.mmx.json"],
  "cli": {
    "name": "gen-artifact",
    "description": "Read a JSON spec from workspace, build markdown artifact, and record build metadata"
  },
  "input": {
    "args": {
      "spec_path": { "type": "string", "min": 1 }
    },
    "flags": {
      "out_dir": { "type": "string", "min": 1, "nullable": true }
    }
  },
  "output": {
    "type": "json",
    "schema": {
      "output_path": { "type": "string" },
      "digest": { "type": "string" }
    }
  },
  "steps": [ ... ],
  "tests": [
    {
      "id": "builds_markdown_artifact",
      "args": { "spec_path": "input/spec.json" },
      "flags": { "out_dir": "dist" },
      "expect": { "exit_code": 0, "stdout_contains": "dist/" }
    },
    {
      "id": "missing_spec_fails",
      "args": { "spec_path": "input/missing.json" },
      "expect": { "exit_code": 1, "error_code": "SPEC_NOT_FOUND" }
    }
  ]
}
```

- **실패 처리 (v0.4):** command는 예상된 실패에서 멈추지(크래시) 않는다. 모델에 선언된 도메인 에러(`guard`, `not_found_error`, 호출한 `fn` 안에서 난 에러 포함), 잘못된 입력 데이터(깨진 JSON, 타입 지정 `let`·`fn` 입력 검증 실패 → `INVALID_INPUT`), 선언된 루트 밖 파일 경로(`PATH_OUTSIDE_WORKSPACE`)는 **종료 코드 1**, 인자·플래그가 잘못되면 **종료 코드 2**(에러 코드 `INVALID_ARGUMENTS`)로 끝난다. 이때 표준출력은 비우고, 표준에러에 JSON 한 줄 `{"error":{"code":"…","message":"…"}}`을 쓴다. 선언되지 않은 예외는 버그이므로 그대로 던진다.

### 2.2 샌드박스 파일시스템 Capability (`type: "fs"`)
- `CapabilitySchema.type`에 `"fs"`를 추가한다.
- `capability.url`은 `{ "$env": "WORKSPACE_DIR" }` 형태로 루트 디렉터리 경로를 선언한다 (평문 하드코딩 경로는 기존 `MMX-E005` 정책으로 차단 가능, `$env` 필수).
- **런타임 경로 탈옥 방지 (`resolveJailedPath`)**:
  - 빈 경로, 선행 `/`, Windows 드라이브 접두사(`C:`), `..` 경로 세그먼트를 거부한다.
  - `path.resolve(rootDir, relPath)`가 `rootDir` 내부(`=== absRoot` 또는 `startsWith(absRoot + sep)`)인지 검증한다.
  - 기존 `custom/*.ts`는 여전히 `node:fs` 임포트가 금지되므로, 파일 시스템 접근은 오직 선언적 IR capability를 통해서만 가능하다.

### 2.3 신규 평탄 리프 연산 (`LeafStepSchema`, 8종 추가)

| Op | 필수/주요 필드 | 설명 | 반환 / 바인딩 |
| --- | --- | --- | --- |
| `let` | `id`, `value`, `type?`, `when?` | 불변 SSA 중간값 바인딩 | `steps.<id>` (추론 또는 명시 타입 — 명시 시 Zod 런타임 검증으로 타입 확정, 예: `json.parse` 결과) |
| `map` | `id`, `items`, `item_var?`, `filter?`, `expr`, `returns?`, `when?` | 중첩 루프 없이 배열 필터링 및 원소 사상 (`item`, `index` 스코프) | `Array<T>` (`array`) |
| `reduce` | `id`, `items`, `initial`, `acc_var?`, `item_var?`, `expr`, `returns`, `when?` | 유한 컬렉션 왼쪽 폴드 집계 (`acc`, `item`, `index` 스코프) | `returns` 타입 |
| `call` | `id`, `fn`, `args`, `when?` | `kind: "fn"` 모듈 호출 (인자 키·타입 정적 검증) | callee `fn.output` 타입 |
| `db_delete` | `id`, `capability`, `table`, `where`, `not_found_error?`, `when?` | SQL 조건부 삭제 (0건 삭제 시 선택적 도메인 에러) | `{ deleted_count: int }` |
| `fs_read` | `id`, `capability`, `path`, `encoding?`, `not_found_error?`, `when?` | 루트 감옥 내 파일 읽기 (`utf8` / `base64`) | `{ path, content, size_bytes, sha256 }` |
| `fs_write` | `id`, `capability`, `path`, `content`, `encoding?`, `mkdirs?`, `when?` | 루트 감옥 내 결정적 LF 정규화 파일 쓰기 | `{ path, size_bytes, sha256 }` |
| `fs_list` | `id`, `capability`, `path?`, `suffix?`, `recursive?`, `when?` | 루트 감옥 내 정렬된 POSIX 상대 경로 목록 조회 | `string[]` (`array` of `string`) |

M15에서 리프 연산 `fs_exists`(`id`, `capability`, `path`, `when?` → `boolean`)와 `fs_delete`(`id`, `capability`, `path`, `recursive?`, `not_found_error?`, `when?` → `{ path, deleted }`)를 더했다. 둘 다 `fs` capability가 필요하다(`MMX-E003`). 규칙은 [01 문서](01-mmx-ir-schema-and-samples.md) 3.6절.

M12에서 `map`/`reduce`를 넓혔고 리프 연산 `select`를 더했다. `map`/`reduce`의 본문은 `expr` 대신 `fn`(다른 `fn` 문서의 이름) + `args`로 쓸 수 있다. 본문이 다른 문서를 가리키는 **참조**일 뿐 중첩 노드가 아니며, `fn` 참조 순환은 `MMX-E013`이다. `reduce.stop_when`은 항목 하나를 처리한 뒤 새 누적값으로 검사하는 boolean 식이고, 참이면 남은 항목을 건너뛴다. `select`는 조건식 사슬로 값을 고른다. 규칙은 [01 문서](01-mmx-ir-schema-and-samples.md) 3장(연산 표)·6장(M12 절).

- **`return` 스텝 확장**:
  - `endpoint`: `status` 필수 (기존 `MMX-E001` 유지), `body | raw_body | body_base64`.
  - `fn`: `value` 또는 `body` (`status` 생략 가능).
  - `command`: `value | body | raw_body` + 선택적 `exit_code` (`0..255`, 기본 `0`).

---

## 3. 범용 표준 라이브러리 (`generated/runtime.ts`)

기존 `dec.*`, `bint.*`, `sec.*`, `ver.*`, `time.*` 외에 4개 순수 네임스페이스를 추가하고 정적 의미 검증기(`inferExprType`)와 연동한다.

- **`str.*`**: `trim(s)`, `lower(s)`, `upper(s)`, `split(s, sep)`, `join(arr, sep)`, `replaceAll(s, find, rep)`, `startsWith(s, prefix)`, `endsWith(s, suffix)`, `includes(s, sub)`, `slice(s, start, end?)`, `padStart(s, len, ch)`, `slugify(s)`. M14에서 `len`·`charAt`·`codeAt`·`indexOf`·`lastIndexOf`·`chars`·`repeat`·`isDigit`·`isAlpha`·`isSpace`·`quoteJson`·`normalizeLf`·`utf8Len`을 더했고, `arr`에 `sortBy`·`groupBy`·`indexOf`·`flatMap`·`any`·`all`·`enumerate`·`zip`, 새 네임스페이스 `re`·`map`·`set`을 더했다(쓸 때만 생성). 규칙은 [01 문서](01-mmx-ir-schema-and-samples.md) 3.7절.
- **`arr.*`**: `len(a)`, `first(a)`, `last(a)`, `slice(a, start, end?)`, `unique(a)`, `sortAsc(a)`, `concat(a, b)`, `flatten(a)`, `range(start, end)`, `sumInt(a)`, `includes(a, val)`
- **`json.*`**: `stringify(v, indent?)`, `parse(text)`, `keys(obj)`, `values(obj)`. M13에서 검증 전 JSON을 살펴보는 `tryParse(text)`, `kind(v)`, `get(v, path)`, `has(v, path)`, `flatten(v)`를 더했다(프로젝트가 호출할 때만 `runtime.ts`에 생성). 규칙은 [01 문서](01-mmx-ir-schema-and-samples.md) 3.7절.
- **`path.*`** (M15): `join(...parts)`, `dirname(p)`, `basename(p)`, `relative(from, to)`, `normalize(p)`. 문자열만 다루고 파일 시스템은 건드리지 않으며 구분자는 항상 `/`다(`\`는 `/`로 본다). 쓸 때만 생성한다.
- **`asset.text('<이름>')`** (M15): `assets/` 아래 텍스트 파일을 빌드 때 묶어 문자열로 읽는다. 이름은 문자열 리터럴 하나여야 한다. 규칙은 [01 문서](01-mmx-ir-schema-and-samples.md) 3.7절.
- **`re.*`** (M14): `test`, `matchAll`. **`map.*`** (M14, 사전): `get`, `has`, `set`, `delete`, `fromEntries`, `keys`, `values`, `entries`. **`set.*`** (M14, 집합): `of`, `has`, `add`, `delete`, `union`, `intersect`, `diff`. 모두 쓸 때만 생성하고 정렬은 코드 포인트 순서다. 규칙은 [01 문서](01-mmx-ir-schema-and-samples.md) 3.7절.
- **`math.*`**: `minInt(a, b)`, `maxInt(a, b)`, `clampInt(v, min, max)`, `absInt(v)`, `roundDivInt(num, den)`

---

## 4. 정적 검증기(L3) 확장 규칙

1. **`MMX-E003` 확장**:
   - `call.fn` 대상 `fn` 미존재 또는 미링크 검사 (`type: "fs"` capability 포함).
   - `fs_read`/`fs_write`/`fs_list`가 참조하는 `capability`가 `"fs"` 타입인지 검증 (`sqlite`/`http` capability 오용 차단).
2. **`MMX-E004` 확장**:
   - `call.args`의 필수 파라미터 누락, 선언되지 않은 잉여 인자, 인자 식과 `fn.input` 타입 불일치 탐지.
   - `let` 명시 `type`과 `value` 식 타입 호환성 검사.
   - `map` / `reduce` 내부 식(`filter`, `expr`)에서 바인딩된 루프 변수(`item_var`, `acc_var`, `index`)를 제외한 미정의 식별자 탐지 및 반환 타입 추론 (`steps.<id>` 필드 체이닝 지원).
3. **`MMX-E013` 확장**:
   - `uses` 파일 의존성 순환뿐 아니라 `fn -> fn` 간 `call` 호출 그래프의 순환 참조(직접·상호 재귀)까지 탐지해 컴파일 타임에 차단.
4. **`MMX-E015` 확장**:
   - `endpoint`, `fn`, `command` 모두 마지막 최상위 스텝이 `return`인지 검증 (컨텍스트별 필수 필드 검증 포함).

---

## 5. 트랜스파일러 출력 구조 & CLI 확장

### 5.1 생성 산출물 (`generated/`)
- `generated/fns/<fn_id>.ts`: Zod 입력 검증 + `FnDeps { db, orm?, env, fetchImpl }` 기반 강타입 비동기 함수.
- `generated/commands/<cmd_id>.ts`: 인자/플래그 Zod 검증 + `CommandDeps` 실행기 (`exitCode`, `stdout`, `json`).
- `generated/cli.ts`: `command` 문서가 1개 이상일 때 자동 생성되는 Commander 기반 독립 실행 CLI 엔트리포인트.
- `generated/index.ts`: `createApp`, `fns`, `commands`, `jobs`, `createSqliteDatabase`, `loadEnv`, `runtime` 헬퍼를 재내보내는 라이브러리 배럴.
- `generated/tests/_fns.test.ts` 및 `_commands.test.ts`: `fn.tests[]` 및 `command.tests[]` 기반 자동 생성 Bun 계약 테스트 (`mmx test` 통합 실행).

### 5.2 신규 CLI 명령
- **`mmx exec <command_id> [dir] [--no-build] [--args <json>] [--flags <json>] [--db <url>]`**: 선언된 `kind: "command"`를 빌드(선택) 후 실행하고 표준출력 및 종료 코드를 반환한다.
- **`mmx compile [dir] [--target <cli|server>] [--outfile <path>] [--no-build]`**: 검증·빌드된 `generated/cli.ts` 또는 `generated/server.ts`를 `bun build --compile`로 단일 네이티브 실행 바이너리로 컴파일한다.

---

## 6. 검증 기준 (DoD) 및 참조 픽스처

- **참조 픽스처**: [fixtures/scenario11_general_purpose](../../fixtures/scenario11_general_purpose/ir/models/workspace.mmx.json) — `fs` 샌드박스 capability, 재사용 `fn` (`let`/`map`/`reduce`/`ver`/`str`/`sec`), 공유 `fn`을 호출하는 `command` CLI + `endpoint` REST API, `db_delete`, `generated/index.ts` 라이브러리 임포트, `mmx compile` 단독 바이너리 실행까지 일괄 검증.
- **완료 판정**:
  - `bun run schema:export` (exit `0`)
  - `bunx tsc --noEmit` (exit `0`)
  - `bunx biome check .` (exit `0`)
  - `bun test` (전체 스위트 0 실패)
