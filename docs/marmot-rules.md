# MarmotLang 규칙 한 장 요약

TS 문법의 부분집합이다. TS처럼 쓰되 아래 규칙만 다르다. **여기에 없는 규칙은 검증기에도 없다.** 기준 설계: `docs/spec/08-redesign.md`.

## 1. 파일·명령

- 소스는 `.marmot.ts` 파일. 다른 파일은 `import { a, B } from "./x.marmot.ts";`로 가져온다: 경로는 `./`·`../`로 시작하고 `.marmot.ts`로 끝나며, 이름 바꾸기(`as`)·default·`* as`는 없다. `export`한 맨 위 `type`·`function`·`const`만 가져올 수 있고, import는 한 방향으로만 흐른다(순환 금지). 표준 함수·타입은 import 없이 보인다.
- 패키지: `marmot add <git 주소>@<태그> [--as 이름]`이 `marmot.json`(`dependencies`: 이름 → `{ git, tag }`)과 `marmot.lock`(커밋과 내용 해시 `sha256-…`)에 적고 캐시(`MARMOT_CACHE`, 기본 `~/.marmot/cache`)에 받는다. 가져오기는 `import { f } from "이름/폴더/파일.marmot.ts";`(이름은 소문자·숫자·`-`·`_`). 빌드할 때마다 캐시 내용을 잠금 해시와 맞춰 보고 다르면 멈춘다(`marmot fetch`가 다시 받음). 패키지 안의 `./`·`../`는 그 패키지 밖으로 못 나간다. 패키지의 `marmot.json`에 있는 의존성도 함께 잠근다. 저장소(registry)는 없다.
- `marmot doc` API 레퍼런스(`docs/reference/`)를 표준 함수 정의에서 만든다. `marmot lsp` 언어 서버(표준 입출력; VS Code 확장 `editors/vscode`가 띄움): 검증기 오류·hover 타입·정의로 가기·완성.
- `marmot check f.marmot.ts [--format json] [--effects]` 검증만 · `marmot fix f.marmot.ts…` 오류의 "고치기 (marmot fix)"(정확히 바꿀 글)를 그 파일에 적용하고 다시 검사(바뀐 곳 수를 알림; import한 파일은 고치지 않음): `==`→`===`, `var`→`let`(모듈 맨 위는 `const`), `T | null`→`Option<T>`, `a / b`(int)→`toFloat(a) / toFloat(b)`, int와 float 섞기→int 쪽을 `toFloat(…)`, `String(x)`→`` `${x}` ``, `xs.forEach((x) => …);`→`for (const x of xs) …`(본문에 `return`이 없고 인덱스를 받지 않을 때), `q.p.x = v`→`q.p = { ...q.p, x: v }`, 다른 곳과 같은 값을 바꾸는 변수의 처음 값→복사(`[...a]`·`{ ...p }`·`new Map(m)`), TS가 반올림하는 정수 리터럴→TS가 읽는 값, 문자열 `a < b`→`str.compare(a, b) < 0`. 바꾸기는 TS에서의 뜻을 바꾸지 않는 것만 내놓는다 · `marmot ir f.marmot.ts` Marmot IR 덤프 · `marmot build f.marmot.ts [--out 폴더]` 실행 파일(Cranelift, C 링커 필요 — 런타임 라이브러리는 `marmot` 옆에) · `marmot test [파일·폴더]` 테스트 · `marmot run f.marmot.ts [인자] [--이름 값]` 빌드 후 실행: `main`은 인자·플래그를 받고, `main`이 없으면 `marmot run f.marmot.ts 함수 '{"인자": 값}'`로 내보낸 함수 하나를 부른다.
- 모듈 맨 위에는 `type`, `function`, `const`만 둔다. 함수는 매개변수·반환 타입을 꼭 적는다.

## 2. 타입

`int`(정수, 64비트로 저장하되 TS 수(double)가 정확히 담는 값만 — 2^53까지는 모든 정수, 그 위는 `2 ** 60`처럼 double인 값; TS가 반올림할 결과가 나오면 실행 중 멈춤, 2^53 위는 TS처럼 찍힘(`1152921504606847000`)) · `float` · `decimal`(정확한 소수) · `boolean` · `string` · 문자열 리터럴 `"A"` · `T[]` · `Map<K, V>`(K는 string·int) · 레코드 `{ a: T; b: U }` · 유니온 `A | B` · `Option<T>` · `Result<T, E>` · `Json` · 능력 `Fs`·`Db`·`Net`·`Rand`·`Clock`·`Log`·`Ffi`·`Workers` · `Table<T>` · `Worker<In, Out>`.

