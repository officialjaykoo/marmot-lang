# 문자열

> 이 파일은 `marmot doc`이 컴파일러의 표준 함수 정의(`crates/marmot/src/std.rs`, `reference.rs`)에서 만든다. 손으로 고치지 않는다.

문자열 메서드(위치·길이는 TS와 같은 UTF-16 단위), 정규식, 코드 포인트 단위의 `str.*`.

## s.length

```ts
s.length: int
```

UTF-16 단위 수(`"😀".length`는 2). 위치(`slice`·`indexOf` …)와 같은 단위라 글을 자르고 찾을 때 쓴다. 사람이 보는 글자 수 제한("제목 1~200자")에는 `str.len`.

- TS와 다른 점: 같음.
- 예: `"😀".length`

## s.at

```ts
s.at(i: int): Option<string>
```

`i`번째(음수는 뒤에서) UTF-16 단위.

- TS와 다른 점: `undefined` 대신 `Option`.
- 예: `"abc".at(-1)`

## s.charAt

```ts
s.charAt(i: int): string
```

`i`번째 UTF-16 단위, 범위 밖은 `""`.

- TS와 다른 점: 위치는 TS와 같은 UTF-16 단위.
- 예: `"abc".charAt(1)`

## s.codePointAt

```ts
s.codePointAt(i: int): Option<int>
```

`i` 위치의 코드 포인트.

- TS와 다른 점: `undefined` 대신 `Option`.
- 예: `"abc".codePointAt(0)`

## s.indexOf

```ts
s.indexOf(search: string): int
```

처음 나오는 위치, 없으면 -1.

- TS와 다른 점: 시작 위치 인자 없음.
- 예: `"banana".indexOf("an")`

## s.lastIndexOf

```ts
s.lastIndexOf(search: string): int
```

마지막으로 나오는 위치, 없으면 -1.

- TS와 다른 점: 시작 위치 인자 없음.
- 예: `"banana".lastIndexOf("an")`

## s.includes

```ts
s.includes(search: string): boolean
```

들어 있는지.

- TS와 다른 점: 시작 위치 인자 없음.
- 예: `"banana".includes("nan")`

## s.startsWith

```ts
s.startsWith(prefix: string): boolean
```

앞이 같은지.

- TS와 다른 점: 시작 위치 인자 없음.
- 예: `"banana".startsWith("ba")`

## s.endsWith

```ts
s.endsWith(suffix: string): boolean
```

뒤가 같은지.

- TS와 다른 점: 끝 위치 인자 없음.
- 예: `"banana".endsWith("na")`

## s.slice

```ts
s.slice(start: int, end?: int): string
```

`start` 이상 `end` 미만(음수는 뒤에서).

- TS와 다른 점: 위치는 TS와 같은 UTF-16 단위.
- 예: `"héllo".slice(1, 3)`

## s.substring

```ts
s.substring(start: int, end?: int): string
```

`slice`와 같되 음수는 0, 순서가 뒤바뀌면 바꿔 읽음.

- TS와 다른 점: 위치는 TS와 같은 UTF-16 단위.
- 예: `"héllo".substring(3, 1)`

## s.padStart

```ts
s.padStart(length: int, fill?: string): string
```

앞을 채워 길이를 맞춤(기본 공백).

- 예: `"5".padStart(3, "0")`

## s.padEnd

```ts
s.padEnd(length: int, fill?: string): string
```

뒤를 채워 길이를 맞춤(기본 공백).

- 예: `"5".padEnd(3, "0")`

## s.repeat

```ts
s.repeat(count: int): string
```

`count`번 이어 붙임. 음수면 실행 중 멈춤(RangeError).

- 예: `"ab".repeat(3)`

## s.concat

```ts
s.concat(...parts: string[]): string
```

이어 붙임.

- 예: `"a".concat("b", "c")`

## s.trim

```ts
s.trim(): string
```

앞뒤 공백(JS의 공백 정의) 제거.

- 예: `"  a ".trim()`

