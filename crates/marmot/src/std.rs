//! Standard library surface: std types, global functions, namespace functions, methods.
//! Must match `docs/marmot-rules.md` section 4–6 and the native runtime `crates/marmot-rt`.

use crate::ir::{Cap, CollKind, TaKind, Ty};

/// A (possibly generic) signature. `Ty::Var(i)` for `i < vars` are its type parameters.
#[derive(Clone, Debug)]
pub struct Sig {
    pub vars: u32,
    pub params: Vec<Ty>,
    pub ret: Ty,
    /// Arguments that must be given; the rest of `params` are optional (TS `x?`).
    pub min: usize,
    /// The last parameter repeats (TS `...xs`).
    pub rest: bool,
}

impl Sig {
    /// The parameters for a call with `n` arguments, or `None` when `n` does not fit.
    pub fn for_args(&self, n: usize) -> Option<Vec<Ty>> {
        let k = self.params.len();
        if n < self.min || (n > k && !self.rest) {
            return None;
        }
        let mut ps: Vec<Ty> = self.params.iter().take(n).cloned().collect();
        while ps.len() < n {
            ps.push(self.params[k - 1].clone());
        }
        Some(ps)
    }
}

fn sig(vars: u32, params: Vec<Ty>, ret: Ty) -> Option<Sig> {
    let min = params.len();
    Some(Sig { vars, params, ret, min, rest: false })
}

/// `sig` whose first `min` parameters are required.
fn opt(min: usize, s: Option<Sig>) -> Option<Sig> {
    s.map(|s| Sig { min, ..s })
}

/// `sig` whose last parameter repeats.
fn rest(s: Option<Sig>) -> Option<Sig> {
    s.map(|s| Sig { rest: true, ..s })
}

fn v(i: u32) -> Ty {
    Ty::Var(i)
}

pub const NAMESPACES: &[&str] =
    &["Math", "Number", "crypto", "dec", "http", "json", "list", "map", "paths", "simd", "str"];

/// TS constants read as `Ns.NAME` (not called).
pub fn ns_const(ns: &str, name: &str) -> Option<Ty> {
    match (ns, name) {
        ("Math", "PI" | "E" | "LN2" | "LN10" | "LOG2E" | "LOG10E" | "SQRT2" | "SQRT1_2") => Some(Ty::Float),
        ("Number", "MAX_SAFE_INTEGER" | "MIN_SAFE_INTEGER") => Some(Ty::Int),
        ("Number", "EPSILON" | "MAX_VALUE" | "MIN_VALUE" | "POSITIVE_INFINITY" | "NEGATIVE_INFINITY" | "NaN") => {
            Some(Ty::Float)
        }
        _ => None,
    }
}

/// The value of a `Ns.NAME` constant (`float` bits or `int`).
pub fn ns_const_value(ns: &str, name: &str) -> Option<i64> {
    use std::f64::consts as c;
    let f = |x: f64| Some(x.to_bits() as i64);
    match (ns, name) {
        ("Math", "PI") => f(c::PI),
        ("Math", "E") => f(c::E),
        ("Math", "LN2") => f(c::LN_2),
        ("Math", "LN10") => f(c::LN_10),
        ("Math", "LOG2E") => f(c::LOG2_E),
        ("Math", "LOG10E") => f(c::LOG10_E),
        ("Math", "SQRT2") => f(c::SQRT_2),
        ("Math", "SQRT1_2") => f(c::FRAC_1_SQRT_2),
        ("Number", "MAX_SAFE_INTEGER") => Some((1 << 53) - 1),
        ("Number", "MIN_SAFE_INTEGER") => Some(-((1 << 53) - 1)),
        ("Number", "EPSILON") => f(f64::EPSILON),
        ("Number", "MAX_VALUE") => f(f64::MAX),
        ("Number", "MIN_VALUE") => f(f64::from_bits(1)),
        ("Number", "POSITIVE_INFINITY") => f(f64::INFINITY),
        ("Number", "NEGATIVE_INFINITY") => f(f64::NEG_INFINITY),
        ("Number", "NaN") => f(f64::NAN),
        _ => None,
    }
}

/// `Math.f(x: float): float` functions (same name, same meaning as ECMAScript).
pub const MATH_F1: &[&str] = &[
    "acos", "acosh", "asin", "asinh", "atan", "atanh", "cbrt", "ceil", "cos", "cosh", "exp", "expm1", "floor",
    "fround", "log", "log10", "log1p", "log2", "round", "sin", "sinh", "sqrt", "tan", "tanh", "trunc",
];

