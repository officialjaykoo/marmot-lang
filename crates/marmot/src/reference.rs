//! The API reference (`docs/reference/`), generated from the std definitions in `std.rs`.
//!
//! Signatures come from the checker's own tables (`global_fn`, `ns_fn`, `method`, `std_type`),
//! so the reference cannot drift from what the verifier accepts. The prose here (one line, the
//! difference from TS, an example) sits next to each name; `tests/reference.rs` checks that every
//! name resolves, that every example passes the verifier, and that `docs/reference/` is up to date.

use crate::ir::{Cap, Ty};
use crate::std::{self as stdlib, Sig};

/// Where a name lives.
#[derive(Clone, Copy)]
pub enum At {
    Global,
    Ns(&'static str),
    /// `Ns.NAME` constants.
    Const(&'static str),
    Method(Recv),
    /// `.length`, `.size`: the type is given in `params`.
    Prop(Recv),
    Cap(Cap),
}

#[derive(Clone, Copy, PartialEq)]
pub enum Recv {
    Str,
    Int,
    Float,
    Regex,
    Arr,
    ArrArr,
    Map,
}

impl Recv {
    fn ty(self) -> Ty {
        let t = || Ty::Param("T".into());
        match self {
            Recv::Str => Ty::Str,
            Recv::Int => Ty::Int,
            Recv::Float => Ty::Float,
            Recv::Regex => Ty::Regex,
            Recv::Arr => Ty::arr(t()),
            Recv::ArrArr => Ty::arr(Ty::arr(t())),
            Recv::Map => Ty::map(Ty::Param("K".into()), Ty::Param("V".into())),
        }
    }
    fn var(self) -> &'static str {
        match self {
            Recv::Str => "s",
            Recv::Int => "n",
            Recv::Float => "x",
            Recv::Regex => "re",
            Recv::Arr => "xs",
            Recv::ArrArr => "rows",
            Recv::Map => "m",
        }
    }
}

/// One documented name. `params`: parameter names, comma-separated (for `Prop`: its type).
#[derive(Clone, Copy)]
pub struct Entry {
    pub at: At,
    pub name: &'static str,
    pub params: &'static str,
    pub doc: &'static str,
    /// Difference from TS ("" = same as TS, or not in TS).
    pub ts: &'static str,
    /// An expression that passes the verifier (see `example_program`).
    pub example: &'static str,
}

const fn e(
    at: At,
    name: &'static str,
    params: &'static str,
    doc: &'static str,
    ts: &'static str,
    example: &'static str,
) -> Entry {
    Entry { at, name, params, doc, ts, example }
}

use At::{Cap as C, Const as K, Global as G, Method as M, Ns as N, Prop as P};
use Recv::{Arr, ArrArr, Float, Int, Map, Regex, Str};

const UTF16: &str = "위치는 TS와 같은 UTF-16 단위.";

#[rustfmt::skip]
pub const ENTRIES: &[Entry] = &[
    // ---- globals
    e(G, "some", "value", "값이 있는 `Option`.", "`null`/`undefined` 대신 `Option<T>`.", "some(1)"),
    e(G, "none", "", "값이 없는 `Option`. 타입은 변수에 적거나 타입 인자로 준다.", "`null`/`undefined` 대신.", "none<int>()"),
    e(G, "ok", "value", "성공한 `Result`.", "`throw` 대신 `Result<T, E>`.", "ok<int, string>(1)"),
    e(G, "err", "error", "실패한 `Result`. 오류는 보통 문자열 리터럴 유니온.", "`throw` 대신.", "err<int, string>(\"NOT_FOUND\")"),
    e(G, "unwrapOr", "o, fallback", "`some`이면 그 값, `none`이면 `fallback`.", "`o ?? fallback`에 해당.", "unwrapOr(toInt(\"12\"), 0)"),
    e(G, "equals", "a, b", "구조 비교(레코드·배열·Map은 내용으로).", "`===`는 기본값끼리만 쓴다.", "equals([1, 2], [1, 2])"),
    e(G, "range", "start, end", "`start` 이상 `end` 미만의 정수 배열.", "", "range(0, 3)"),
    e(G, "toInt", "s", "`-?숫자`꼴 글을 정수로. TS 수가 정확히 담지 못하거나 다른 꼴은 `none`.", "`parseInt` 대신 (NaN 없음).", "toInt(\"-42\")"),
    e(G, "toFloat", "n", "정수를 실수로. `int`에는 `-0`이 없어 `toFloat(0 * -1)`은 `0`이다(TS는 `-0`; `1.0 / …`·`Math.atan2`에서만 보이는 남은 차이).", "TS에는 정수·실수 구분이 없다.", "toFloat(3)"),
    e(G, "floatToInt", "x", "정수값인 실수를 정수로. 소수가 있거나 범위 밖이면 `none`.", "", "floatToInt(3.0)"),
    e(G, "intDiv", "a, b", "0 쪽으로 버리는 정수 나눗셈, TS `Math.trunc(a / b)`와 같은 값(2^53 위에서도). 0으로 나누면 실행 중 멈춤.", "`int / int`는 없다.", "intDiv(7, 2)"),
    e(G, "table", "name", "DB 표 이름. 변수에 `Table<T>`를 적고, `T`에는 `id: string`이 필요.", "", "table<Note>(\"notes\")"),
    e(G, "assertEqual", "actual, expected", "테스트: `equals`로 비교한 결과.", "", "assertEqual(1 + 1, 2)"),
    e(G, "assertTrue", "condition", "테스트: 조건이 참인지.", "", "assertTrue(1 < 2)"),
    e(G, "decreases", "measure", "재귀 함수 본문의 첫 문장으로만 쓴다: 자기 호출마다 1 이상 줄고 호출하는 자리에서 0 이상인 정수(`int` 매개변수·`.length`·정수의 `+`·`-`·상수배). 검증기가 줄어드는 인자를 스스로 찾지 못할 때 적는 표기이고 증명이 아니다(못 보이면 E405). 실행 때는 아무것도 하지 않는다. 쓰는 곳: `function merge(xs: int[], ys: int[], i: int, j: int): int[] { decreases(xs.length + ys.length - i - j); … }`", "TS에는 없다(Dafny의 `decreases`).", ""),
    // ---- string
    e(P(Str), "length", "int", "UTF-16 단위 수(`\"😀\".length`는 2). 위치(`slice`·`indexOf` …)와 같은 단위라 글을 자르고 찾을 때 쓴다. 사람이 보는 글자 수 제한(\"제목 1~200자\")에는 `str.len`.", "같음.", "\"😀\".length"),
    e(M(Str), "at", "i", "`i`번째(음수는 뒤에서) UTF-16 단위.", "`undefined` 대신 `Option`.", "\"abc\".at(-1)"),
    e(M(Str), "charAt", "i", "`i`번째 UTF-16 단위, 범위 밖은 `\"\"`.", UTF16, "\"abc\".charAt(1)"),
    e(M(Str), "codePointAt", "i", "`i` 위치의 코드 포인트.", "`undefined` 대신 `Option`.", "\"abc\".codePointAt(0)"),
    e(M(Str), "indexOf", "search", "처음 나오는 위치, 없으면 -1.", "시작 위치 인자 없음.", "\"banana\".indexOf(\"an\")"),
    e(M(Str), "lastIndexOf", "search", "마지막으로 나오는 위치, 없으면 -1.", "시작 위치 인자 없음.", "\"banana\".lastIndexOf(\"an\")"),
    e(M(Str), "includes", "search", "들어 있는지.", "시작 위치 인자 없음.", "\"banana\".includes(\"nan\")"),
    e(M(Str), "startsWith", "prefix", "앞이 같은지.", "시작 위치 인자 없음.", "\"banana\".startsWith(\"ba\")"),
    e(M(Str), "endsWith", "suffix", "뒤가 같은지.", "끝 위치 인자 없음.", "\"banana\".endsWith(\"na\")"),
    e(M(Str), "slice", "start, end", "`start` 이상 `end` 미만(음수는 뒤에서).", UTF16, "\"héllo\".slice(1, 3)"),
    e(M(Str), "substring", "start, end", "`slice`와 같되 음수는 0, 순서가 뒤바뀌면 바꿔 읽음.", UTF16, "\"héllo\".substring(3, 1)"),
    e(M(Str), "padStart", "length, fill", "앞을 채워 길이를 맞춤(기본 공백).", "", "\"5\".padStart(3, \"0\")"),
    e(M(Str), "padEnd", "length, fill", "뒤를 채워 길이를 맞춤(기본 공백).", "", "\"5\".padEnd(3, \"0\")"),
    e(M(Str), "repeat", "count", "`count`번 이어 붙임. 음수면 실행 중 멈춤(RangeError).", "", "\"ab\".repeat(3)"),
    e(M(Str), "concat", "parts", "이어 붙임.", "", "\"a\".concat(\"b\", \"c\")"),
    e(M(Str), "trim", "", "앞뒤 공백(JS의 공백 정의) 제거.", "", "\"  a \".trim()"),
    e(M(Str), "trimStart", "", "앞 공백 제거.", "", "\"  a \".trimStart()"),
    e(M(Str), "trimEnd", "", "뒤 공백 제거.", "", "\"  a \".trimEnd()"),
    e(M(Str), "toLowerCase", "", "소문자로(로케일 없음).", "", "\"ÀB\".toLowerCase()"),
    e(M(Str), "toUpperCase", "", "대문자로(로케일 없음, `ß` → `SS`).", "", "\"straße\".toUpperCase()"),
    e(M(Str), "split", "separator", "나누기. 구분자는 문자열이나 플래그 없는 정규식.", "개수 제한 인자 없음.", "\"a,b\".split(\",\")"),
    e(M(Str), "replace", "pattern, replacement", "처음 하나만 바꿈. `$&` 등 치환 패턴은 JS와 같음.", "패턴은 문자열만(정규식 없음).", "\"a-b-c\".replace(\"-\", \"+\")"),
    e(M(Str), "replaceAll", "pattern, replacement", "모두 바꿈.", "패턴은 문자열만.", "\"a-b-c\".replaceAll(\"-\", \"+\")"),
    e(M(Str), "toString", "", "같은 글.", "", "\"a\".toString()"),
    e(M(Regex), "test", "s", "글이 정규식과 맞는지. 정규식은 플래그 없는 리터럴(ECMAScript 문법).", "플래그 없음, `test`·`split`에만.", "/^[0-9]+$/.test(\"42\")"),
    e(N("str"), "len", "s", "코드 포인트 수(`str.len(\"😀\")`는 1). 사람이 보는 글자 수 제한·검사에 쓴다. 합쳐 그리는 글자(국기·피부색 이모지)는 여러 개로 센다.", "`s.length`(UTF-16)와 다른 이름. TS의 `[...s].length`.", "str.len(\"😀\")"),
    e(N("str"), "chars", "s", "코드 포인트 하나씩의 글 배열.", "`[...s]`에 해당.", "str.chars(\"héllo\")"),
    e(N("str"), "compare", "a, b", "UTF-16 단위 순서 비교(-1·0·1): TS의 `a < b`·`toSorted()`와 같은 순서.", "문자열 `<` 대신(같은 결과).", "str.compare(\"a\", \"b\")"),
    e(N("str"), "stripPrefix", "s, prefix", "앞이 `prefix`면 뗀 나머지.", "", "str.stripPrefix(\"/todos/7\", \"/todos/\")"),
    e(N("str"), "stripSuffix", "s, suffix", "뒤가 `suffix`면 뗀 나머지.", "", "str.stripSuffix(\"a.txt\", \".txt\")"),
    e(N("str"), "slice", "s, start, end", "코드 포인트 `start` 이상 `end` 미만(범위 밖은 잘라 맞춤).", "`s.slice`(UTF-16)와 다른 이름.", "str.slice(\"😀ab\", 1, 2)"),
    e(N("str"), "toFloat", "s", "`-1.5`, `2e3` 꼴의 글을 실수로.", "`parseFloat` 대신.", "str.toFloat(\"2.5\")"),
    e(N("str"), "fromInt", "n", "정수를 글로.", "", "str.fromInt(42)"),
    e(N("str"), "fromFloat", "x", "실수를 글로(JS와 같은 모양).", "", "str.fromFloat(0.5)"),
    // ---- array
    e(P(Arr), "length", "int", "길이.", "바꿀 수 없음.", "[1, 2].length"),
    e(M(Arr), "at", "i", "`i`번째(음수는 뒤에서).", "`undefined` 대신 `Option`.", "[1, 2, 3].at(-1)"),
    e(M(Arr), "map", "f", "각 값을 바꾼 새 배열. 콜백은 `(x, i)`.", "", "[1, 2].map((x, i) => x * i)"),
    e(M(Arr), "filter", "f", "조건에 맞는 값만.", "", "[1, 2, 3].filter((x) => x > 1)"),
    e(M(Arr), "some", "f", "하나라도 맞는지.", "", "[1, 2].some((x) => x > 1)"),
    e(M(Arr), "every", "f", "모두 맞는지.", "", "[1, 2].every((x) => x > 0)"),
    e(M(Arr), "find", "f", "처음 맞는 값.", "`undefined` 대신 `Option`.", "[1, 2, 3].find((x) => x > 1)"),
    e(M(Arr), "findLast", "f", "마지막으로 맞는 값.", "`undefined` 대신 `Option`.", "[1, 2, 3].findLast((x) => x > 1)"),
    e(M(Arr), "findIndex", "f", "처음 맞는 위치, 없으면 -1.", "", "[1, 2, 3].findIndex((x) => x > 1)"),
    e(M(Arr), "findLastIndex", "f", "마지막으로 맞는 위치, 없으면 -1.", "", "[1, 2, 3].findLastIndex((x) => x > 1)"),
    e(M(Arr), "reduce", "f, initial", "앞에서부터 모으기.", "처음값 필수.", "[1, 2, 3].reduce((acc, x) => acc + x, 0)"),
    e(M(Arr), "reduceRight", "f, initial", "뒤에서부터 모으기.", "처음값 필수.", "[\"a\", \"b\"].reduceRight((acc, x) => acc + x, \"\")"),
    e(M(Arr), "includes", "value", "들어 있는지(기본값 배열만).", "시작 위치 인자 없음.", "[1, 2].includes(2)"),
    e(M(Arr), "indexOf", "value", "처음 위치, 없으면 -1(기본값 배열만).", "시작 위치 인자 없음.", "[1, 2, 1].indexOf(1)"),
    e(M(Arr), "lastIndexOf", "value", "마지막 위치, 없으면 -1(기본값 배열만).", "시작 위치 인자 없음.", "[1, 2, 1].lastIndexOf(1)"),
    e(M(Arr), "join", "separator", "이어 붙인 글(기본 `,`). `string[]`에만.", "수 배열은 먼저 `map`으로 글로.", "[\"a\", \"b\"].join(\"-\")"),
    e(M(Arr), "slice", "start, end", "`start` 이상 `end` 미만의 새 배열(음수는 뒤에서).", "", "[1, 2, 3].slice(1)"),
    e(M(Arr), "concat", "arrays", "이어 붙인 새 배열.", "배열 인자만.", "[1].concat([2], [3, 4])"),
    e(M(ArrArr), "flat", "", "한 단계 펼친 새 배열(`T[][]`에만).", "깊이 인자 없음.", "[[1], [2, 3]].flat()"),
    e(M(Arr), "flatMap", "f", "`map` 뒤 한 단계 펼침. `f`는 배열을 돌려줌.", "", "[1, 2].flatMap((x) => [x, x])"),
    e(M(Arr), "toSorted", "compare", "정렬한 새 배열(안정 정렬). 비교 함수 없이는 `string[]`만(UTF-16 순서).", "`sort()`와 같되 원본 그대로(새 배열).", "[3, 1, 2].toSorted((a, b) => a - b)"),
    e(M(Arr), "toReversed", "", "뒤집은 새 배열.", "`reverse()` 대신.", "[1, 2, 3].toReversed()"),
    e(M(Arr), "toSpliced", "start, deleteCount, items", "`start`에서 `deleteCount`개를 빼고 `items`를 넣은 새 배열.", "`splice()` 대신.", "[1, 2, 3].toSpliced(1, 1, 9)"),
    e(M(Arr), "with", "index, value", "`index` 칸만 바꾼 새 배열. 범위 밖이면 실행 중 멈춤(RangeError).", "원본은 그대로(`xs[i] = v`는 그 변수를 바꿈).", "[1, 2, 3].with(0, 9)"),
    e(N("list"), "map", "xs, f", "`xs.map`의 이름공간 꼴(콜백 인자 하나).", "", "list.map([1, 2], (x) => x + 1)"),
    e(N("list"), "filter", "xs, f", "`xs.filter`의 이름공간 꼴.", "", "list.filter([1, 2], (x) => x > 1)"),
    e(N("list"), "fold", "xs, initial, f", "앞에서부터 모으기.", "", "list.fold([1, 2], 0, (acc, x) => acc + x)"),
    e(N("list"), "get", "xs, i", "`i`번째 값(범위 밖은 `none`). `xs[i]`와 같음.", "", "list.get([1, 2], 5)"),
    e(N("list"), "set", "xs, i, value", "`i` 칸을 바꾼 새 배열(범위 밖은 `none`).", "원본은 그대로, 범위 밖에서 멈추지 않음.", "list.set([1, 2], 0, 9)"),
    // ---- map
    e(P(Map), "size", "int", "항목 수.", "", "map.empty<string, int>().size"),
    e(M(Map), "get", "key", "키의 값.", "`undefined` 대신 `Option`.", "map.set(map.empty<string, int>(), \"a\", 1).get(\"a\")"),
    e(M(Map), "has", "key", "키가 있는지.", "", "map.empty<string, int>().has(\"a\")"),
    e(N("map"), "empty", "", "빈 Map. 키는 `string`이나 `int`.", "`new Map<K, V>()`와 같음.", "map.empty<string, int>()"),
    e(N("map"), "set", "m, key, value", "항목을 넣거나 바꾼 새 Map(넣은 순서 유지).", "원본은 그대로(바꾸려면 지역 변수에 문장 `m.set(k, v)`).", "map.set(map.empty<string, int>(), \"a\", 1)"),
    e(N("map"), "get", "m, key", "키의 값.", "", "map.get(map.empty<string, int>(), \"a\")"),
    e(N("map"), "keys", "m", "키 배열(넣은 순서).", "반복자 대신 배열.", "map.keys(map.empty<string, int>())"),
    e(N("map"), "values", "m", "값 배열(넣은 순서).", "반복자 대신 배열.", "map.values(map.empty<string, int>())"),
    e(N("map"), "map", "m, f", "값을 바꾼 새 Map.", "", "map.map(map.empty<string, int>(), (k, v) => v + 1)"),
    e(N("map"), "filter", "m, f", "조건에 맞는 항목만(지우기도 이것으로).", "`m.delete` 대신.", "map.filter(map.empty<string, int>(), (k, v) => k !== \"a\")"),
    e(N("map"), "fold", "m, initial, f", "넣은 순서로 모으기.", "", "map.fold(map.empty<string, int>(), 0, (acc, k, v) => acc + v)"),
    // ---- numbers
    e(M(Int), "toString", "", "정수를 글로.", "진법 인자 없음.", "(42).toString()"),
    e(M(Float), "toString", "", "실수를 글로(JS와 같은 모양).", "진법 인자 없음.", "(0.1 + 0.2).toString()"),
    e(M(Float), "toFixed", "digits", "소수 `digits`자리 글(0~100, 정확한 10진 값으로 반올림).", "", "(1.005).toFixed(2)"),
    e(N("Math"), "abs", "x", "절댓값. `int`면 `int`, `float`면 `float`.", "", "Math.abs(-3)"),
    e(N("Math"), "sign", "x", "부호(-1·0·1). `int`면 `int`, `float`면 `float`.", "", "Math.sign(-3)"),
    e(N("Math"), "min", "values", "가장 작은 값(1개 이상, 모두 `int`이거나 모두 `float`).", "인자 0개는 안 됨.", "Math.min(3, 1, 2)"),
    e(N("Math"), "max", "values", "가장 큰 값(1개 이상).", "인자 0개는 안 됨.", "Math.max(3, 1, 2)"),
    e(N("Math"), "pow", "x, y", "거듭제곱(JS의 NaN·무한대 규칙).", "", "Math.pow(2.0, 10.0)"),
    e(N("Math"), "atan2", "y, x", "아크탄젠트(두 인자).", "", "Math.atan2(1.0, 1.0)"),
    e(N("Math"), "hypot", "values", "제곱합의 제곱근.", "", "Math.hypot(3.0, 4.0)"),
    e(N("Number"), "isInteger", "x", "정수값인 실수인지.", "", "Number.isInteger(2.0)"),
    e(N("Number"), "isSafeInteger", "x", "±(2^53−1) 안의 정수값인지.", "", "Number.isSafeInteger(9007199254740991.0)"),
    e(N("Number"), "isFinite", "x", "유한한지.", "", "Number.isFinite(1.0)"),
    e(N("Number"), "isNaN", "x", "NaN인지.", "", "Number.isNaN(Number.NaN)"),
    // ---- decimal
    e(N("dec"), "parse", "s", "정확한 소수 글을 `decimal`로.", "TS에는 없음.", "dec.parse(\"19.99\")"),
    e(N("dec"), "lit", "s", "리터럴 글로 만드는 `decimal`.", "TS에는 없음.", "dec.lit(\"1.50\")"),
    e(N("dec"), "fromInt", "n", "정수를 `decimal`로.", "", "dec.fromInt(3)"),
    e(N("dec"), "add", "a, b", "더하기.", "`+`는 쓰지 않는다.", "dec.add(dec.lit(\"0.1\"), dec.lit(\"0.2\"))"),
    e(N("dec"), "sub", "a, b", "빼기.", "", "dec.sub(dec.lit(\"1\"), dec.lit(\"0.5\"))"),
    e(N("dec"), "mul", "a, b", "곱하기.", "", "dec.mul(dec.lit(\"1.5\"), dec.fromInt(2))"),
    e(N("dec"), "round", "d, places", "소수 `places`자리(0~38)로 반올림: 반은 0에서 먼 쪽(2.345 → 2.35, -2.345 → -2.35). 자리가 더 많으면 0을 붙인다. `dec.mul`은 자리가 더해지므로 곱셈을 되풀이할 때 쓴다(38자리를 넘으면 실행 중 멈춤).", "TS에는 decimal이 없다.", "dec.round(dec.mul(dec.lit(\"19.99\"), dec.lit(\"0.075\")), 2)"),
    e(N("dec"), "cmp", "a, b", "비교(-1·0·1).", "`<`는 쓰지 않는다.", "dec.cmp(dec.lit(\"1\"), dec.lit(\"2\"))"),
    e(N("dec"), "toString", "d", "글로(소수 자리 유지).", "", "dec.toString(dec.lit(\"1.50\"))"),
    // ---- json
    e(N("json"), "parse", "text", "JSON 글을 `Json` 값으로.", "`JSON.parse`의 예외 대신 `Result`.", "json.parse(\"[1, 2]\")"),
    e(N("json"), "stringify", "value", "`Json` 값을 JSON 글로.", "`JSON.stringify` 대신.", "json.stringify(json.encode(1))"),
    e(N("json"), "encode", "value", "아무 값(레코드·배열·Map…)을 `Json`으로. `decimal`은 문자열. 레코드 필드는 **이름 순**(`{ id, title, done }` → `{\"done\":…,\"id\":…,\"title\":…}`): 레코드 타입에는 필드 순서가 없어서(같은 필드면 같은 타입) 늘 같은 글이 나오게 정한 규칙이다. `Map`과 `json.parse`로 읽은 객체는 넣은 순서(JS와 같음).", "`JSON.stringify`는 객체를 만든 순서라 다르다 — 그래서 이름이 `json.encode`.", "json.encode({ id: \"a\", done: false })"),
    e(N("json"), "decode", "text", "JSON 글을 타입 `T`의 값으로 읽고 검사(`json.decode<T>(text)`). 맞지 않으면 어디가 왜 틀렸는지(`$.items[2].title: expected a string, got a number`). 없는 `Option` 필드와 `null`은 없음, 모르는 필드는 무시, `decimal`은 문자열이나 수. 리터럴 타입(`\"home\" | \"work\"`)도 검사.", "`JSON.parse(text) as T`의 검사 없는 단언 대신.", "json.decode<Note>(\"{\\\"id\\\": \\\"n1\\\", \\\"text\\\": \\\"hi\\\"}\")"),
    e(N("json"), "get", "value, key", "객체의 필드.", "", "json.get(json.encode({ a: 1 }), \"a\")"),
    // ---- http
    e(N("http"), "match", "req, method, pattern", "메서드가 같고 `:이름`이 아닌 조각이 모두 같으면 `:이름` 조각들을 필드로 하는 레코드(퍼센트 디코딩). 패턴은 문자열 리터럴이고 결과 타입은 패턴에서 나온다: `\"/todos/:id\"` → `Option<{ id: string }>`, 그래서 `m.value.id`. 서버 진입점은 `export function handle(req: HttpRequest, …능력): HttpResponse`.", "Express식 라우터 대신 함수 하나.", "http.match({ method: \"GET\", path: \"/todos/7\", query: map.empty<string, string>(), headers: map.empty<string, string>(), body: \"\" }, \"GET\", \"/todos/:id\")"),
    e(N("http"), "json", "status, value", "`Json` 값을 본문으로 하는 응답(`content-type: application/json`). 헤더를 더하려면 `{ ...res, headers: map.set(res.headers, \"location\", url) }`.", "웹 표준 `Response.json(value, { status })` 대신.", "http.json(201, json.encode({ id: \"n1\" }))"),
    e(N("http"), "text", "status, text", "글 본문 응답(`content-type: text/plain; charset=utf-8`).", "`new Response(text, { status })` 대신.", "http.text(200, \"pong\")"),
    e(N("http"), "empty", "status", "본문·헤더 없는 응답(`204 No Content` 등).", "`new Response(null, { status })` 대신.", "http.empty(204)"),
    // ---- capabilities
    e(C(Cap::Fs), "readText", "path", "작업 폴더 안 파일 읽기.", "전역 `fs` 대신 능력 매개변수.", "fs.readText(\"notes.txt\")"),
    e(C(Cap::Fs), "writeText", "path, text", "파일 쓰기(폴더는 만듦). 쓴 글자 수.", "", "fs.writeText(\"out/a.txt\", \"hi\")"),
    e(C(Cap::Fs), "listFiles", "dir", "아래 모든 파일의 `/` 구분 상대 경로(코드 포인트 순).", "", "fs.listFiles(\"docs\")"),
    e(C(Cap::Db), "get", "table, id", "id로 행 하나.", "", "db.get(notes, \"n1\")"),
    e(C(Cap::Db), "all", "table", "모든 행(id 순).", "", "db.all(notes)"),
    e(C(Cap::Db), "insert", "table, row", "행 넣기. 같은 id가 있으면 `DUPLICATE_ID`.", "", "db.insert(notes, { id: \"n1\", text: \"hi\" })"),
    e(C(Cap::Db), "update", "table, row", "행 바꾸기. 없으면 `NOT_FOUND`.", "", "db.update(notes, { id: \"n1\", text: \"bye\" })"),
    e(C(Cap::Db), "delete", "table, id", "id로 행 하나 지우기. 지운 행, 없으면 `NOT_FOUND`.", "", "db.delete(notes, \"n1\")"),
    e(C(Cap::Db), "findBy", "table, field, value", "`field`가 `value`와 같은 행들(id 순). 필드 이름은 리터럴, 기본값 필드만, 값 타입은 검증기가 확인. SQL에는 묶은 매개변수로만 들어간다.", "", "db.findBy(notes, \"text\", \"hi\")"),
    e(C(Cap::Rand), "uuid", "", "무작위 UUID v4.", "`crypto.randomUUID()` 대신 능력.", "rand.uuid()"),
    e(C(Cap::Rand), "uuidV7", "clock", "시각이 앞에 오는 UUID 버전 7(RFC 9562). 나중에 만든 것이 글 순서로도 뒤라, DB 행을 id 순으로 읽으면 만든 순서(같은 밀리초 안에서도 차례를 지킴).", "`crypto.randomUUID()`(v4, 전역) 대신 능력; 시각은 받은 `clock`에서.", "rand.uuidV7(clock)"),
    e(C(Cap::Log), "info", "message", "stderr에 한 줄 `info: message`. 문장으로 쓴다(돌려주는 0은 쓰지 않음).", "전역 `console.info` 대신 능력.", "log.info(\"started\")"),
    e(C(Cap::Log), "warn", "message", "stderr에 한 줄 `warn: message`.", "`console.warn` 대신.", "log.warn(\"slow\")"),
    e(C(Cap::Log), "error", "message", "stderr에 한 줄 `error: message`.", "`console.error` 대신.", "log.error(\"failed\")"),
    e(C(Cap::Clock), "nowMs", "", "1970년부터의 밀리초.", "`Date.now()` 대신 능력.", "clock.nowMs()"),
    e(C(Cap::Workers), "start", "f", "맨 위 함수 `f(msg: In, …능력): Out`를 자기 스레드에서 메시지마다 부르는 워커 `Worker<In, Out>`. `f`가 쓰는 능력은 여기에 함께 넘긴다. 메시지·답은 데이터 타입만(값을 복사해 넘기므로).", "`new Worker(\"file.js\")` 대신; 공유 메모리 없음.", "workers.start(square)"),
    e(C(Cap::Workers), "postMessage", "worker, msg", "`msg`를 복사해 워커에 보내고 바로 돌아온다(값 0).", "웹 `worker.postMessage(msg)`와 같은 뜻(구조적 복제).", "workers.postMessage(w, 7)"),
    e(C(Cap::Workers), "receive", "worker", "아직 받지 않은 가장 오래된 메시지의 답(보낸 순서). 기다릴 메시지가 없거나 워커가 멈췄으면 `err`.", "`onmessage` 콜백 대신 기다려 받기.", "workers.receive(w)"),
    e(C(Cap::Net), "get", "url", "HTTP GET 하나(리다이렉트 따라감, 10초 제한). 404 등도 `ok`.", "`fetch` 대신 능력, 동기.", "net.get(\"https://example.com\")"),
];

/// One-line descriptions of `Math.f(x: float): float` (names from `stdlib::MATH_F1`).
fn math_f1_doc(name: &str) -> &'static str {
    match name {
        "floor" => "내림.",
        "ceil" => "올림.",
        "round" => "반올림(JS 규칙: `-2.5` → `-2`).",
        "trunc" => "소수 버림.",
        "fround" => "가장 가까운 32비트 실수.",
        "sqrt" => "제곱근.",
        "cbrt" => "세제곱근.",
        "exp" => "e의 거듭제곱.",
        "expm1" => "`exp(x) - 1`.",
        "log" => "자연로그.",
        "log10" => "상용로그.",
        "log1p" => "`log(1 + x)`.",
        "log2" => "밑이 2인 로그.",
        _ => "삼각·쌍곡 함수(끝자리는 근삿값, 명세가 허용).",
    }
}

