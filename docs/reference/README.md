# API 레퍼런스

> 이 파일은 `marmot doc`이 컴파일러의 표준 함수 정의(`crates/marmot/src/std.rs`, `reference.rs`)에서 만든다. 손으로 고치지 않는다.

표준 함수·메서드·능력·타입의 시그니처, 한 줄 설명, TS와 다른 점, 예. 지원·금지·제외 상태와 대안은 [TS 내장 함수 표](../builtins.md), 언어 규칙은 [규칙 한 장 요약](../marmot-rules.md).

- [전역 함수](globals.md) — import 없이 이름으로 부르는 함수.
- [문자열](string.md) — 문자열 메서드(위치·길이는 TS와 같은 UTF-16 단위), 정규식, 코드 포인트 단위의 `str.*`.
- [배열](array.md) — 배열 메서드와 `list.*`. 지역 변수에서는 문장 `xs.push(…)`·`unshift`·`pop()`·`shift()`·`splice`·`sort(cmp)`·`reverse()`·`xs[i] = v`도 쓴다(바뀌는 것은 그 변수 하나, `../builtins.md`).
- [Map](map.md) — `Map<K, V>`(K는 `string`·`int`, 넣은 순서 유지)와 `map.*`. 지역 변수에서는 `new Map<K, V>()`·`new Map(m)`(복사)과 문장 `m.set(k, v)`·`m.delete(k)`·`m.clear()`도 쓴다(바뀌는 것은 그 변수 하나, `../builtins.md`).
- [수](number.md) — `int`·`float` 메서드, `Math`, `Number`.
- [decimal](decimal.md) — 정확한 소수 `decimal`과 `dec.*`.
- [JSON](json.md) — `Json` 값과 `json.*`.
- [HTTP](http.md) — HTTP 서버 진입점 `handle`과 `http.*`. `marmot run f.marmot.ts --port 8080 --db 파일`.
- [능력](capabilities.md) — 부작용은 함수가 매개변수로 받은 능력 값으로만 한다(`fs: Fs`, `db: Db`, `net: Net`, `rand: Rand`, `clock: Clock`, `log: Log`, `ffi: Ffi`, `workers: Workers`). `ffi: Ffi`는 메서드가 없고 `declare function`으로 선언한 C 함수에 첫 인자로 넘긴다.
- [표준 타입](types.md) — import 없이 쓰는 타입.