pub const STD_TYPE_NAMES: &[&str] = &[
    "Check",
    "Cli",
    "DbError",
    "Exit",
    "FsEntry",
    "FsError",
    "FsMetadata",
    "HttpRequest",
    "HttpResponse",
    "Json",
    "NetError",
    "NetResponse",
    "Option",
    "ProcError",
    "ProcOutput",
    "Result",
    "Table",
    "Worker",
    "DedicatedWorkerGlobalScope",
    "MessageEvent",
    "ErrorEvent",
    "BufWriter",
    "BitSet",
    "VecDeque",
    "BinaryHeap",
    "BTreeMap",
    "JsonLines",
    "TextDecoder",
    "TextEncoder",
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
        "FsEntry" => rec(vec![("isDir", Ty::Bool), ("name", Ty::Str)]),
        "FsMetadata" => rec(vec![("isDir", Ty::Bool), ("len", Ty::Int), ("modifiedMs", Ty::Int)]),
        "DbError" => Ty::union(vec![Ty::lit("DUPLICATE_ID"), Ty::lit("NOT_FOUND")]),
        "NetError" => Ty::union(vec![Ty::lit("INVALID_URL"), Ty::lit("NETWORK_ERROR"), Ty::lit("TIMEOUT")]),
        "NetResponse" => rec(vec![("status", Ty::Int), ("body", Ty::Str)]),
        "ProcOutput" => rec(vec![("code", Ty::Int), ("stdout", Ty::Str), ("stderr", Ty::Str)]),
        "ProcError" => Ty::union(vec![Ty::lit("NOT_FOUND"), Ty::lit("IO_ERROR")]),
        "Cli" => rec(vec![("args", Ty::arr(Ty::Str)), ("flags", Ty::map(Ty::Str, Ty::Str))]),
        "Check" => rec(vec![("ok", Ty::Bool), ("message", Ty::Str), ("at", Ty::Str)]),
        "Exit" => rec(vec![("code", Ty::Int), ("stdout", Ty::Str), ("stderr", Ty::Str)]),
        "HttpRequest" => {
            let strs = || Ty::map(Ty::Str, Ty::Str);
            rec(vec![("method", Ty::Str), ("path", Ty::Str), ("query", strs()), ("headers", strs()), ("body", Ty::Str)])
        }
        "HttpResponse" => rec(vec![("status", Ty::Int), ("headers", Ty::map(Ty::Str, Ty::Str)), ("body", Ty::Str)]),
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
        "wrapAdd" | "wrapMul" => sig(0, vec![Ty::Int, Ty::Int], Ty::Int),
        "intDiv" => sig(0, vec![Ty::Int, Ty::Int], Ty::Int),
        "table" => sig(1, vec![Ty::Str], Ty::Table(Box::new(v(0)))),
        "assertEqual" => sig(1, vec![v(0), v(0)], Ty::named("Check")),
        "assertTrue" => sig(0, vec![Ty::Bool], Ty::named("Check")),
        "decreases" => sig(0, vec![Ty::Int], Ty::Int),
        _ => None,
    }
}