/// One-line descriptions of the std types.
fn type_doc(name: &str) -> (&'static str, &'static str) {
    match name {
        "Option" => (
            "{ kind: \"some\"; value: T } | { kind: \"none\" }",
            "없을 수 있는 값. `if (o.kind === \"some\")` 안에서 `o.value`.",
        ),
        "Result" => ("{ kind: \"ok\"; value: T } | { kind: \"err\"; error: E }", "실패할 수 있는 결과. 버리면 오류."),
        "Table" => ("Table<T>", "DB 표(`table<T>(name)`). `T`에는 `id: string`이 필요."),
        "Worker" => ("Worker<In, Out>", "워커(`workers.start`로만 생김): `In`을 받아 `Out`으로 답한다."),
        "Json" => ("", "JSON 값."),
        "Cli" => ("", "`main`이 받는 명령줄 인자와 `--이름 값` 플래그."),
        "Exit" => ("", "`main`이 돌려주는 종료 코드와 출력."),
        "Check" => ("", "`assertEqual`·`assertTrue`의 결과."),
        "FsError" => ("", "`fs` 오류."),
        "DbError" => ("", "`db` 오류."),
        "NetError" => ("", "`net` 오류."),
        "NetResponse" => ("", "`net.get`의 응답(본문은 UTF-8)."),
        "HttpRequest" => ("", "HTTP 요청(`handle`의 인자). `headers`의 이름은 소문자, 같은 이름이 여럿이면 `, `로 이어 붙임."),
        "HttpResponse" => ("", "HTTP 응답(`handle`의 결과): 웹 표준 `Response`처럼 `status`·`headers`·`body`(글). `http.json`·`http.text`·`http.empty`로 만든다."),
        _ => ("", ""),
    }
}

