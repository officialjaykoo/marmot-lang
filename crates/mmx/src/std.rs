//! Standard library surface: std types, global functions, namespace functions, methods.
//! Must match `docs/marmot-rules.md` section 4–6 and the TS runtime `std/ts/rt.ts`.

use crate::ir::{Cap, Ty};

/// A (possibly generic) signature. `Ty::Var(i)` for `i < vars` are its type parameters.
#[derive(Clone, Debug)]
pub struct Sig {
    pub vars: u32,
    pub params: Vec<Ty>,
    pub ret: Ty,
}

fn sig(vars: u32, params: Vec<Ty>, ret: Ty) -> Option<Sig> {
    Some(Sig { vars, params, ret })
}

fn v(i: u32) -> Ty {
    Ty::Var(i)
}

pub const NAMESPACES: &[&str] = &["dec", "http", "json", "list", "map", "str"];

pub const STD_TYPE_NAMES: &[&str] = &[
    "Check",
    "Cli",
    "DbError",
    "Exit",
    "FsError",
    "HttpRequest",
    "HttpResponse",
    "Json",
    "NetError",
    "NetResponse",
    "Option",
    "Result",
    "Table",
];

/// Definitions of std type aliases (expanded by the checker like user aliases).
pub fn std_type(name: &str) -> Option<Ty> {
    let rec = |fs: Vec<(&str, Ty)>| Ty::record(fs.into_iter().map(|(n, t)| (n.to_string(), t)).collect());
    Some(match name {
        "Json" => Ty::union(vec![
            rec(vec![("kind", Ty::lit("null"))]),
            rec(vec![("kind", Ty::lit("bool")), ("value", Ty::Bool)]),
            rec(vec![("kind", Ty::lit("number")), ("value", Ty::Float)]),
            rec(vec![("kind", Ty::lit("string")), ("value", Ty::Str)]),
            rec(vec![("kind", Ty::lit("array")), ("items", Ty::arr(Ty::named("Json")))]),
            rec(vec![("kind", Ty::lit("object")), ("fields", Ty::map(Ty::Str, Ty::named("Json")))]),
        ]),
        "FsError" => {
            Ty::union(vec![Ty::lit("NOT_FOUND"), Ty::lit("NOT_A_DIR"), Ty::lit("OUTSIDE_ROOT"), Ty::lit("IO_ERROR")])
        }
        "DbError" => Ty::union(vec![Ty::lit("DUPLICATE_ID"), Ty::lit("NOT_FOUND")]),
        "NetError" => Ty::union(vec![Ty::lit("INVALID_URL"), Ty::lit("NETWORK_ERROR"), Ty::lit("TIMEOUT")]),
        "NetResponse" => rec(vec![("status", Ty::Int), ("body", Ty::Str)]),
        "Cli" => rec(vec![("args", Ty::arr(Ty::Str)), ("flags", Ty::map(Ty::Str, Ty::Str))]),
        "Check" => rec(vec![("ok", Ty::Bool), ("message", Ty::Str), ("at", Ty::Str)]),
        "Exit" => rec(vec![("code", Ty::Int), ("stdout", Ty::Str), ("stderr", Ty::Str)]),
        "HttpRequest" => {
            rec(vec![("method", Ty::Str), ("path", Ty::Str), ("query", Ty::map(Ty::Str, Ty::Str)), ("body", Ty::Str)])
        }
        "HttpResponse" => rec(vec![("status", Ty::Int), ("body", Ty::named("Json"))]),
        _ => return None,
    })
}