- `Option<T> = { kind: "some"; value: T } | { kind: "none" }`, `Result<T, E> = { kind: "ok"; value: T } | { kind: "err"; error: E }`.
- `Json = { kind: "null" } | { kind: "bool"; value: boolean } | { kind: "number"; value: float } | { kind: "string"; value: string } | { kind: "array"; items: Json[] } | { kind: "object"; fields: Map<string, Json> }`.
- 문자열 리터럴과 그 유니온(`type Mode = "on" | "off"`)은 `string`이다: 문자열 메서드와 `.length`를 그대로 쓴다.
- 판별 유니온은 `kind` 같은 문자열 리터럴 필드로 나눈다. `if (x.kind === "some")`, `switch (x.kind)` 안에서 `x`가 그 갈래로 좁혀진다. 필드 경로도 좁혀진다: `if (r.value.kind === "string") r.value.value`, `w.box.mode === "on"` (뿌리가 `const`·매개변수·반복 변수일 때; 값은 바뀌지 않으므로 TS의 경로 좁히기와 같다).
- 타입을 알 수 없는 빈 값(`[]`, `none()`, `map.empty()`)은 변수에 타입을 적거나 타입 인자를 준다: `const xs: string[] = [];`, `map.empty<string, int>()`.
- 제네릭: 맨 위 `type Box<T> = { value: T }`, `function first<T>(xs: T[]): Option<T>`. 타입 매개변수에는 제약(`extends`)·기본값이 없고, 함수 안에서 `T`는 속을 모르는 값이다(넘기기·담기·`equals`만). 호출할 때 타입은 추론하거나 `first<int>(xs)`로 준다. `json.encode`·`json.decode`·`table`에는 `T`가 든 타입을 쓸 수 없다.

### 2.1 class (상속 없음)

```ts
class Counter implements Sized {          // implements: 필드가 그 레코드 타입과 정확히 같아야 함
  readonly label: string = "n";           // 필드는 타입을 적고, 모두 읽기 전용
  constructor(readonly count: int) {}     // readonly·public 매개변수는 필드
  inc(): Counter { return new Counter(this.count + 1); }   // 고친 값은 새 인스턴스
}
```

- 필드는 레코드 타입 `Counter`가 되고, 메서드는 `this`를 첫 인자로 받는 보통 함수다(부를 곳이 컴파일 때 정해짐 — 부작용·재귀 검사 그대로). 제네릭 class(`class Stack<T>`)와 제네릭 메서드도 된다.
- class 타입의 값은 `new`로만 만든다: 레코드 리터럴·같은 모양의 레코드는 class 타입에 넣을 수 없다(TS에서 그 객체엔 메서드가 없음). `json.decode<Counter>`도 안 된다. 반대로 class 값은 필드가 정확히 같은 레코드 타입 자리에 넣을 수 있다(`json.encode`는 필드만).
- 생성자: 필드 초깃값 → `readonly` 매개변수 → 본문 순서. 본문 맨 위 단계의 `this.필드 = 값;`이 필드를 한 번 정하고, 정한 뒤에는 `this.필드`로 읽는다. 모든 필드를 정해야 한다.
- 메서드 안에서 `this.필드 = …`는 E106. 상속 대신 다른 class를 필드로 두거나(합성) class들의 판별 유니온(`type Mark = Dot | Line`, `kind` 필드)을 쓴다 — 좁힌 뒤에도 메서드를 부를 수 있다.

## 3. TS와 다른 점