/// `ns.name(...)` functions.
pub fn ns_fn(ns: &str, name: &str) -> Option<Sig> {
    let dec2 = || sig(0, vec![Ty::Decimal, Ty::Decimal], Ty::Decimal);
    match (ns, name) {
        ("paths", "joinPath") => opt(1, rest(sig(0, vec![Ty::Str, Ty::Str], Ty::Str))),
        ("paths", "fileName" | "extension" | "parent") => sig(0, vec![Ty::Str], Ty::opt(Ty::Str)),
        ("str", "charCount") => sig(0, vec![Ty::Str], Ty::Int),
        ("crypto", "randomUUID") => sig(0, vec![], Ty::Str),
        ("str", "chars") => sig(0, vec![Ty::Str], Ty::arr(Ty::Str)),
        ("str", "cmp" | "cmpCodePoints") => sig(0, vec![Ty::Str, Ty::Str], Ty::Int),
        ("str", "stripPrefix") | ("str", "stripSuffix") => sig(0, vec![Ty::Str, Ty::Str], Ty::opt(Ty::Str)),
        ("str", "sliceChars") => sig(0, vec![Ty::Str, Ty::Int, Ty::Int], Ty::Str),
        ("str", "toFloat") => sig(0, vec![Ty::Str], Ty::opt(Ty::Float)),
        // ECMAScript text-to-number: NaN on failure, as in TS
        ("str", "parseNumber" | "parseFloat") => sig(0, vec![Ty::Str], Ty::Float),
        ("str", "parseInt") => opt(1, sig(0, vec![Ty::Str, Ty::Float], Ty::Float)),
        ("str", "fromInt") => sig(0, vec![Ty::Int], Ty::Str),
        ("str", "fromFloat") => sig(0, vec![Ty::Float], Ty::Str),
        ("list", "map") => sig(2, vec![Ty::arr(v(0)), Ty::fun(vec![v(0)], v(1))], Ty::arr(v(1))),
        ("list", "filter") => sig(1, vec![Ty::arr(v(0)), Ty::fun(vec![v(0)], Ty::Bool)], Ty::arr(v(0))),
        ("list", "fold") => sig(2, vec![Ty::arr(v(0)), v(1), Ty::fun(vec![v(1), v(0)], v(1))], v(1)),
        ("list", "sortByKey") => sig(2, vec![Ty::arr(v(0)), Ty::fun(vec![v(0)], v(1))], Ty::arr(v(0))),
        ("list", "binarySearch") => sig(1, vec![Ty::arr(v(0)), v(0)], Ty::res(Ty::Int, Ty::Int)),
        ("list", "chunks" | "windows") => sig(1, vec![Ty::arr(v(0)), Ty::Int], Ty::arr(Ty::arr(v(0)))),
        ("list", "get") => sig(1, vec![Ty::arr(v(0)), Ty::Int], Ty::opt(v(0))),
        ("list", "set") => sig(1, vec![Ty::arr(v(0)), Ty::Int, v(0)], Ty::opt(Ty::arr(v(0)))),
        ("dec", "parse") => sig(0, vec![Ty::Str], Ty::opt(Ty::Decimal)),
        ("dec", "lit") => sig(0, vec![Ty::Str], Ty::Decimal),
        ("dec", "fromInt") => sig(0, vec![Ty::Int], Ty::Decimal),
        ("dec", "add") | ("dec", "sub") | ("dec", "mul") => dec2(),
        ("dec", "cmp") => sig(0, vec![Ty::Decimal, Ty::Decimal], Ty::Int),
        ("dec", "round") => sig(0, vec![Ty::Decimal, Ty::Int], Ty::Decimal),
        ("dec", "toString") => sig(0, vec![Ty::Decimal], Ty::Str),
        ("map", "empty") => sig(2, vec![], Ty::map(v(0), v(1))),
        // made by the checker for a change in place on a local (`xs[i] = x`, `xs.pop()`,
        // `m.delete(k)`, `new Map(m)`); `#` cannot start a name in source
        // `VecDeque`, `BinaryHeap`, `BTreeMap` (see `check/colls.rs` for how methods lower to these)
        ("#coll", "newDeque") => sig(1, vec![], deque(v(0))),
        ("#coll", "newHeap") => sig(1, vec![], heap(v(0))),
        ("#coll", "newSorted") => sig(2, vec![], sorted(v(0), v(1))),
        ("#coll", "pushBack" | "pushFront") => sig(1, vec![deque(v(0)), v(0)], deque(v(0))),
        ("#coll", "popBack" | "popFront") => sig(1, vec![deque(v(0))], deque(v(0))),
        ("#coll", "push") => sig(1, vec![heap(v(0)), Ty::Float, v(0)], heap(v(0))),
        ("#coll", "pop") => sig(1, vec![heap(v(0))], heap(v(0))),
        ("#coll", "set") => sig(2, vec![sorted(v(0), v(1)), v(0), v(1)], sorted(v(0), v(1))),
        ("#coll", "delete") => sig(2, vec![sorted(v(0), v(1)), v(0)], sorted(v(0), v(1))),
        ("#coll", "popFirst" | "popLast") => sig(2, vec![sorted(v(0), v(1))], sorted(v(0), v(1))),
        // what `for...of` goes over (`check/statements.rs`)
        ("#coll", "items") => sig(1, vec![deque(v(0))], Ty::arr(v(0))),
        ("#coll", "entries") => sig(2, vec![sorted(v(0), v(1))], Ty::arr(pair(&v(0), &v(1)))),
        ("#coll", "sortedItems") => sig(1, vec![heap(v(0))], Ty::arr(pair(&Ty::Float, &v(0)))),
        ("#arr", "assign") => sig(1, vec![Ty::arr(v(0)), Ty::Int, v(0)], Ty::arr(v(0))),
        ("#arr", "pop") | ("#arr", "shift") => sig(1, vec![Ty::arr(v(0))], Ty::arr(v(0))),
        ("#map", "delete") => sig(2, vec![Ty::map(v(0), v(1)), v(0)], Ty::map(v(0), v(1))),
        ("#map", "copy") => sig(2, vec![Ty::map(v(0), v(1))], Ty::map(v(0), v(1))),
        // a Set is a Map with no values (`Map<T, never>`)
        ("#set", "new") => sig(1, vec![], Ty::map(v(0), Ty::Never)),
        ("#set", "from") => sig(1, vec![Ty::arr(v(0))], Ty::map(v(0), Ty::Never)),
        ("#set", "add") => sig(1, vec![Ty::map(v(0), Ty::Never), v(0)], Ty::map(v(0), Ty::Never)),
        // number conversions the checker puts where TS has one number type (`check::coerce`)
        ("#num", "toInteger" | "index" | "ceil") => sig(0, vec![Ty::Float], Ty::Int),
        ("#num", "toFloats") => sig(0, vec![Ty::arr(Ty::Int)], Ty::arr(Ty::Float)),
        ("#num", "truthy") => sig(0, vec![Ty::Float], Ty::Bool),
        // `a & b`, `a << b` …: ECMAScript ToInt32 of both (ToUint32 for `>>>`)
        ("#bit", "and" | "or" | "xor" | "shl" | "shr" | "ushr") => sig(0, vec![Ty::Float, Ty::Float], Ty::Int),
        ("#bit", "not") => sig(0, vec![Ty::Float], Ty::Int),
        ("#arr", "toStrings") => sig(0, vec![Ty::arr(Ty::Unknown), Ty::Int], Ty::arr(Ty::Str)),
        ("map", "set") => sig(2, vec![Ty::map(v(0), v(1)), v(0), v(1)], Ty::map(v(0), v(1))),
        ("map", "keys") => sig(2, vec![Ty::map(v(0), v(1))], Ty::arr(v(0))),
        ("map", "values") => sig(2, vec![Ty::map(v(0), v(1))], Ty::arr(v(1))),
        ("map", "get") => sig(2, vec![Ty::map(v(0), v(1)), v(0)], Ty::opt(v(1))),
        ("map", "filter") => {
            sig(2, vec![Ty::map(v(0), v(1)), Ty::fun(vec![v(0), v(1)], Ty::Bool)], Ty::map(v(0), v(1)))
        }
        ("map", "map") => sig(3, vec![Ty::map(v(0), v(1)), Ty::fun(vec![v(0), v(1)], v(2))], Ty::map(v(0), v(2))),
        ("map", "fold") => sig(3, vec![Ty::map(v(0), v(1)), v(2), Ty::fun(vec![v(2), v(0), v(1)], v(2))], v(2)),
        ("json", "fromStr") => sig(0, vec![Ty::Str], Ty::res(Ty::named("Json"), Ty::Str)),
        // any data value (a value that is not `Json` is `json.encode`d first: `check/calls.rs`)
        ("json", "toString" | "toStringPretty") => sig(1, vec![v(0)], Ty::Str),
        ("json", "toWriter") => sig(1, vec![Ty::Writer, v(0)], Ty::Int),
        ("json", "asStr") => sig(0, vec![Ty::named("Json")], Ty::opt(Ty::Str)),
        ("json", "asF64") => sig(0, vec![Ty::named("Json")], Ty::opt(Ty::Float)),
        ("json", "asBool") => sig(0, vec![Ty::named("Json")], Ty::opt(Ty::Bool)),
        ("json", "asArray") => sig(0, vec![Ty::named("Json")], Ty::opt(Ty::arr(Ty::named("Json")))),
        ("json", "asObject") => sig(0, vec![Ty::named("Json")], Ty::opt(Ty::map(Ty::Str, Ty::named("Json")))),
        ("json", "isNull") => sig(0, vec![Ty::named("Json")], Ty::Bool),
        ("json", "encode") => sig(1, vec![v(0)], Ty::named("Json")),
        ("json", "decode") => sig(1, vec![Ty::Str], Ty::res(v(0), Ty::Str)),
        ("json", "get") => sig(0, vec![Ty::named("Json"), Ty::Str], Ty::opt(Ty::named("Json"))),
        ("http", "json") => sig(0, vec![Ty::Int, Ty::named("Json")], Ty::named("HttpResponse")),
        ("http", "text") => sig(0, vec![Ty::Int, Ty::Str], Ty::named("HttpResponse")),
        ("http", "empty") => sig(0, vec![Ty::Int], Ty::named("HttpResponse")),
        ("http", "match") => {
            // the record type comes from the pattern literal (checker `route_type`)
            sig(0, vec![Ty::named("HttpRequest"), Ty::Str, Ty::Str], Ty::opt(Ty::Record(Vec::new())))
        }
        // int → int or float → float (checked after inference)
        ("Math", "abs" | "sign") => sig(1, vec![v(0)], v(0)),
        ("Math", "min" | "max") => rest(sig(1, vec![v(0)], v(0))),
        ("Math", f) if MATH_F1.contains(&f) => sig(0, vec![Ty::Float], Ty::Float),
        ("Math", "pow" | "atan2") => sig(0, vec![Ty::Float, Ty::Float], Ty::Float),
        ("Math", "hypot") => opt(0, rest(sig(0, vec![Ty::Float], Ty::Float))),
        ("Number", "isInteger" | "isSafeInteger" | "isFinite" | "isNaN") => sig(0, vec![Ty::Float], Ty::Bool),
        _ => None,
    }
}