## s.trimStart

```ts
s.trimStart(): string
```

앞 공백 제거.

- 예: `"  a ".trimStart()`

## s.trimEnd

```ts
s.trimEnd(): string
```

뒤 공백 제거.

- 예: `"  a ".trimEnd()`

## s.toLowerCase

```ts
s.toLowerCase(): string
```

소문자로(로케일 없음).

- 예: `"ÀB".toLowerCase()`

## s.toUpperCase

```ts
s.toUpperCase(): string
```

대문자로(로케일 없음, `ß` → `SS`).

- 예: `"straße".toUpperCase()`

## s.split

```ts
s.split(separator: string | RegExp): string[]
```

나누기. 구분자는 문자열이나 플래그 없는 정규식.

- TS와 다른 점: 개수 제한 인자 없음.
- 예: `"a,b".split(",")`

## s.replace

```ts
s.replace(pattern: string, replacement: string): string
```

처음 하나만 바꿈. `$&` 등 치환 패턴은 JS와 같음.

- TS와 다른 점: 패턴은 문자열만(정규식 없음).
- 예: `"a-b-c".replace("-", "+")`

## s.replaceAll

```ts
s.replaceAll(pattern: string, replacement: string): string
```

모두 바꿈.

- TS와 다른 점: 패턴은 문자열만.
- 예: `"a-b-c".replaceAll("-", "+")`

## s.toString

```ts
s.toString(): string
```

같은 글.

- 예: `"a".toString()`

## re.test

```ts
re.test(s: string): boolean
```

글이 정규식과 맞는지. 정규식은 플래그 없는 리터럴(ECMAScript 문법).

- TS와 다른 점: 플래그 없음, `test`·`split`에만.
- 예: `/^[0-9]+$/.test("42")`

## str.len

```ts
str.len(s: string): int
```

코드 포인트 수(`str.len("😀")`는 1). 사람이 보는 글자 수 제한·검사에 쓴다. 합쳐 그리는 글자(국기·피부색 이모지)는 여러 개로 센다.

- TS와 다른 점: `s.length`(UTF-16)와 다른 이름. TS의 `[...s].length`.
- 예: `str.len("😀")`

## str.chars

```ts
str.chars(s: string): string[]
```

코드 포인트 하나씩의 글 배열.

- TS와 다른 점: `[...s]`에 해당.
- 예: `str.chars("héllo")`

## str.compare

```ts
str.compare(a: string, b: string): int
```

UTF-16 단위 순서 비교(-1·0·1): TS의 `a < b`·`toSorted()`와 같은 순서.

- TS와 다른 점: 문자열 `<` 대신(같은 결과).
- 예: `str.compare("a", "b")`

## str.stripPrefix

```ts
str.stripPrefix(s: string, prefix: string): Option<string>
```

앞이 `prefix`면 뗀 나머지.

- 예: `str.stripPrefix("/todos/7", "/todos/")`

## str.stripSuffix

```ts
str.stripSuffix(s: string, suffix: string): Option<string>
```

뒤가 `suffix`면 뗀 나머지.

- 예: `str.stripSuffix("a.txt", ".txt")`

## str.slice

```ts
str.slice(s: string, start: int, end: int): string
```

코드 포인트 `start` 이상 `end` 미만(범위 밖은 잘라 맞춤).

- TS와 다른 점: `s.slice`(UTF-16)와 다른 이름.
- 예: `str.slice("😀ab", 1, 2)`

## str.toFloat

```ts
str.toFloat(s: string): Option<float>
```

`-1.5`, `2e3` 꼴의 글을 실수로.

- TS와 다른 점: `parseFloat` 대신.
- 예: `str.toFloat("2.5")`

## str.fromInt

```ts
str.fromInt(n: int): string
```

정수를 글로.

- 예: `str.fromInt(42)`

## str.fromFloat

```ts
str.fromFloat(x: float): string
```

실수를 글로(JS와 같은 모양).

- 예: `str.fromFloat(0.5)`