| TS에선 | 여기선 |
|---|---|
| `any`, `unknown`, `number` | 정확한 타입, `int`·`float`·`decimal` |
| `null`, `undefined`, `?.`, `??`, `a?: T` | `Option<T>`, `unwrapOr(o, 기본값)` |
| `throw`, `try/catch` | `Result<T, E>`: `return err("CODE")`, 부른 쪽이 `r.kind` 확인 |
| `interface`, `extends`(상속), `enum`, 레코드에 `new` | `type` 레코드·리터럴 유니온 + 함수. `class`는 상속 없이(2.1절) |
| `==`, `!=` | `===`, `!==` (기본값끼리만). 레코드·배열·Map은 `equals(a, b)` |
| 바꾸기(`arr.push(x)`, `o.f = x`, `m.set(k, v)` …)가 같은 값을 붙잡은 다른 변수도 바꿈 | 지역 변수에서 TS처럼 쓴다(아래 *값 바꾸기*). 바뀌는 것은 그 변수 하나이고, 검사기는 TS와 결과가 같은 곳에서만 받는다. 매개변수·반복 변수·모듈 값·`class` 값은 못 바꾼다(복사: `const ys = [...xs];`). `fill`·`copyWithin`은 없다 |
| `s[i]` | `s.at(i)`(Option)·`s.charAt(i)`. 위치·길이는 TS와 같은 UTF-16 단위(`s.length`, `s.slice(a, b)`). 코드 포인트로 셀 때는 다른 이름 `str.len(s)`·`str.chars(s)`·`str.slice(s, a, b)`. 고르는 법: 자르고 찾을 때는 `.length`, 사람이 보는 글자 수 제한("1~200자")은 `str.len` |
| `arr[i]` → `T \| undefined` | `arr[i]` → `Option<T>`, `m.get(k)` → `Option<V>` |
| `"a" + 1`, `if (str)`, `+s` | 템플릿 `` `a${n}` ``, 조건은 `boolean`만, `toInt(s)` |
| `a < b` (문자열) | `str.compare(a, b) < 0` (TS의 `<`·`toSorted()`와 같은 UTF-16 순서; `marmot fix`가 바꿈) |
| `int / int`, `int + float` | `intDiv(a, b)`, `toFloat(n)` |
| `decimal + decimal` | `dec.add(a, b)` 등 |
| `parseInt`, `parseFloat`, `JSON.parse`/`stringify`, `String(x)`, `Set`, `Object.keys` | `toInt`, `str.toFloat`, `json.parse`/`json.stringify`, 템플릿·`x.toString()`, `Map<K, boolean>`, `map.keys(m)` (전체 표: `docs/builtins.md`) |
| `console`, `process`, `fetch`, `Date.now`, `Math.random` | 능력 매개변수 (5절) |
| `async`/`await`, `Promise` | 없음. I/O는 동기처럼 |
| `while`, `do`, `for...in` | `for (const x of 배열·Map·range(a, b))`, `for (let i = a; i < b; i++)` |
| 끝을 보일 수 없는 재귀, 서로 부르는 재귀 | 인자 하나가 매번 줄어드는 자기 재귀 (아래) |
| 화살표 함수를 변수에 담기, 함수 안 함수 | 화살표 함수는 표준 함수의 인자로만, 함수는 맨 위에 |
| `case`가 아래로 흘러감, 닫힌 유니온에 `default` | 각 `case`는 `return`·`break`로 끝남, 닫힌 유니온엔 `default` 금지, 열린 `string`엔 `default` 필수 |
| `T extends U`, 기본 타입 인자, 제네릭 화살표 함수, `as`, `!`, 튜플, `&` | 없음 (단순 제네릭만) |
| 정규식 `/x/g` | 플래그 없는 정규식, `re.test(s)`·`s.split(re)`에만 |

- 지역 `let`은 다시 묶을 수 있다(`x = x + 1`, `x += 1`, `x++`). `const`·매개변수·반복 변수는 안 된다. 화살표 함수 안에서는 그 안에서 선언한 `let`만 다시 묶는다(바깥 변수는 E210: 모으기는 `reduce`·`for...of`).
- **값 바꾸기 (Swift식 값 의미):** 지역 변수(`const`도)는 문장으로 바꿀 수 있다: 배열 `xs.push(…)`·`unshift(…)`·`pop()`·`shift()`·`splice(…)`·`sort(cmp)`·`reverse()`, `xs[i] = v`(`i`가 길이와 같으면 끝에 붙임, 범위 밖은 실행 중 멈춤 — TS는 구멍을 만듦), 레코드 `p.f = v`·`p.f += v`·`p.f++`(한 단계만; `q.p.x = …`는 E106, `q = { ...q, p: { ...q.p, x: … } }`), Map `new Map<K, V>()`·`new Map(m)`(복사)·`m.set(k, v)`·`m.delete(k)`·`m.clear()`. `const x = xs.pop();`·`xs.shift()`는 `Option<T>`. 바꾸는 메서드는 문장으로만 쓴다(값으로 쓰면 E106: `toSorted` 등). 바뀌는 것은 그 변수 하나다: 값을 하나만 붙잡고 있으면 제자리에서, 아니면 복사해서 고친다(Perceus). TS에서는 같은 값을 붙잡은 다른 이름도 함께 바뀌므로, 검사기는 그런 일이 없을 때만 받는다(E217): 바꾸는 변수의 처음 값은 새 값이어야 하고(리터럴, `[...a]`·`{ ...o }`, `map`·`filter`·`slice`·`concat`·`toSorted` 등 새 배열을 주는 메서드, 표준 함수, 언제나 새 값을 돌려주는 함수 — 모든 `return`이 이런 값이거나 그런 값만 담는 지역 변수), 다른 곳(변수·레코드·배열·함수 인자·반환 화살표 함수, 그 값을 담을 수 있는 타입의 값을 돌려주는 `some`·`ok`·`unwrapOr` 등 표준 함수와 사용자 함수의 결과, `[xs].filter(…)`처럼 리터럴 안에 넣은 뒤의 메서드 결과)에 담은 뒤에는 바꿀 수 없고(반복문 안에서 담기와 바꾸기가 함께 있어도 E217), `for (… of xs)` 안이나 반복 범위가 읽는 값을 본문에서 바꾸면 E403, 화살표 함수 안에서 바깥 변수를 바꾸면 E210.
- `Result`를 돌려주는 호출의 결과를 버리면 오류다.
- 함수의 모든 경로가 `return` 해야 한다.
- **재귀:** 함수는 자기 자신을 부를 수 있다. 단, 모든 자기 호출에서 같은 측정값이 줄어들어야 한다(E405). 검사기가 스스로 찾는 것: (1) 매개변수의 일부 — 필드, `switch`·`if`로 좁힌 유니온의 필드, `Option`의 `.value`, `for...of`나 배열 메서드(`map`·`filter`·`reduce` …)의 화살표 함수가 받는 원소(값은 바뀌지 않고 순환이 없으니 일부는 언제나 더 작다); (2) 정수 측정값 — `int` 매개변수 `n`, `xs.length`, `hi - i`처럼 한계에서 뺀 값: 호출하는 자리에서 0 이상이고(앞의 조건 `if (n <= 0) return …;`, `n > 0 ? … : …`, `&&`, `||`, `s === ""`, `xs.length === 0`로 보임) 호출 뒤 1 이상 작아야 한다. 인자로 `n - 1`, `i + 1`, `xs.slice(1)`·`slice(0, -1)`·`substring(1)`(길이를 확인한 뒤), `intDiv(n, 2)`(`n >= 1`일 때), `a % b`(`b >= 1`일 때), `const mid = lo + intDiv(hi - lo, 2)`를 이해한다. 스스로 못 찾으면 본문 첫 문장에 `decreases(식);`을 적는다(Dafny의 `decreases`; 식은 `int` 매개변수·`.length`·정수의 `+`, `-`, 상수배; 증명은 적지 않는다): `function merge(xs: int[], ys: int[], i: int, j: int): int[] { decreases(xs.length + ys.length - i - j); … }`. `decreases`는 실행 때 아무것도 하지 않는다. 오류는 줄지 않는 인자를 이름으로 알려 준다. 서로 부르는 재귀(`a → b → a`)와 자기를 워커로 시작하기는 없다(E401). 깊은 재귀는 큰 스택(256 MiB)에서 돈다; 그보다 깊으면 Windows에서 `marmot: stack overflow (recursion too deep)`, 종료 코드 101.

