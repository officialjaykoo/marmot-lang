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