/// Every entry, with the generated `Math` and constant entries.
fn all_entries() -> Vec<Entry> {
    let mut out: Vec<Entry> = ENTRIES.to_vec();
    for f in stdlib::MATH_F1 {
        out.push(e(N("Math"), f, "x", math_f1_doc(f), "", ""));
    }
    for (ns, names) in [
        ("Math", &["E", "LN10", "LN2", "LOG10E", "LOG2E", "PI", "SQRT1_2", "SQRT2"][..]),
        (
            "Number",
            &[
                "EPSILON",
                "MAX_SAFE_INTEGER",
                "MAX_VALUE",
                "MIN_SAFE_INTEGER",
                "MIN_VALUE",
                "NEGATIVE_INFINITY",
                "NaN",
                "POSITIVE_INFINITY",
            ][..],
        ),
    ] {
        for n in names {
            out.push(e(K(ns), n, "", "상수.", "", ""));
        }
    }
    out
}

/// The page an entry belongs to.
fn page_of(at: At) -> &'static str {
    match at {
        At::Global => "globals",
        At::Ns("str") | At::Method(Recv::Str | Recv::Regex) | At::Prop(Recv::Str) => "string",
        At::Ns("list") | At::Method(Recv::Arr | Recv::ArrArr) | At::Prop(Recv::Arr) => "array",
        At::Ns("map") | At::Method(Recv::Map) | At::Prop(Recv::Map) => "map",
        At::Ns("dec") => "decimal",
        At::Ns("json") => "json",
        At::Ns("http") => "http",
        At::Cap(_) => "capabilities",
        _ => "number",
    }
}