/// Global functions callable by plain name.
pub fn global_fn(name: &str) -> Option<Sig> {
    match name {
        "some" => sig(1, vec![v(0)], Ty::opt(v(0))),
        "none" => sig(1, vec![], Ty::opt(v(0))),
        "ok" => sig(2, vec![v(0)], Ty::res(v(0), v(1))),
        "err" => sig(2, vec![v(1)], Ty::res(v(0), v(1))),
        "unwrapOr" => sig(1, vec![Ty::opt(v(0)), v(0)], v(0)),
        "equals" => sig(1, vec![v(0), v(0)], Ty::Bool),
        "range" => sig(0, vec![Ty::Int, Ty::Int], Ty::arr(Ty::Int)),
        "toInt" => sig(0, vec![Ty::Str], Ty::opt(Ty::Int)),
        "toFloat" => sig(0, vec![Ty::Int], Ty::Float),
        "floatToInt" => sig(0, vec![Ty::Float], Ty::opt(Ty::Int)),
        "intDiv" => sig(0, vec![Ty::Int, Ty::Int], Ty::Int),
        "table" => sig(1, vec![Ty::Str], Ty::Table(Box::new(v(0)))),
        "assertEqual" => sig(1, vec![v(0), v(0)], Ty::named("Check")),
        "assertTrue" => sig(0, vec![Ty::Bool], Ty::named("Check")),
        _ => None,
    }
}

/// `ns.name(...)` functions.
pub fn ns_fn(ns: &str, name: &str) -> Option<Sig> {
    let dec2 = || sig(0, vec![Ty::Decimal, Ty::Decimal], Ty::Decimal);
    match (ns, name) {
        ("str", "len") => sig(0, vec![Ty::Str], Ty::Int),
        ("str", "chars") => sig(0, vec![Ty::Str], Ty::arr(Ty::Str)),
        ("str", "compare") => sig(0, vec![Ty::Str, Ty::Str], Ty::Int),
        ("str", "stripPrefix") | ("str", "stripSuffix") => sig(0, vec![Ty::Str, Ty::Str], Ty::opt(Ty::Str)),
        ("str", "slice") => sig(0, vec![Ty::Str, Ty::Int, Ty::Int], Ty::Str),
        ("str", "toFloat") => sig(0, vec![Ty::Str], Ty::opt(Ty::Float)),
        ("str", "fromInt") => sig(0, vec![Ty::Int], Ty::Str),
        ("str", "fromFloat") => sig(0, vec![Ty::Float], Ty::Str),
        ("list", "map") => sig(2, vec![Ty::arr(v(0)), Ty::fun(vec![v(0)], v(1))], Ty::arr(v(1))),
        ("list", "filter") => sig(1, vec![Ty::arr(v(0)), Ty::fun(vec![v(0)], Ty::Bool)], Ty::arr(v(0))),
        ("list", "fold") => sig(2, vec![Ty::arr(v(0)), v(1), Ty::fun(vec![v(1), v(0)], v(1))], v(1)),
        ("list", "get") => sig(1, vec![Ty::arr(v(0)), Ty::Int], Ty::opt(v(0))),
        ("list", "set") => sig(1, vec![Ty::arr(v(0)), Ty::Int, v(0)], Ty::opt(Ty::arr(v(0)))),
        ("dec", "parse") => sig(0, vec![Ty::Str], Ty::opt(Ty::Decimal)),
        ("dec", "lit") => sig(0, vec![Ty::Str], Ty::Decimal),
        ("dec", "fromInt") => sig(0, vec![Ty::Int], Ty::Decimal),
        ("dec", "add") | ("dec", "sub") | ("dec", "mul") => dec2(),
        ("dec", "cmp") => sig(0, vec![Ty::Decimal, Ty::Decimal], Ty::Int),
        ("dec", "toString") => sig(0, vec![Ty::Decimal], Ty::Str),
        ("map", "empty") => sig(2, vec![], Ty::map(v(0), v(1))),
        ("map", "set") => sig(2, vec![Ty::map(v(0), v(1)), v(0), v(1)], Ty::map(v(0), v(1))),
        ("map", "keys") => sig(2, vec![Ty::map(v(0), v(1))], Ty::arr(v(0))),
        ("map", "values") => sig(2, vec![Ty::map(v(0), v(1))], Ty::arr(v(1))),
        ("map", "get") => sig(2, vec![Ty::map(v(0), v(1)), v(0)], Ty::opt(v(1))),
        ("map", "filter") => {
            sig(2, vec![Ty::map(v(0), v(1)), Ty::fun(vec![v(0), v(1)], Ty::Bool)], Ty::map(v(0), v(1)))
        }
        ("map", "map") => sig(3, vec![Ty::map(v(0), v(1)), Ty::fun(vec![v(0), v(1)], v(2))], Ty::map(v(0), v(2))),
        ("map", "fold") => sig(3, vec![Ty::map(v(0), v(1)), v(2), Ty::fun(vec![v(2), v(0), v(1)], v(2))], v(2)),
        ("json", "parse") => sig(0, vec![Ty::Str], Ty::res(Ty::named("Json"), Ty::Str)),
        ("json", "stringify") => sig(0, vec![Ty::named("Json")], Ty::Str),
        ("json", "encode") => sig(1, vec![v(0)], Ty::named("Json")),
        ("json", "get") => sig(0, vec![Ty::named("Json"), Ty::Str], Ty::opt(Ty::named("Json"))),
        ("http", "match") => {
            sig(0, vec![Ty::named("HttpRequest"), Ty::Str, Ty::Str], Ty::opt(Ty::map(Ty::Str, Ty::Str)))
        }
        _ => None,
    }
}