/// Methods on a (resolved) receiver type. `None` = unknown method.
pub fn method(recv: &Ty, name: &str) -> Option<Sig> {
    match recv {
        // positions and lengths are UTF-16 code units, as in TS
        Ty::Str | Ty::StrLit(_) => match name {
            "trim" | "trimStart" | "trimEnd" | "toLowerCase" | "toUpperCase" | "toString" => sig(0, vec![], Ty::Str),
            "startsWith" | "endsWith" | "includes" => opt(1, sig(0, vec![Ty::Str, Ty::Int], Ty::Bool)),
            "split" => sig(0, vec![Ty::union(vec![Ty::Str, Ty::Regex])], Ty::arr(Ty::Str)),
            "replaceAll" | "replace" => sig(0, vec![Ty::union(vec![Ty::Str, Ty::Regex]), Ty::Str], Ty::Str),
            "at" => sig(0, vec![Ty::Int], Ty::opt(Ty::Str)),
            "charAt" => sig(0, vec![Ty::Int], Ty::Str),
            "codePointAt" => sig(0, vec![Ty::Int], Ty::opt(Ty::Int)),
            // only where `0 <= i < s.length` is known (checked in `check/calls.rs`)
            "charCodeAt" => sig(0, vec![Ty::Int], Ty::Int),
            "indexOf" | "lastIndexOf" => opt(1, sig(0, vec![Ty::Str, Ty::Int], Ty::Int)),
            "slice" | "substring" => opt(1, sig(0, vec![Ty::Int, Ty::Int], Ty::Str)),
            "padStart" | "padEnd" => opt(1, sig(0, vec![Ty::Int, Ty::Str], Ty::Str)),
            "repeat" => sig(0, vec![Ty::Int], Ty::Str),
            "concat" => opt(0, rest(sig(0, vec![Ty::Str], Ty::Str))),
            _ => None,
        },
        Ty::Int => match name {
            "toString" => opt(0, sig(0, vec![Ty::Int], Ty::Str)),
            _ => None,
        },
        Ty::Float => match name {
            "toString" => opt(0, sig(0, vec![Ty::Int], Ty::Str)),
            "toFixed" => sig(0, vec![Ty::Int], Ty::Str),
            "toPrecision" | "toExponential" => opt(0, sig(0, vec![Ty::Int], Ty::Str)),
            _ => None,
        },
        Ty::Regex => match name {
            "test" => sig(0, vec![Ty::Str], Ty::Bool),
            _ => None,
        },
        Ty::Coll(kind, a, b) => coll_method(*kind, a, b, name),
        Ty::BitSet => match name {
            "get" => sig(0, vec![Ty::Int], Ty::Bool),
            "countOnes" => sig(0, vec![], Ty::Int),
            "clone" => sig(0, vec![], Ty::BitSet),
            _ => None,
        },
        Ty::TextEncoder => match name {
            "encode" => opt(0, sig(0, vec![Ty::Str], Ty::Typed(TaKind::Uint8))),
            _ => None,
        },
        Ty::TextDecoder => match name {
            "decode" => opt(0, sig(0, vec![Ty::Typed(TaKind::Uint8)], Ty::Str)),
            _ => None,
        },
        Ty::Writer => match name {
            "writeStr" | "writeLine" => sig(0, vec![Ty::Str], Ty::Int),
            "finish" => sig(0, vec![], Ty::res(Ty::Int, Ty::named("FsError"))),
            _ => None,
        },
        Ty::Array(t) => {
            let t = (**t).clone();
            let pred = || Ty::fun(vec![t.clone(), Ty::Int], Ty::Bool);
            match name {
                "map" => sig(1, vec![Ty::fun(vec![t.clone(), Ty::Int], v(0))], Ty::arr(v(0))),
                "filter" => sig(0, vec![pred()], Ty::arr(t.clone())),
                "some" | "every" => sig(0, vec![pred()], Ty::Bool),
                "includes" => opt(1, sig(0, vec![t.clone(), Ty::Int], Ty::Bool)),
                "indexOf" | "lastIndexOf" => opt(1, sig(0, vec![t.clone(), Ty::Int], Ty::Int)),
                "join" => opt(0, sig(0, vec![Ty::Str], Ty::Str)),
                "slice" => opt(0, sig(0, vec![Ty::Int, Ty::Int], Ty::arr(t.clone()))),
                "toSorted" => opt(0, sig(0, vec![Ty::fun(vec![t.clone(), t.clone()], Ty::Float)], Ty::arr(t.clone()))),
                "at" => sig(0, vec![Ty::Int], Ty::opt(t.clone())),
                "find" | "findLast" => sig(0, vec![pred()], Ty::opt(t.clone())),
                "findIndex" | "findLastIndex" => sig(0, vec![pred()], Ty::Int),
                "reduce" | "reduceRight" => sig(1, vec![Ty::fun(vec![v(0), t.clone(), Ty::Int], v(0)), v(0)], v(0)),
                "concat" => opt(0, rest(sig(0, vec![Ty::arr(t.clone())], Ty::arr(t.clone())))),
                "flat" => match &t {
                    Ty::Array(inner) => sig(0, vec![], Ty::Array(inner.clone())),
                    _ => None,
                },
                "flatMap" => sig(1, vec![Ty::fun(vec![t.clone(), Ty::Int], Ty::arr(v(0)))], Ty::arr(v(0))),
                "toReversed" => sig(0, vec![], Ty::arr(t.clone())),
                "toSpliced" => opt(1, rest(sig(0, vec![Ty::Int, Ty::Int, t.clone()], Ty::arr(t.clone())))),
                "with" => sig(0, vec![Ty::Int, t.clone()], Ty::arr(t.clone())),
                _ => None,
            }
        }
        Ty::Typed(k) => {
            let me = Ty::Typed(*k);
            match name {
                "at" => sig(0, vec![Ty::Int], Ty::opt(k.elem())),
                "indexOf" | "lastIndexOf" => opt(1, sig(0, vec![Ty::Float, Ty::Int], Ty::Int)),
                "includes" => opt(1, sig(0, vec![Ty::Float, Ty::Int], Ty::Bool)),
                "join" => opt(0, sig(0, vec![Ty::Str], Ty::Str)),
                "toString" => sig(0, vec![], Ty::Str),
                "slice" => opt(0, sig(0, vec![Ty::Int, Ty::Int], me)),
                "toSorted" | "toReversed" => sig(0, vec![], me),
                "with" => sig(0, vec![Ty::Int, Ty::Float], me),
                _ => None,
            }
        }
        Ty::Map(k, val) => match name {
            // the ES2025 Set methods (a Set is a Map without values)
            "union" | "intersection" | "difference" | "symmetricDifference" if **val == Ty::Never => {
                sig(0, vec![recv.clone()], recv.clone())
            }
            "isSubsetOf" | "isSupersetOf" | "isDisjointFrom" if **val == Ty::Never => {
                sig(0, vec![recv.clone()], Ty::Bool)
            }
            "get" if **val != Ty::Never => sig(0, vec![(**k).clone()], Ty::opt((**val).clone())),
            "has" => sig(0, vec![(**k).clone()], Ty::Bool),
            _ => None,
        },
        Ty::Cap(c) => cap_method(*c, name),
        // the checker checks worker calls itself (`check/workers.rs`); these document them
        Ty::Worker(a, b) => match name {
            "postMessage" => opt(1, sig(0, vec![(**a).clone(), Ty::arr(Ty::named("ArrayBuffer"))], Ty::void())),
            "receive" => sig(0, vec![], Ty::opt(crate::ir::worker_events(b))),
            "terminate" => sig(0, vec![], Ty::void()),
            _ => None,
        },
        Ty::WorkerScope(o) => match name {
            "postMessage" => opt(1, sig(0, vec![(**o).clone(), Ty::arr(Ty::named("ArrayBuffer"))], Ty::void())),
            "close" => sig(0, vec![], Ty::void()),
            _ => None,
        },
        _ => None,
    }
}

