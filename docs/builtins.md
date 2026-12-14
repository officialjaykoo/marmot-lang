# TS 내장 함수 표

marmot은 TS 내장 함수 가운데 **검증기가 판단할 수 있는 것**만 받아들이고, 받아들인 것은 **같은 이름이면 같은 동작**이다(ECMAScript 명세, AGENTS.md 하드 제약 4). 목록 기준은 TypeScript `lib.es5.d.ts`~`lib.es2023.*.d.ts`이고, 구성은 AssemblyScript 표준 라이브러리를 선례로 참고했다(아이디어만).

- **시그니처·설명·예:** [API 레퍼런스](reference/README.md) (`marmot doc`이 컴파일러 정의에서 만듦). 이 문서는 TS 내장 함수마다의 **상태와 결정**만 다룬다.
- **상태:** 지원 / 금지(오류 코드 + 대안을 오류 메시지에 보여 줌) / 제외(지금은 없음, 이유).
- **동작 확인:** `tests/native/builtinStrings`·`builtinArrays`·`builtinMath`·`builtinRange`. test262(`built-ins/String/prototype/*`, `Array/prototype/*`, `Math/*`, `Number/*`)의 경계 사례를 옮겼고, 기대 출력은 같은 프로그램을 JS 엔진(Bun·Node)으로 돌린 결과와 바이트 단위로 같다.
- **구현:** 런타임(`crates/marmot-rt`)에서 Rust 표준 라이브러리 위에 얇게(정렬 `sort_by`(안정 정렬), 수학 `f64` 메서드, UTF-16 `encode_utf16`/`from_utf16_lossy`, 반올림은 정확한 10진 전개 `format!`).
- **JS와 다른 점 두 가지:** (1) 문자열은 UTF-8이라, UTF-16 위치로 서로게이트 쌍 가운데를 자르면 그 반쪽은 U+FFFD가 된다. (2) `sin`·`exp`·`asinh` 같은 함수는 명세가 "구현이 정하는 근삿값"이라 JS 엔진끼리도 끝자리가 다르다(같은 결과를 원하면 `toFixed`로 자리를 정한다).
- JS에서 **RangeError**를 던지는 경우는 실행 중 멈춘다(종료 코드 101, `marmot: RangeError: …`): `repeat(-1)`, 범위 밖 `with(i, x)`, `toFixed(101)`.

## 원본을 바꾸는 메서드 (결정)

**소유자 결정 (2026-12-13) — Swift식 값 의미.** 지역 변수에서는 TS처럼 바꿔 쓴다. 바뀌는 것은 **그 변수 하나**다: 그 값을 붙잡은 곳이 하나뿐이면 Perceus 참조 카운트가 제자리에서 고치고, 아니면 복사해서 고친다(08 5장). TS에서는 같은 값을 붙잡은 다른 이름도 함께 바뀌므로, 검사기는 **그런 이름이 없음을 보일 수 있을 때만** 받는다(MARMOT-E217; 규칙은 [한 장 요약](marmot-rules.md) 3절 *값 바꾸기*). 그래서 받아들인 프로그램은 TS와 결과가 같다. 매개변수·반복 변수·모듈 값·`class` 값은 바꿀 수 없다(E106, 복사 `const ys = [...xs];` 뒤에 바꿈). 예전 결정("모두 금지, 새 값을 주는 ES2023 이름만")은 이것으로 바뀌었고, ES2023 이름은 그대로 쓸 수 있다.

| TS | 여기선 | 상태 |
|---|---|---|
| `xs.push(a, b)` / `xs.unshift(a, b)` | 그대로 (문장으로만; 펼친 인자 `push(...ys)`는 없음 — `xs = [...xs, ...ys]`) | 지원 |
| `xs.pop()` / `xs.shift()` | 그대로, 값은 `Option<T>` (`const x = xs.pop();` 또는 문장) | 지원 |
| `xs.sort(cmp)` / `xs.reverse()` / `xs.splice(i, n, ...ys)` | 그대로 (문장으로만; 값이 필요하면 `toSorted`·`toReversed`·`toSpliced`) | 지원 |
| `xs[i] = x` | 그대로. `i === xs.length`면 끝에 붙임, 범위 밖은 실행 중 멈춤(TS는 구멍을 만듦). `xs[i] += …`는 E106 | 지원 |
| `o.f = x` / `o.f += x` / `o.f++` | 그대로 (한 단계 필드만, `q.p.x = …`는 E106) | 지원 |
| `new Map<K, V>()` / `new Map(m)` | 빈 Map / 복사 | 지원 |
| `m.set(k, v)` / `m.delete(k)` / `m.clear()` | 그대로 (문장으로만) | 지원 |
| `xs.fill(v)` / `xs.copyWithin(...)` | `xs.map(() => v)` / `slice`·`concat` | 금지 E106 |