## 4. 표준 함수 (인자 순서 그대로)

- 전역: `decreases(측정식)`(재귀 함수 본문의 첫 문장, 3절), `some(v)`, `none()`, `ok(v)`, `err(e)`, `unwrapOr(o, d)`, `equals(a, b)`, `range(a, b): int[]`(a 이상 b 미만), `toInt(s): Option<int>`(`-?숫자`만, TS 수가 정확히 담지 못하면 `none`), `toFloat(n: int): float`, `floatToInt(x): Option<int>`, `intDiv(a, b): int`(TS `Math.trunc(a / b)`와 같은 값), `table(name): Table<T>`(변수에 `Table<T>` 적기, T에 `id: string` 필요).
- `str.len(s)`, `str.chars(s): string[]`, `str.compare(a, b): int`(-1·0·1, UTF-16 순서), `str.stripPrefix(s, p): Option<string>`, `str.stripSuffix(s, p): Option<string>`, `str.slice(s, a, b)`(코드 포인트 a 이상 b 미만, 범위 밖은 잘라 맞춤), `str.toFloat(s): Option<float>`(`-1.5`, `2e3` 꼴만), `str.fromInt(n)`, `str.fromFloat(x)`.
- TS 내장 함수는 **같은 이름이면 같은 동작**(ECMAScript 명세)이다. 지원·금지·제외 전체 표는 `docs/builtins.md`. JS에서 RangeError인 경우(`repeat(-1)`, 범위 밖 `with`, `toFixed(101)`)는 실행 중 멈춘다(종료 코드 101).
- 문자열 메서드(위치는 UTF-16 단위): `length`, `at(i): Option<string>`, `charAt(i)`, `codePointAt(i): Option<int>`, `indexOf(s)`, `lastIndexOf(s)`, `includes(s)`, `startsWith(s)`, `endsWith(s)`, `slice(a, b?)`, `substring(a, b?)`, `padStart(n, s?)`, `padEnd(n, s?)`, `repeat(n)`, `concat(...s)`, `trim()`, `trimStart()`, `trimEnd()`, `toLowerCase()`, `toUpperCase()`, `split(구분자 또는 정규식)`, `replace(a, b)`(첫 번째만, `$&` 등 치환 패턴은 JS와 같음), `replaceAll(a, b)`, `toString()`. 서로게이트 반쪽만 잘라 낸 글자는 U+FFFD가 된다(JS와 유일하게 다른 점). 단, `split("")`·`replaceAll("", t)`·정규식 `split`이 U+FFFF 너머 글자(이모지 등)를 반으로 가르면 실행 중 멈춘다(종료 코드 101; 글자 단위는 `str.chars(s)`). 정규식은 플래그 없는 JS처럼 UTF-16 단위로 맞춘다(`/^.$/.test("😀")`는 거짓).
- 수: `n.toString()`, `x.toString()`, `x.toFixed(d)`(0~100). `Math.abs`·`sign`·`min`·`max`(int끼리는 int, float끼리는 float), `Math.floor`·`ceil`·`round`·`trunc`·`sqrt`·`cbrt`·`exp`·`expm1`·`log`·`log10`·`log1p`·`log2`·`sin`·`cos`·`tan`·`asin`·`acos`·`atan`·`sinh`·`cosh`·`tanh`·`asinh`·`acosh`·`atanh`·`fround`(float → float), `Math.pow`·`atan2`(float 둘), `Math.hypot(...float)`, 상수 `Math.PI`·`E`·`LN2`·`LN10`·`LOG2E`·`LOG10E`·`SQRT2`·`SQRT1_2`. `Number.isInteger`·`isSafeInteger`·`isFinite`·`isNaN`(float), 상수 `Number.MAX_SAFE_INTEGER`·`MIN_SAFE_INTEGER`(int), `EPSILON`·`MAX_VALUE`·`MIN_VALUE`·`POSITIVE_INFINITY`·`NEGATIVE_INFINITY`·`NaN`(float). `Math.random`은 `rand` 능력으로(E300).
- 정규식: `/^\d+$/.test(s)`.
- 배열을 바꾸는 문장 `push`·`unshift`·`pop`·`shift`·`splice`·`sort`·`reverse`, `xs[i] = v`는 3절 *값 바꾸기*. 값을 주는 것: `.length`, `map((x, i) => ...)`, `filter(...)`, `some(...)`, `every(...)`, `find(...)`·`findLast(...)`: `Option<T>`, `findIndex(...)`·`findLastIndex(...)`(없으면 -1), `reduce((acc, x, i) => acc, 처음값)`·`reduceRight(...)`(처음값 필수), `includes(x)`·`indexOf(x)`·`lastIndexOf(x)`(기본값 배열), `at(i): Option<T>`, `join(sep?)`(string[]), `slice(a?, b?)`, `concat(...배열)`, `flat()`(T[][] 한 단계), `flatMap((x, i) => U[])`, `toSorted((a, b) => int)`(비교 함수 없이는 string[]만, UTF-16 순서), `toReversed()`, `toSpliced(시작, 개수?, ...넣을 값)`, `with(i, x)`.
- 리스트(불변 배열): `list.map(xs, (x) => y)`, `list.filter(xs, (x) => boolean)`, `list.fold(xs, 처음값, (acc, x) => acc)`, `list.get(xs, i): Option<T>`, `list.set(xs, i, x): Option<T[]>`(새 배열, 범위 밖은 `none()`).
- Map: `new Map<K, V>()`, `new Map(m)`(복사), `m.get(k): Option<V>`, `m.has(k)`, `m.size`, 문장으로 `m.set(k, v)`·`m.delete(k)`·`m.clear()`(3절), `map.empty()`, `map.get(m, k): Option<V>`, `map.set(m, k, v): Map`, `map.keys(m): K[]`, `map.values(m): V[]`, `map.map(m, (k, v) => u)`, `map.filter(m, (k, v) => boolean)`, `map.fold(m, 처음값, (acc, k, v) => acc)` (모두 넣은 순서).
- 이름공간 이름(`str`·`list`·`map`·`dec`·`json`·`http`·`Math`·`Number`)은 함수 이름으로 써도 된다. `list.map(...)`은 언제나 표준 함수다. 지역 변수는 이름공간을 가린다.
- decimal: `dec.parse(s): Option<decimal>`, `dec.lit("1.50")`(리터럴만), `dec.fromInt(n)`, `dec.add(a, b)`, `dec.sub(a, b)`, `dec.mul(a, b)`, `dec.cmp(a, b): int`(-1·0·1), `dec.round(d, places)`(소수 `places`자리 0~38, 반은 0에서 먼 쪽; `dec.mul`은 소수 자리가 더해져 되풀이하면 38자리를 넘어 멈추므로 곱한 뒤 반올림), `dec.toString(d)`(소수 자리 유지).
- JSON: `json.parse(text): Result<Json, string>`, `json.stringify(v: Json): string`, `json.encode(값): Json`(레코드 필드는 이름 순 — 레코드 타입에는 순서가 없음; `Map`·`json.parse`의 객체는 넣은 순서, decimal은 문자열, Json의 number는 `float`이라 ±2^53을 넘는 `int`는 가장 가까운 float), `json.get(v, key): Option<Json>`, `json.decode<T>(text): Result<T, string>`(타입 `T`대로 읽고 검사: 리터럴 타입까지, `int` 자리에 TS가 정확히 담지 못하는 수는 오류, 오류는 `$.items[2].title: expected a string, got a number`처럼 자리를 말함; 없는 `Option` 필드·`null`은 없음, 모르는 필드는 무시, `T`는 데이터 타입만).
- HTTP: `http.match(req, "GET", "/todos/:id"): Option<{ id: string }>`(메서드와 `:이름` 아닌 조각이 같으면 `:이름` 조각들의 레코드, 퍼센트 디코딩; 패턴은 문자열 리터럴이고 필드는 패턴에서 나옴), `http.json(status, v)`·`http.text(status, s)`·`http.empty(status)`: `HttpResponse`.
- 테스트: `assertEqual(실제, 기대): Check`(`equals`로 비교), `assertTrue(조건): Check`. `Check = { ok: boolean; message: string; at: string }`.

