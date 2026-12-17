//! The official packages that carry the heavy, rarely used parts of the standard library (so the
//! core stays fs / JSON / strings / collections / HTTP client). A program that uses one of their
//! names without the package gets MARMOT-E305 with the exact `marmot add` line; the checker
//! (`Program::features`) knows which features the program's packages provide.
//!
//! The address below is the one place that names where the packages live.

/// (feature, package name, git address, tag, what the feature gives)
pub const PACKAGES: &[(&str, &str, &str, &str, &str)] = &[
    ("db", "sqlite", "https://github.com/officialjaykoo/marmot-sqlite", "v0.1.0", "the `Db` capability and `table`"),
    (
        "http-server",
        "http-server",
        "https://github.com/officialjaykoo/marmot-http-server",
        "v0.1.0",
        "`handle`, `HttpRequest`, `HttpResponse` and `http.*`",
    ),
    (
        "tensor",
        "tensor",
        "https://github.com/officialjaykoo/marmot-tensor",
        "v0.1.0",
        "`tensor.*`, `Tensor<[R, C]>` and `simd.matmulFast`",
    ),
];

/// The package a feature comes from.
pub fn package_of(
    feature: &str,
) -> Option<&'static (&'static str, &'static str, &'static str, &'static str, &'static str)> {
    PACKAGES.iter().find(|p| p.0 == feature)
}

/// The feature a standard function needs (`None`: the core has it).
pub fn feature_of_call(name: &str) -> Option<&'static str> {
    match name {
        "table" => Some("db"),
        "simd.matmulFast" => Some("tensor"),
        n if n.starts_with("http.") => Some("http-server"),
        _ => None,
    }
}

/// The feature a standard type needs.
pub fn feature_of_type(name: &str) -> Option<&'static str> {
    match name {
        "DbError" | "Table" => Some("db"),
        "HttpRequest" | "HttpResponse" => Some("http-server"),
        _ => None,
    }
}

/// The members an official package gives a namespace or capability, for "did you mean" on an
/// unknown member (`http.jsn`, `db.fnd`): `("http", ..)` the functions of namespace `http`,
/// `("db", ..)` the methods of the `Db` capability.
pub fn members(owner: &str) -> &'static [&'static str] {
    match owner {
        "http" => &["empty", "json", "match", "text"],
        "db" => &["all", "delete", "findBy", "get", "insert", "update"],
        _ => &[],
    }
}

/// The member of `owner` closest to `name` (one or two letters off, or the same in another case).
pub fn nearest_member(owner: &str, name: &str) -> Option<&'static str> {
    let dist = |a: &str, b: &str| {
        let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
        let mut prev: Vec<usize> = (0..=b.len()).collect();
        for i in 1..=a.len() {
            let mut cur = vec![i];
            for j in 1..=b.len() {
                let sub = prev[j - 1] + usize::from(a[i - 1] != b[j - 1]);
                cur.push(sub.min(prev[j] + 1).min(cur[j - 1] + 1));
            }
            prev = cur;
        }
        prev[b.len()]
    };
    members(owner)
        .iter()
        .filter(|m| **m != name)
        .map(|m| {
            let (m_l, n_l) = (m.to_lowercase(), name.to_lowercase());
            // `fnd` for `findBy`: the letters of the name appear in order in the member
            let mut rest = m_l.chars();
            let abbreviated = n_l.chars().count() >= 3 && n_l.chars().all(|c| rest.any(|x| x == c));
            (if abbreviated { 1 } else { dist(&m_l, &n_l) }, *m)
        })
        .filter(|(d, _)| *d <= 2 && *d < name.chars().count())
        .min()
        .map(|(_, m)| m)
}

/// The advice for a name that is not a member of a package's namespace or capability but is a
/// known mistake: `(hint, fix)`.
pub fn member_advice(owner: &str, name: &str) -> Option<(&'static str, &'static str)> {
    match (owner, name) {
        ("db", "table") => Some((
            "`table` is a global function, not a method of `db`: it only names a table, and `db.get`, `db.all`, `db.insert` ... take it as their first argument.",
            "const notes: Table<Note> = table(\"notes\");",
        )),
        ("http", "ok" | "send" | "respond" | "response" | "reply") => Some((
            "A response is made by `http.json(status, json)`, `http.text(status, text)` or `http.empty(status)`.",
            "http.json(200, json.encode(value))",
        )),
        _ => None,
    }
}