## String

위치·길이는 TS와 같은 UTF-16 단위다. 코드 포인트로 셀 때는 다른 이름(`str.len`, `str.chars`, `str.slice`)을 쓴다.

| 이름 | 상태 | 비고·대안 |
|---|---|---|
| `length` | 지원 | UTF-16 단위 수 |
| `at(i)` | 지원 | `Option<string>` (JS의 `undefined` → `none`) |
| `charAt(i)` | 지원 | 범위 밖은 `""` |
| `codePointAt(i)` | 지원 | `Option<int>` |
| `indexOf(s)` / `lastIndexOf(s)` | 지원 | 시작 위치 인자는 없음(`s.slice(i).indexOf(t)`) |
| `includes` / `startsWith` / `endsWith` | 지원 | 시작 위치 인자는 없음 |
| `slice(a, b?)` / `substring(a, b?)` | 지원 | 음수·뒤바뀐 범위 규칙도 JS와 같음 |
| `padStart(n, s?)` / `padEnd(n, s?)` | 지원 | |
| `repeat(n)` | 지원 | 음수는 실행 중 멈춤 |
| `concat(...s)` | 지원 | |
| `trim` / `trimStart` / `trimEnd` | 지원 | JS의 공백 정의(유니코드 공백·줄바꿈) |
| `toLowerCase` / `toUpperCase` | 지원 | 로케일 없는 유니코드 규칙(`"ß"` → `"SS"`) |
| `split(sep)` | 지원 | 구분자는 문자열이나 플래그 없는 정규식. `split("")`과 정규식은 JS처럼 UTF-16 단위; U+FFFF 너머 글자(이모지)를 반으로 가르게 되면 실행 중 멈춤(JS는 짝 없는 서로게이트를 줌; 글자 단위는 `str.chars(s)`) |
| `replace(a, b)` / `replaceAll(a, b)` | 지원 | 패턴은 문자열. `$&`·`` $` ``·`$'`·`$$` 치환 패턴은 JS와 같음 |
| `toString()` | 지원 | |
| `s[i]` | 금지 E107 | `s.at(i)`, `s.charAt(i)` |
| `charCodeAt` | 금지 E205 | `codePointAt(i)`(범위 밖에서 NaN 대신 `none`) |
| `substr` | 금지 E205 | `slice`·`substring` (명세 부록 B의 낡은 메서드) |
| `match` / `matchAll` / `search` | 금지 E205 | `re.test(s)`, `s.split(re)` |
| `localeCompare` / `normalize` / `toLocale*Case` | 금지 E205 | `str.compare(a, b)`(UTF-16 순서, TS의 `<`와 같음) |
| 정규식 패턴의 `replace` | 제외 | 정규식은 `test`·`split`만 |
| `String(x)` | 금지 E108 | 템플릿 `` `${x}` ``, `x.toString()` |

## Array

새 배열을 돌려주는 메서드는 아래 표, 지역 변수를 바꾸는 메서드(`push`·`sort` …)는 위 표에 있다. 콜백은 화살표 함수를 바로 넘긴다.

| 이름 | 상태 | 비고·대안 |
|---|---|---|
| `length` | 지원 | |
| `at(i)` | 지원 | `Option<T>` |
| `xs[i]` | 지원 | `Option<T>` (TS의 `T \| undefined`) |
| `map` / `filter` / `some` / `every` | 지원 | 콜백은 `(x, i)` |
| `find` / `findLast` | 지원 | `Option<T>` |
| `findIndex` / `findLastIndex` | 지원 | 없으면 -1 |
| `reduce` / `reduceRight` | 지원 | 처음값 필수(빈 배열에서 TypeError가 날 일이 없게) |
| `includes` / `indexOf` / `lastIndexOf` | 지원 | 기본값(수·문자열·boolean) 배열만. 시작 위치 인자는 없음 |
| `join(sep?)` | 지원 | `string[]`만(수는 먼저 `map`으로 글로) |
| `slice(a?, b?)` | 지원 | |
| `concat(...배열)` | 지원 | 배열 인자만 |
| `flat()` | 지원 | `T[][]` 한 단계만 |
| `flatMap(f)` | 지원 | `f`는 배열을 돌려줌 |
| `toSorted(cmp?)` | 지원 | 안정 정렬. 비교 함수 없이는 `string[]`만(UTF-16 순서, JS 기본과 같음 — 수를 글로 정렬하는 함정을 막음) |
| `toReversed()` / `toSpliced(...)` / `with(i, x)` | 지원 | ES2023 |
| `push` `pop` `shift` `unshift` `splice` `sort` `reverse` | 지원 (지역 변수, 문장으로만) | 위 표 |
| `fill` `copyWithin` | 금지 E106 | 위 표 |
| `forEach` | 금지 E205 | `for (const x of xs)` |
| `keys` / `values` / `entries` | 금지 E205 | `for...of`, `for (let i = 0; i < xs.length; i++)` |
| `Array.from` / `Array.of` / `Array.isArray` / `new Array` | 금지 E108 | `range(a, b)`, `[...]`, 타입은 검증기가 앎 |
| `flat(depth)` | 제외 | 한 단계만(`flat()`) |