## 5. 능력 (부작용은 이것으로만)

함수가 능력 값을 매개변수로 받아야 그 일을 할 수 있다. 능력은 레코드·배열·`const`·`let`에 담거나 돌려줄 수 없다.

- `fs: Fs` (작업 폴더 기준, 절대 경로·`..`는 `OUTSIDE_ROOT`): `fs.readText(path): Result<string, FsError>`, `fs.writeText(path, text): Result<int, FsError>`(쓴 글자 수), `fs.listFiles(dir): Result<string[], FsError>`(아래 모든 파일, `/` 구분 상대 경로, 코드 포인트 순). `FsError = "NOT_FOUND" | "NOT_A_DIR" | "OUTSIDE_ROOT" | "IO_ERROR"`.
- `db: Db`: `db.get(t, id): Option<T>`, `db.all(t): T[]`(id 순), `db.insert(t, row): Result<T, DbError>`, `db.update(t, row): Result<T, DbError>`, `db.delete(t, id): Result<T, DbError>`(지운 행), `db.findBy(t, "필드", 값): T[]`(필드 이름은 리터럴, int·float·boolean·string 필드, 값 타입이 맞아야 함; id 순). `DbError = "DUPLICATE_ID" | "NOT_FOUND"`.
- `rand: Rand`: `rand.uuid(): string`(v4)·`rand.uuidV7(clock): string`(시각 순으로 정렬되는 v7) · `clock: Clock`: `clock.nowMs(): int` · `log: Log`: `log.info(s)`·`log.warn(s)`·`log.error(s)`(stderr에 `info: s` 한 줄; 문장으로 씀, 값 0).
- `net: Net`: `net.get(url): Result<NetResponse, NetError>`(HTTP GET 하나, 리다이렉트 따라감, 10초 제한). `NetResponse = { status: int; body: string }`(404 등도 `ok`), `NetError = "INVALID_URL" | "NETWORK_ERROR" | "TIMEOUT"`(http·https만).
- `ffi: Ffi`: C 함수 부르기. `declare function strlen(ffi: Ffi, s: string): int;`(맨 위, 본문 없음)는 C 기호 `strlen`이다. 첫 매개변수는 `ffi: Ffi`(C 호출은 부작용; C에는 넘기지 않음), 나머지와 반환은 `int`(int64_t)·`float`(double)·`boolean`(bool)·`string`(UTF-8 `const char*`: 넘길 때 복사해 호출이 끝나면 풀므로 C가 붙잡아 두면 안 됨, 글 안의 NUL에서 잘림; 받을 때 복사하고 C 쪽 메모리는 C가 관리, NULL은 `""`, UTF-8이 아닌 바이트는 U+FFFD)만(E303). `boolean` 결과는 0이 아니면 `true`. 부를 때 `strlen(ffi, s)`. C 라이브러리는 `marmot build --link 이름 [--link-dir 폴더]`(`marmot run`은 파일 앞에). C 쪽의 잘못(메모리 오류 등)과 C 타입이 다른 선언은 검증기가 막지 못한다: `int`는 64비트라 C의 `int`·Windows `long`(32비트)을 돌려주는 함수를 그대로 선언하면 -5가 4294967291로 읽힌다 — `int64_t`로 바꿔 주는 C 함수를 거친다. 가변 인자 함수(`printf`)는 선언할 수 없다.
- `workers: Workers`: 공유 없는 메시지 주고받기(웹 Worker의 `postMessage`처럼 값은 복사). `workers.start(f, …능력): Worker<In, Out>` — `f`는 맨 위 함수 `f(msg: In, …능력): Out`(제네릭 아님)의 이름이고, `f`가 쓰는 능력은 start에 함께 넘긴다. 워커는 자기 스레드·자기 힙에서 메시지마다 `f`를 한 번 부른다. `workers.postMessage(w, msg)`는 `msg`를 복사해 보내고 바로 돌아온다(값 0). `workers.receive(w): Result<Out, string>`은 아직 받지 않은 가장 오래된 메시지의 답을 기다린다(한 워커의 답은 보낸 순서). 기다릴 메시지가 없으면 바로 `err`(그래서 영원히 기다리지 않음), `f`가 멈추면(넘침·0으로 나누기 …) 그 워커만 멈추고 그 뒤 답은 `err("worker crashed: …")`. `In`·`Out`은 데이터 타입만(능력·워커·class·표는 안 됨 — 웹의 구조적 복제에서 class 인스턴스가 메서드를 잃는 것과 같은 이유). `Worker` 값은 `start`로만 생긴다. 워커끼리 메모리를 함께 쓰지 않는다. `db`는 바깥 자원이라 모두가 같은 DB를 쓰며 호출 하나하나는 잠금으로 차례대로다. 프로그램이 끝나면 남은 메시지를 마저 처리하고 끝난다.