fn cap_method(c: Cap, name: &str) -> Option<Sig> {
    let fs_err = || Ty::named("FsError");
    let db_err = || Ty::named("DbError");
    let table = || Ty::Table(Box::new(v(0)));
    match (c, name) {
        (Cap::Fs, "readToString") => sig(0, vec![Ty::Str], Ty::res(Ty::Str, fs_err())),
        (Cap::Fs, "writeString") => sig(0, vec![Ty::Str, Ty::Str], Ty::res(Ty::Int, fs_err())),
        (Cap::Fs, "createWriter" | "appendWriter") => sig(0, vec![Ty::Str], Ty::res(Ty::Writer, fs_err())),
        (Cap::Fs, "lines") => sig(0, vec![Ty::Str], Ty::res(Ty::arr(Ty::Str), fs_err())),
        (Cap::Fs, "listFiles") => sig(0, vec![Ty::Str], Ty::res(Ty::arr(Ty::Str), fs_err())),
        (Cap::Fs, "tryExists") => sig(0, vec![Ty::Str], Ty::res(Ty::Bool, fs_err())),
        (Cap::Fs, "createDirAll" | "removeFile" | "removeDirAll") => sig(0, vec![Ty::Str], Ty::res(Ty::Int, fs_err())),
        (Cap::Fs, "renameTo") => sig(0, vec![Ty::Str, Ty::Str], Ty::res(Ty::Int, fs_err())),
        (Cap::Fs, "metadata") => sig(0, vec![Ty::Str], Ty::res(Ty::named("FsMetadata"), fs_err())),
        (Cap::Fs, "readDir") => sig(0, vec![Ty::Str], Ty::res(Ty::arr(Ty::named("FsEntry")), fs_err())),
        (Cap::Fs, "jsonLines") => {
            sig(1, vec![Ty::Str], Ty::res(Ty::Coll(CollKind::Lines, Box::new(v(0)), Box::new(Ty::Never)), fs_err()))
        }
        (Cap::Fs, "readBytes") => sig(0, vec![Ty::Str], Ty::res(Ty::Typed(TaKind::Uint8), fs_err())),
        (Cap::Fs, "writeBytes") => sig(0, vec![Ty::Str, Ty::Typed(TaKind::Uint8)], Ty::res(Ty::Int, fs_err())),
        (Cap::Io, "readStdin") => sig(0, vec![], Ty::Str),
        (Cap::Io, "readLine") => sig(0, vec![], Ty::opt(Ty::Str)),
        (Cap::Io, "writeStr" | "writeLine") => sig(0, vec![Ty::Str], Ty::Int),
        (Cap::Io, "flush") => sig(0, vec![], Ty::Int),
        (Cap::Db, "get") => sig(1, vec![table(), Ty::Str], Ty::opt(v(0))),
        (Cap::Db, "all") => sig(1, vec![table()], Ty::arr(v(0))),
        (Cap::Db, "insert") | (Cap::Db, "update") => sig(1, vec![table(), v(0)], Ty::res(v(0), db_err())),
        (Cap::Db, "delete") => sig(1, vec![table(), Ty::Str], Ty::res(v(0), db_err())),
        // the field name and the value's type are checked against the row type (`check_find_by`)
        (Cap::Db, "findBy") => sig(2, vec![table(), Ty::Str, v(1)], Ty::arr(v(0))),
        (Cap::Rand, "uuidV7") => sig(0, vec![Ty::Cap(Cap::Clock)], Ty::Str),
        (Cap::Clock, "nowMs" | "monotonicNs") => sig(0, vec![], Ty::Int),
        (Cap::Clock, "sleepMs") => sig(0, vec![Ty::Int], Ty::Int),
        // a line on stderr; the result (0) is there only because every call has a value
        (Cap::Log, "info" | "warn" | "error") => sig(0, vec![Ty::Str], Ty::Int),
        (Cap::Net, "get") => sig(0, vec![Ty::Str], Ty::res(Ty::named("NetResponse"), Ty::named("NetError"))),
        (Cap::Env, "get") => sig(0, vec![Ty::Str], Ty::opt(Ty::Str)),
        (Cap::Proc, "run") => opt(
            2,
            sig(0, vec![Ty::Str, Ty::arr(Ty::Str), Ty::Str], Ty::res(Ty::named("ProcOutput"), Ty::named("ProcError"))),
        ),
        _ => None,
    }
}