## Math

`Math`는 이름공간이다(값으로 담을 수 없음).

| 이름 | 상태 | 비고·대안 |
|---|---|---|
| `abs` `sign` `min` `max` | 지원 | int끼리는 int, float끼리는 float. `min`/`max`는 1개 이상, NaN·±0 규칙 JS와 같음 |
| `floor` `ceil` `round` `trunc` `fround` | 지원 | float → float. `round`는 JS 규칙(`-2.5` → `-2`) |
| `sqrt` `cbrt` `exp` `expm1` `log` `log10` `log1p` `log2` | 지원 | float → float |
| `sin` `cos` `tan` `asin` `acos` `atan` `sinh` `cosh` `tanh` `asinh` `acosh` `atanh` | 지원 | 끝자리는 근삿값(명세가 허용) |
| `pow(x, y)` `atan2(y, x)` | 지원 | `pow(1, Infinity)`는 NaN 등 JS 규칙 |
| `hypot(...x)` | 지원 | |
| `PI` `E` `LN2` `LN10` `LOG2E` `LOG10E` `SQRT2` `SQRT1_2` | 지원 | float 상수 |
| `random` | 금지 E300 | `rand: Rand` 능력 |
| `clz32` `imul` | 제외 | 32비트 정수 전용(marmot의 int는 64비트) |

## Number

| 이름 | 상태 | 비고·대안 |
|---|---|---|
| `Number.isInteger` `isSafeInteger` `isFinite` `isNaN` | 지원 | float 인자 |
| `MAX_SAFE_INTEGER` `MIN_SAFE_INTEGER` | 지원 | int 상수 |
| `EPSILON` `MAX_VALUE` `MIN_VALUE` `POSITIVE_INFINITY` `NEGATIVE_INFINITY` `NaN` | 지원 | float 상수 |
| `x.toFixed(d)` | 지원 | `d`는 0~100, 정확한 10진 값으로 반올림(`(1.005).toFixed(2)` → `"1.00"`) |
| `x.toString()` / `n.toString()` | 지원 | 진법 인자는 없음 |
| `toPrecision` / `toExponential` / `toString(radix)` | 제외 | |
| `Number.parseInt` / `parseFloat` / `parseInt` / `parseFloat` | 금지 E108 | `toInt(s)`, `str.toFloat(s)` (`Option`) |
| `Number(x)` / 전역 `isNaN` `isFinite` `NaN` `Infinity` | 금지 E108 | `toInt`, `toFloat`, `Number.isNaN`, `Number.NaN` |

## JSON · Map · Set · Object · Date

| 이름 | 상태 | 비고·대안 |
|---|---|---|
| `JSON.parse` / `JSON.stringify` | 금지 E108 | `json.parse(text): Result<Json, string>`(예외 대신 Result), `json.stringify(v)`, 레코드는 `json.encode(값)` |
| `Map`: `get` `has` `size` | 지원 | `get`은 `Option<V>` |
| `Map`: `for (const [k, v] of m)` | 지원 | 넣은 순서 |
| `Map`: `set` `delete` `clear` | 지원 (지역 변수, 문장으로만) | 위 표 |
| `Map`: `keys` `values` `entries` `forEach` | 금지 E205 | `map.keys(m)`, `map.values(m)`, `for...of` |
| `new Map<K, V>()` / `new Map(m)` | 지원 | 빈 Map / 복사. `map.empty<K, V>()`도 됨 |
| `Set` | 제외 | `Map<K, boolean>` |
| `Object.keys` / `values` / `entries` / `assign` | 금지 E108 | 레코드는 모양이 고정이라 필요 없음, Map은 `map.keys(m)` 등, 복사는 `{ ...o }` |
| `Date` / `Date.now()` | 금지 E300 | `clock: Clock` 능력의 `clock.nowMs()`. 날짜 계산·서식은 제외 |