/// The checker's signature of an entry (`None`: the name does not exist — a reference bug).
pub fn sig_of(x: &Entry) -> Option<Sig> {
    match x.at {
        At::Global => stdlib::global_fn(x.name),
        At::Ns(ns) => stdlib::ns_fn(ns, x.name),
        At::Method(r) => stdlib::method(&r.ty(), x.name),
        At::Cap(c) => stdlib::method(&Ty::Cap(c), x.name),
        At::Const(_) | At::Prop(_) => None,
    }
}

/// Type variable names: array methods already use `T` for the element type.
fn var_names(at: At) -> &'static [&'static str] {
    match at {
        At::Method(Recv::Arr | Recv::ArrArr) => &["U", "V", "W"],
        At::Ns("map") => &["K", "V", "U"],
        _ => &["T", "U", "V"],
    }
}

fn show(t: &Ty, vars: &[&str]) -> String {
    let mut s = t.show();
    for (i, v) in vars.iter().enumerate() {
        s = s.replace(&format!("T{i}"), v);
    }
    s
}

fn receiver(at: At) -> String {
    match at {
        At::Global => String::new(),
        At::Ns(ns) | At::Const(ns) => format!("{ns}."),
        At::Method(r) | At::Prop(r) => format!("{}.", r.var()),
        At::Cap(c) => format!("{}.", c.name().to_lowercase()),
    }
}