fn deque(a: Ty) -> Ty {
    Ty::Coll(CollKind::Deque, Box::new(a), Box::new(Ty::Never))
}
fn heap(a: Ty) -> Ty {
    Ty::Coll(CollKind::Heap, Box::new(a), Box::new(Ty::Never))
}
fn sorted(k: Ty, v: Ty) -> Ty {
    Ty::Coll(CollKind::Sorted, Box::new(k), Box::new(v))
}

/// The tuple `[a, b]`.
fn pair(a: &Ty, b: &Ty) -> Ty {
    Ty::tuple(vec![a.clone(), b.clone()])
}

/// Methods that only read a `VecDeque`, `BinaryHeap`, `BTreeMap` or `JsonLines` (the ones that
/// change it are statements on a local variable, see `check/colls.rs`).
fn coll_method(kind: CollKind, a: &Ty, b: &Ty, name: &str) -> Option<Sig> {
    let me = Ty::Coll(kind, Box::new(a.clone()), Box::new(b.clone()));
    match (kind, name) {
        (CollKind::Lines, "next") => sig(0, vec![], Ty::opt(Ty::res(a.clone(), Ty::Str))),
        (CollKind::Lines, _) => None,
        (_, "clone") => sig(0, vec![], me),
        (CollKind::Deque, "get") => sig(0, vec![Ty::Int], Ty::opt(a.clone())),
        (CollKind::Deque, "front" | "back") => sig(0, vec![], Ty::opt(a.clone())),
        (CollKind::Deque, "toVec") => sig(0, vec![], Ty::arr(a.clone())),
        (CollKind::Heap, "peek") => sig(0, vec![], Ty::opt(pair(&Ty::Float, a))),
        (CollKind::Sorted, "get") => sig(0, vec![a.clone()], Ty::opt(b.clone())),
        (CollKind::Sorted, "has") => sig(0, vec![a.clone()], Ty::Bool),
        (CollKind::Sorted, "firstEntry" | "lastEntry") => sig(0, vec![], Ty::opt(pair(a, b))),
        (CollKind::Sorted, "keys") => sig(0, vec![], Ty::arr(a.clone())),
        (CollKind::Sorted, "values") => sig(0, vec![], Ty::arr(b.clone())),
        (CollKind::Sorted, "entries") => sig(0, vec![], Ty::arr(pair(a, b))),
        (CollKind::Sorted, "range") => sig(0, vec![a.clone(), a.clone()], Ty::arr(pair(a, b))),
        _ => None,
    }
}