/// Methods on a (resolved) receiver type. `None` = unknown method.
pub fn method(recv: &Ty, name: &str) -> Option<Sig> {
    match recv {
        Ty::Str | Ty::StrLit(_) => match name {
            "trim" | "toLowerCase" | "toUpperCase" => sig(0, vec![], Ty::Str),
            "startsWith" | "endsWith" | "includes" => sig(0, vec![Ty::Str], Ty::Bool),
            "split" => sig(0, vec![Ty::union(vec![Ty::Str, Ty::Regex])], Ty::arr(Ty::Str)),
            "replaceAll" => sig(0, vec![Ty::Str, Ty::Str], Ty::Str),
            _ => None,
        },
        Ty::Regex => match name {
            "test" => sig(0, vec![Ty::Str], Ty::Bool),
            _ => None,
        },
        Ty::Array(t) => {
            let t = (**t).clone();
            let pred = || Ty::fun(vec![t.clone(), Ty::Int], Ty::Bool);
            match name {
                "map" => sig(1, vec![Ty::fun(vec![t.clone(), Ty::Int], v(0))], Ty::arr(v(0))),
                "filter" => sig(0, vec![pred()], Ty::arr(t.clone())),
                "some" | "every" => sig(0, vec![pred()], Ty::Bool),
                "includes" => sig(0, vec![t.clone()], Ty::Bool),
                "join" => sig(0, vec![Ty::Str], Ty::Str),
                "slice" => sig(0, vec![Ty::Int, Ty::Int], Ty::arr(t.clone())),
                "toSorted" => sig(0, vec![Ty::fun(vec![t.clone(), t.clone()], Ty::Int)], Ty::arr(t.clone())),
                _ => None,
            }
        }
        Ty::Map(k, val) => match name {
            "get" => sig(0, vec![(**k).clone()], Ty::opt((**val).clone())),
            "has" => sig(0, vec![(**k).clone()], Ty::Bool),
            _ => None,
        },
        Ty::Cap(c) => cap_method(*c, name),
        _ => None,
    }
}

fn cap_method(c: Cap, name: &str) -> Option<Sig> {
    let fs_err = || Ty::named("FsError");
    let db_err = || Ty::named("DbError");
    let table = || Ty::Table(Box::new(v(0)));
    match (c, name) {
        (Cap::Fs, "readText") => sig(0, vec![Ty::Str], Ty::res(Ty::Str, fs_err())),
        (Cap::Fs, "writeText") => sig(0, vec![Ty::Str, Ty::Str], Ty::res(Ty::Int, fs_err())),
        (Cap::Fs, "listFiles") => sig(0, vec![Ty::Str], Ty::res(Ty::arr(Ty::Str), fs_err())),
        (Cap::Db, "get") => sig(1, vec![table(), Ty::Str], Ty::opt(v(0))),
        (Cap::Db, "all") => sig(1, vec![table()], Ty::arr(v(0))),
        (Cap::Db, "insert") | (Cap::Db, "update") => sig(1, vec![table(), v(0)], Ty::res(v(0), db_err())),
        (Cap::Rand, "uuid") => sig(0, vec![], Ty::Str),
        (Cap::Clock, "nowMs") => sig(0, vec![], Ty::Int),
        (Cap::Net, "get") => sig(0, vec![Ty::Str], Ty::res(Ty::named("NetResponse"), Ty::named("NetError"))),
        _ => None,
    }
}