## 6. 진입점

- 함수: `export function name(...): Result<T, E>` — 실패 코드는 `E`(문자열 리터럴 유니온). `main`이 없는 파일에서 `marmot run f.marmot.ts name '{"인자": 값}'`: 인자는 이름으로 받은 JSON 객체(`decimal`은 문자열이나 수, `Option`은 `null`이나 값), 결과는 한 줄 `{"ok":true,"value":…}` 또는 `{"ok":false,"code":"E"}`(종료 코드 1).
- CLI: `export function main(cli: Cli, fs: Fs): Exit` (능력은 필요한 것만; `db: Db`는 `--db` 파일, 없으면 메모리) — `Cli = { args: string[]; flags: Map<string, string> }`, `Exit = { code: int; stdout: string; stderr: string }`.
- HTTP 서버: `export function handle(req: HttpRequest, db: Db): HttpResponse` (능력은 필요한 것만) — `HttpRequest = { method: string; path: string; query: Map<string, string>; headers: Map<string, string>; body: string }`(헤더 이름은 소문자), `HttpResponse = { status: int; headers: Map<string, string>; body: string }`(웹 표준 `Response`의 이름; 그대로 보냄). 응답은 `http.json(status, v: Json)`·`http.text(status, s)`·`http.empty(status)`로 만들고, 헤더는 `{ ...res, headers: map.set(res.headers, "location", url) }`. 상태가 100~599 밖이거나 헤더 이름·값이 잘못되면(줄바꿈 등) 보내지 않고 500. `marmot run f.marmot.ts --port 8080 --db 파일`(`--port 0`은 빈 포트, `--host` 기본 127.0.0.1), 첫 줄에 `listening on http://…`. 요청 여럿을 함께 처리한다(`--threads n`, 기본은 CPU 수를 2~16으로 자름; 스레드마다 자기 힙, 프로그램 쪽은 그대로 순차 코드). 한 요청의 `db` 일은 트랜잭션 하나다: 처음 `db`를 부를 때 DB 잠금을 잡고 요청이 끝날 때 확정하므로 `get` 뒤 `update`가 다른 요청에 덮어써지지 않는다(DB를 쓰는 요청끼리는 차례대로, 안 쓰는 요청만 함께 돈다). 한 요청이 멈추면(오버플로·0으로 나누기 등) 그 요청만 500이고 그 요청의 DB 변경은 되돌리며 이유는 stderr에 남고, 서버는 계속 받는다. 워커의 메시지 하나도 같은 단위다. `workers.receive`로 기다릴 때는 그때까지를 확정하고 잠금을 놓는다(워커가 DB를 쓸 수 있게).