/// `name<T>(a: A, b?: B, ...c: C[]): R` for one entry.
pub fn signature(x: &Entry) -> Result<String, String> {
    let head = format!("{}{}", receiver(x.at), x.name);
    match x.at {
        At::Prop(_) => return Ok(format!("{head}: {}", x.params)),
        At::Const(ns) => {
            let t = stdlib::ns_const(ns, x.name).ok_or_else(|| format!("{head}: 없는 상수"))?;
            return Ok(format!("{head}: {}", t.show()));
        }
        _ => {}
    }
    let sig = sig_of(x).ok_or_else(|| format!("{head}: 표준 함수 정의에 없습니다"))?;
    let names: Vec<&str> = if x.params.is_empty() { Vec::new() } else { x.params.split(", ").collect() };
    if names.len() != sig.params.len() {
        return Err(format!("{head}: 매개변수 이름 {}개, 정의는 {}개", names.len(), sig.params.len()));
    }
    let vars = var_names(x.at);
    let k = sig.params.len();
    let ps: Vec<String> = names
        .iter()
        .zip(&sig.params)
        .enumerate()
        .map(|(i, (n, t))| {
            if sig.rest && i + 1 == k {
                let t = show(t, vars);
                let t = if t.contains(' ') { format!("({t})[]") } else { format!("{t}[]") };
                format!("...{n}: {t}")
            } else if i >= sig.min {
                format!("{n}?: {}", show(t, vars))
            } else {
                format!("{n}: {}", show(t, vars))
            }
        })
        .collect();
    let generics = if sig.vars > 0 { format!("<{}>", vars[..sig.vars as usize].join(", ")) } else { String::new() };
    let ret = match head.as_str() {
        // the record comes from the pattern's `:name` segments
        "http.match" => "Option<{ 이름: string, … }>".to_string(),
        _ => show(&sig.ret, vars),
    };
    Ok(format!("{head}{generics}({}): {ret}", ps.join(", ")))
}