/// Advice for well-known TS methods that do not exist here: (code, hint, fix).
pub fn missing_method_advice(recv: &Ty, name: &str) -> Option<(&'static str, &'static str, &'static str)> {
    match recv {
        Ty::Str | Ty::StrLit(_) => match name {
            "slice" | "substring" | "substr" | "charAt" | "at" | "charCodeAt" | "codePointAt" | "indexOf" | "padStart"
            | "padEnd" => Some((
                "MMX-E107",
                "문자열은 UTF-16 위치로 자르지 않습니다. 코드 포인트 기준 str.slice(s, 시작, 끝), 목록 str.chars(s), 앞뒤 떼기 str.stripPrefix/str.stripSuffix를 씁니다.",
                "const head = str.slice(line, 0, 3);",
            )),
            "match" | "matchAll" | "replace" | "search" => Some((
                "MMX-E205",
                "정규식은 re.test(s)와 s.split(re)만 씁니다. 바꾸기는 replaceAll(a, b)입니다.",
                "/^\\d+$/.test(s)",
            )),
            "trimStart" | "trimEnd" | "repeat" | "concat" | "localeCompare" | "normalize" => Some((
                "MMX-E205",
                "문자열 메서드는 trim·toLowerCase·toUpperCase·startsWith·endsWith·includes·split·replaceAll만 있습니다. 비교는 str.compare(a, b)입니다.",
                "s.trim()",
            )),
            _ => None,
        },
        Ty::Array(_) => match name {
            "push" | "pop" | "shift" | "unshift" | "splice" | "sort" | "reverse" | "fill" | "copyWithin" => Some((
                "MMX-E106",
                "배열은 바꿀 수 없습니다. 새 배열을 만듭니다: [...a, x], a.toSorted(cmp), a.slice(i, j).",
                "const next = [...items, item];",
            )),
            "forEach" => Some(("MMX-E205", "반복은 for...of로 씁니다.", "for (const x of items) { ... }")),
            "reduce" | "reduceRight" => Some((
                "MMX-E205",
                "누적은 let 변수와 for...of로 씁니다.",
                "let total = 0; for (const x of items) { total = total + x; }",
            )),
            "find" | "findIndex" | "findLast" | "indexOf" | "lastIndexOf" | "at" => Some((
                "MMX-E205",
                "찾기는 filter 뒤 [0]으로 씁니다. 결과는 Option<T>입니다.",
                "const first = items.filter((x) => x.id === id)[0];",
            )),
            "concat" | "flat" | "flatMap" | "keys" | "entries" | "values" | "toReversed" | "toSpliced" | "with" => {
                Some(("MMX-E205", "배열 메서드는 map·filter·some·every·includes·join·slice·toSorted만 있습니다. 붙이기는 [...a, ...b]입니다.", "[...a, ...b]"))
            }
            _ => None,
        },
        Ty::Map(..) => match name {
            "set" | "delete" | "clear" => Some((
                "MMX-E106",
                "Map은 바꿀 수 없습니다. map.set(m, k, v)이 새 Map을 돌려줍니다.",
                "counts = map.set(counts, word, n + 1);",
            )),
            "keys" | "values" | "entries" | "forEach" => Some((
                "MMX-E205",
                "Map은 for (const [k, v] of m)으로 돌거나 map.keys(m)·map.values(m)으로 배열을 얻습니다.",
                "for (const [k, v] of m) { ... }",
            )),
            _ => None,
        },
        _ => None,
    }
}