- 값 하나: `export function main(): int`(또는 `boolean`) — 매개변수 없이 값을 계산해 한 줄로 찍는다.
- 실행 중 멈춤(int 넘침, 0으로 나누기, `decimal`이 i128 범위를 넘음)은 stderr에 `marmot: <이유>`를 쓰고 종료 코드 101로 끝난다.
- 테스트: `*.test.marmot.ts` 파일의 `test`로 시작하는 맨 위 함수 `function testName(): Check[]`(매개변수 없음, 또는 `db: Db` 하나 — 테스트마다 새 메모리 DB). `marmot test`가 찾아 실행하고, 실패한 Check마다 그 줄 위치를 보여 준다. 실행 중 멈춤(int 넘침 등)도 실패다.

## 7. 보장하는 것 / 하지 않는 것

- 보장: 타입이 맞음, null·undefined 없음, 처리 안 한 `Result` 없음, 빠진 `switch` 갈래 없음, 부작용은 시그니처의 능력으로만, 모든 함수가 끝남(`while` 없음, `for`는 범위가 정해짐, 재귀는 매번 줄어드는 인자가 있을 때만, 서로 부르는 재귀 없음).
- 보장 안 함 (실행 중 멈춤): `int` 결과를 TS가 반올림할 때(2^53 위; `for`의 `i++`·`range`가 만드는 값도) 또는 64비트를 넘을 때, 0으로 나누기·나머지(`intDiv`, `%`), 메모리 부족, 스택보다 깊은 재귀, 요구사항과 다른 논리. "끝남"은 언젠가 끝난다는 뜻이지 빨리 끝난다는 뜻은 아니다(`fib(90)`처럼 지수 시간인 재귀도 받는다).
- TS와 다른 남은 한 곳: `int`에는 `-0`이 없다. `toFloat(0 * -1)`은 `0`이라 `1.0 / toFloat(0 * -1)`은 `Infinity`(TS `-Infinity`), `Math.atan2(0.0, toFloat(0 * -1))`은 `0`(TS `π`)처럼 실수의 0 부호에서만 보인다.

## 8. 오류 코드