/// A program in which every example is checked: capabilities and a `notes` table are in scope.
pub fn example_program(example: &str) -> String {
    format!(
        "type Note = {{ id: string; text: string }};\n\
         function square(n: int): int {{\n  return n * n;\n}}\n\
         export function ex(fs: Fs, db: Db, net: Net, rand: Rand, clock: Clock, log: Log, workers: Workers): int {{\n  \
         const notes: Table<Note> = table(\"notes\");\n  const w = workers.start(square);\n  const v = {example};\n  return 0;\n}}\n"
    )
}

pub const PAGES: &[(&str, &str, &str)] = &[
    ("globals", "전역 함수", "import 없이 이름으로 부르는 함수."),
    ("string", "문자열", "문자열 메서드(위치·길이는 TS와 같은 UTF-16 단위), 정규식, 코드 포인트 단위의 `str.*`."),
    ("array", "배열", "배열 메서드와 `list.*`. 지역 변수에서는 문장 `xs.push(…)`·`unshift`·`pop()`·`shift()`·`splice`·`sort(cmp)`·`reverse()`·`xs[i] = v`도 쓴다(바뀌는 것은 그 변수 하나, `../builtins.md`)."),
    ("map", "Map", "`Map<K, V>`(K는 `string`·`int`, 넣은 순서 유지)와 `map.*`. 지역 변수에서는 `new Map<K, V>()`·`new Map(m)`(복사)과 문장 `m.set(k, v)`·`m.delete(k)`·`m.clear()`도 쓴다(바뀌는 것은 그 변수 하나, `../builtins.md`)."),
    ("number", "수", "`int`·`float` 메서드, `Math`, `Number`."),
    ("decimal", "decimal", "정확한 소수 `decimal`과 `dec.*`."),
    ("json", "JSON", "`Json` 값과 `json.*`."),
    ("http", "HTTP", "HTTP 서버 진입점 `handle`과 `http.*`. `marmot run f.marmot.ts --port 8080 --db 파일`."),
    ("capabilities", "능력", "부작용은 함수가 매개변수로 받은 능력 값으로만 한다(`fs: Fs`, `db: Db`, `net: Net`, `rand: Rand`, `clock: Clock`, `log: Log`, `ffi: Ffi`, `workers: Workers`). `ffi: Ffi`는 메서드가 없고 `declare function`으로 선언한 C 함수에 첫 인자로 넘긴다."),
    ("types", "표준 타입", "import 없이 쓰는 타입."),
];