/// Advice for well-known TS methods that do not exist here: (code, hint, fix).
pub fn missing_method_advice(recv: &Ty, name: &str) -> Option<(&'static str, &'static str, &'static str)> {
    match recv {
        Ty::Coll(kind, ..) => {
            let (fix, hint): (&'static str, &'static str) = match (kind, name) {
                (CollKind::Deque, "push" | "unshift" | "pop" | "shift") => (
                    "d.pushBack(x);",
                    "A VecDeque has pushBack(x), pushFront(x), popBack(), popFront(), front(), back(), get(i), toVec() and length.",
                ),
                (CollKind::Deque | CollKind::Sorted | CollKind::Heap, "pushBack" | "pushFront" | "popBack" | "popFront"
                    | "pop" | "push" | "clear" | "set" | "delete" | "popFirst" | "popLast") => (
                    "d.pushBack(x);",
                    "The methods that change a collection are statements on a local variable (`d.pushBack(x);`, `const x = d.front(); d.popFront();`); `const x = d.popFront();` reads the element too.",
                ),
                (_, "size") => ("d.length", "VecDeque, BinaryHeap and BTreeMap have `.length`."),
                _ => return None,
            };
            Some(("MARMOT-E106", hint, fix))
        }
        Ty::BitSet => match name {
            "set" => Some((
                "MARMOT-E106",
                "bs.set(i, b) changes a local variable, so it is a statement of its own on a name (not a field, an element or a value).",
                "bs.set(i, true);",
            )),
            "has" | "contains" | "test" | "add" | "insert" | "delete" | "remove" | "clear" | "size" | "count" => Some((
                "MARMOT-E205",
                "A BitSet has get(i), set(i, b), countOnes() and length. Read a bit with get, write it with set(i, false) or set(i, true).",
                "bs.get(i)",
            )),
            _ => None,
        },
        Ty::Typed(_) => match name {
            "subarray" => Some((
                "MARMOT-E205",
                "subarray shares memory with the original, and marmot values are not shared. slice(start, end) makes a copy with the same elements.",
                "t.slice(1, 4)",
            )),
            "map" | "filter" | "reduce" | "reduceRight" | "forEach" | "some" | "every" | "find" | "findIndex"
            | "findLast" | "findLastIndex" => Some((
                "MARMOT-E205",
                "Typed arrays take no callbacks in marmot yet. Spread into an array, call the method there, and make a typed array from the result (K.from converts as the typed array method does), or loop with for...of.",
                "Float64Array.from([...t].map((x) => x * 2))",
            )),
            "copyWithin" | "entries" | "keys" | "values" => Some((
                "MARMOT-E205",
                "Not in marmot. Loop over the positions with for (let i = 0; i < t.length; i++).",
                "for (let i = 0; i < t.length; i++) { }",
            )),
            _ => None,
        },
        Ty::Str | Ty::StrLit(_) => match name {
            "substr" => Some((
                "MARMOT-E205",
                "substr is a legacy method and does not exist. Use slice(start, end) or substring(start, end).",
                "s.slice(1, 4)",
            )),
            "charCodeAt" => Some((
                "MARMOT-E205",
                "charCodeAt gives NaN out of range, so it is accepted only where the checker knows `0 <= i < s.length`: inside a counted loop `for (let i = 0; i < n; i++)`, when the bound is `s.length` or `i < s.length` is tested (`i < s.length && ...`, `if (i < s.length)`); a `while` or `i <= n` loop is not enough. Elsewhere codePointAt(i) returns an Option<int> (`s.codePointAt(i) ?? -1`; it gives the whole character where charCodeAt gives half of a pair).",
                "const c = s.codePointAt(i) ?? -1;",
            )),
            "match" | "matchAll" | "search" => Some((
                "MARMOT-E205",
                "Regular expressions are used in re.test(s), s.split(re), s.replace(re, t) and s.replaceAll(re /g, t) only. To read a match, test first and cut with indexOf and slice.",
                "/^\\d+$/.test(s)",
            )),
            "localeCompare" | "normalize" | "toLocaleLowerCase" | "toLocaleUpperCase" => Some((
                "MARMOT-E205",
                "Locale-dependent methods do not exist. Compare with str.cmp(a, b) (UTF-16 order, the same as TS <).",
                "str.cmp(a, b) < 0",
            )),
            _ => None,
        },
        Ty::Array(_) => match name {
            "push" | "unshift" | "splice" | "sort" | "reverse" => Some((
                "MARMOT-E106",
                "An array in a local variable is changed by a statement (`xs.push(x);`, `xs.sort();`; value semantics: only that variable changes). Using the call as a value (TS returns the same array or a length) or changing a field or element (`p.items.push(x)`) is not supported: use toSorted, toReversed, toSpliced or [...xs, x], which return a new array, or replace the whole field.",
                "const sorted = xs.toSorted();  or  p.items = [...p.items, x];",
            )),
            "pop" | "shift" => Some((
                "MARMOT-E106",
                "pop and shift work on a local array only as a statement (`xs.pop();`) or as `const x = xs.pop();` (the value is an Option).",
                "const last = xs.pop();",
            )),
            "fill" | "copyWithin" => Some((
                "MARMOT-E106",
                "fill and copyWithin do not exist. Build a new array.",
                "xs = xs.map(() => 0);",
            )),
            "forEach" => Some((
                "MARMOT-E205",
                "forEach works as a statement with an arrow function written in place, `(x) => …` or `(x, i) => …`. Otherwise loop with for...of.",
                "for (const x of items) { ... }",
            )),
            "keys" | "entries" | "values" => Some((
                "MARMOT-E205",
                "Iterators do not exist. Loop over values with for (const x of xs), over positions with for (let i = 0; i < xs.length; i++).",
                "for (let i = 0; i < xs.length; i++) { ... }",
            )),
            "flat" => Some(("MARMOT-E205", "flat() works only on an array of arrays (T[][]), one level deep.", "rows.flat()")),
            _ => None,
        },
        Ty::Map(..) => match name {
            "set" | "delete" | "clear" => Some((
                "MARMOT-E106",
                "A Map in a local variable is changed by a statement (`m.set(k, v);`; value semantics: only that variable changes). Using the call as a value (TS returns the same Map or a boolean) or changing a Map in a field is not supported: map.set(m, k, v) returns a new Map.",
                "counts.set(word, n + 1);",
            )),
            "keys" | "values" | "entries" | "forEach" => Some((
                "MARMOT-E205",
                "Loop over a Map with for (const [k, v] of m) or the statement m.forEach((v, k) => { … });, or get arrays with map.keys(m) and map.values(m).",
                "for (const [k, v] of m) { ... }",
            )),
            _ => None,
        },
        _ => None,
    }
}

/// Advice for TS `Math`·`Number` members that do not exist here.
pub fn missing_ns_advice(ns: &str, name: &str) -> Option<(&'static str, &'static str, &'static str)> {
    match (ns, name) {
        ("Math", "random") => Some((
            "MARMOT-E300",
            "Random numbers come only from the rand: Rand capability (no global I/O).",
            "function pick(rand: Rand, clock: Clock): string { return rand.uuidV7(clock); }",
        )),
        _ => None,
    }
}