| 코드 | 뜻 |
|---|---|
| MARMOT-E100 | `any`·`unknown`·`never`·`object` 타입 없음 |
| MARMOT-E101 | `null`·`undefined`·`?.`·`??`·선택 속성·선택 매개변수 없음 |
| MARMOT-E102 | `throw`·`try` 없음 |
| MARMOT-E103 | `interface` 없음, class 밖의 `this`·`new` 없음 (`new`는 이 프로그램의 class에만) |
| MARMOT-E104 | `==`·`!=` 없음 |
| MARMOT-E105 | `number` 타입 없음 |
| MARMOT-E106 | 값을 고칠 수 없음 (매개변수·반복 변수·모듈 값·`class` 값 바꾸기, 두 단계 필드 대입, 바꾸는 메서드를 값으로 쓰기, `xs[i] += …`, `fill`, 모듈 전역 `let`) |
| MARMOT-E107 | 문자열 `s[i]` 없음 (`s.at(i)`·`s.charAt(i)`) |
| MARMOT-E108 | TS 전역 함수(`parseInt`, `JSON`, `String`, `Object` ...) 없음, `Math`·`Number`는 이름공간으로만 |
| MARMOT-E109 | `async`·`await`·`Promise`·generator 없음 |
| MARMOT-E110 | 지원하지 않는 타입 문법(`enum`, `as`, `!`, 튜플, `&`, 조건부·매핑 타입 ...) |
| MARMOT-E111 | `import`·`export default`·`export { }` 없음 |
| MARMOT-E112 | `var` 없음 |
| MARMOT-E113 | 함수 값 제한(화살표 함수는 호출 인자로만, 함수 안 함수·기본값·나머지 매개변수 없음) |
| MARMOT-E114 | 그 밖의 지원하지 않는 문법(구조 분해, 비트 연산, `typeof`, `in`, 쉼표 ...) |
| MARMOT-E115 | 정규식 제한(플래그 없음, `test`·`split`에만) |
| MARMOT-E116 | 타입 매개변수 제약·기본값, 제네릭 화살표 함수 없음 |
| MARMOT-E117 | 순환 import |
| MARMOT-E118 | 가져올 파일·이름이 없거나 export되지 않음 |
| MARMOT-E119 | class 제한: `extends`·`abstract`·`static`·`private`/`protected`·`#필드`·`get`/`set`·`override`·class 식 없음, 필드는 모두 정하고 생성자 맨 위 단계에서 한 번씩(`this`를 값으로 쓰기·`return` 없음), 필드 초깃값은 생성자 매개변수를 못 봄 |
| MARMOT-E199 | TS 문법 오류 |
| MARMOT-E200 | 없는 이름 |
| MARMOT-E201 | 타입이 맞지 않음 |
| MARMOT-E202 | `int`·`float` 섞기, `int / int` |
| MARMOT-E203 | `decimal`에 연산자 사용 |
| MARMOT-E204 | 암묵적 형변환(문자열 + 다른 값, 조건이 `boolean`이 아님, 문자열 `<`) |
| MARMOT-E205 | 없는 필드·메서드·표준 함수 |
| MARMOT-E206 | `Option`·`Result`를 열지 않고 `.value`·`.error` 사용 |
| MARMOT-E207 | `Result`를 버림 |
| MARMOT-E208 | `switch` 갈래 문제(빠짐, 흘러 내려감, 겹침, `default` 규칙) |
| MARMOT-E209 | 레코드·배열·Map에 `===` 사용 |
| MARMOT-E210 | 다시 묶을 수 없는 이름(`const`·매개변수, 화살표 함수 밖의 변수) |
| MARMOT-E211 | 타입을 알 수 없음(타입을 적으세요) |
| MARMOT-E212 | 인자 개수 |
| MARMOT-E213 | 잘못된 리터럴 (TS가 반올림하는 큰 `int` 포함) |
| MARMOT-E214 | 같은 이름 두 번, 예약된 이름 |
| MARMOT-E215 | 진입 함수(`main`·`handle`·테스트 함수) 모양 |
| MARMOT-E217 | 바꾼 값을 다른 곳도 붙잡음 (TS에선 함께 바뀜): 처음 값이 새 값이 아니거나, 다른 곳에 담은 뒤에 바꿈 |
| MARMOT-E300 | 전역 I/O(`console`, `process`, `fetch`, `Date` ...) 없음 |
| MARMOT-E301 | 능력 값 유출(담기·돌려주기·다시 묶기) |
| MARMOT-E302 | 능력 타입은 함수 매개변수에만 |
| MARMOT-E303 | C 함수 선언(`declare function`): 첫 매개변수 `ffi: Ffi`, 값은 int·float·boolean·string만 |
| MARMOT-E400 | `while`·`do` 없음 |
| MARMOT-E401 | 상호 재귀(서로 부르는 재귀) 없음 |
| MARMOT-E402 | `for` 형태 제한 |
| MARMOT-E403 | 반복 변수·반복 범위·`for...of`가 도는 값을 본문에서 바꿈 |
| MARMOT-E404 | 모든 경로가 `return` 하지 않음 |
| MARMOT-E405 | 재귀 호출에서 줄어드는 인자를 보이지 못함, `decreases(…)`가 첫 문장이 아니거나 읽을 수 없음 |