const NOTE: &str = "> 이 파일은 `marmot doc`이 컴파일러의 표준 함수 정의(`crates/marmot/src/std.rs`, `reference.rs`)에서 만든다. 손으로 고치지 않는다.\n";

fn code_span(s: &str) -> String {
    if s.contains('`') {
        format!("`` {s} ``")
    } else {
        format!("`{s}`")
    }
}

/// The reference pages: (file name, markdown). `Err` lists names that do not resolve.
pub fn pages() -> Result<Vec<(String, String)>, String> {
    let entries = all_entries();
    let mut errors = Vec::new();
    let mut out = Vec::new();
    for (page, title, intro) in PAGES {
        let mut md = format!("# {title}\n\n{NOTE}\n{intro}\n");
        if *page == "types" {
            for name in stdlib::STD_TYPE_NAMES {
                let (def, doc) = type_doc(name);
                let def = match stdlib::std_type(name) {
                    Some(t) => t.show(),
                    None => def.to_string(),
                };
                let lhs = match *name {
                    "Option" => "Option<T>",
                    "Result" => "Result<T, E>",
                    _ => name,
                };
                let line = if def == lhs { lhs.to_string() } else { format!("type {lhs} = {def}") };
                md.push_str(&format!("\n## {name}\n\n```ts\n{line}\n```\n\n{doc}\n"));
            }
            out.push((format!("{page}.md"), md));
            continue;
        }
        for x in entries.iter().filter(|x| page_of(x.at) == *page) {
            let sig = match signature(x) {
                Ok(s) => s,
                Err(e) => {
                    errors.push(e);
                    continue;
                }
            };
            md.push_str(&format!("\n## {}{}\n\n```ts\n{sig}\n```\n\n{}\n", receiver(x.at), x.name, x.doc));
            if !x.ts.is_empty() {
                md.push_str(&format!("\n- TS와 다른 점: {}\n", x.ts));
            }
            if !x.example.is_empty() {
                md.push_str(&format!("{}- 예: {}\n", if x.ts.is_empty() { "\n" } else { "" }, code_span(x.example)));
            }
        }
        out.push((format!("{page}.md"), md));
    }
    let mut summary = format!("# 요약\n\n{NOTE}\n- [API 레퍼런스](README.md)\n");
    let mut readme = format!(
        "# API 레퍼런스\n\n{NOTE}\n표준 함수·메서드·능력·타입의 시그니처, 한 줄 설명, TS와 다른 점, 예. \
         지원·금지·제외 상태와 대안은 [TS 내장 함수 표](../builtins.md), 언어 규칙은 [규칙 한 장 요약](../marmot-rules.md).\n\n"
    );
    for (page, title, intro) in PAGES {
        summary.push_str(&format!("  - [{title}]({page}.md)\n"));
        readme.push_str(&format!("- [{title}]({page}.md) — {intro}\n"));
    }
    out.push(("SUMMARY.md".into(), summary));
    out.push(("README.md".into(), readme));
    if errors.is_empty() {
        Ok(out)
    } else {
        Err(errors.join("\n"))
    }
}

/// Every example with its entry name, for the verifier test.
pub fn examples() -> Vec<(String, String)> {
    all_entries()
        .iter()
        .filter(|x| !x.example.is_empty())
        .map(|x| (format!("{}{}", receiver(x.at), x.name), x.example.to_string()))
        .collect()
}
