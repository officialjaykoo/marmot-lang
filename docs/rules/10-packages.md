# Packages, official packages and native code

## Packages
A package is a git repository of `.marmot.ts` files. `marmot add <git url>@<tag> [--as name]` records it in `marmot.json` (`dependencies`) and pins it in `marmot.lock` (commit and content hash); `marmot fetch` downloads what the lock lists. A file imports `name/file.marmot.ts`. Permissions of `marmot.json` are checked per package at compile time (E304).

## The core stays small: official packages (E305)
The core is fs, JSON, strings, collections, regular expressions, the HTTP client (`net`), workers, FFI and the typed arrays with the bit-exact `simd.matmul`. Three heavy, rarely used parts are official packages:

| Package | Feature | Gives | `marmot add` |
|---|---|---|---|
| `sqlite` | `db` | `db: Db`, `table`, `Table<T>`, `DbError` (SQLite) | `marmot add https://github.com/officialjaykoo/marmot-sqlite@v0.1.0 --as sqlite` |
| `http-server` | `http-server` | `handle`, `HttpRequest`, `HttpResponse`, `http.match/json/text/empty` (tiny_http) | `marmot add https://github.com/officialjaykoo/marmot-http-server@v0.1.0 --as http-server` |
| `tensor` | `tensor` | `tensor.*`, `Tensor<[R, C]>` (E220), `simd.matmulFast` (gemm) | `marmot add https://github.com/officialjaykoo/marmot-tensor@v0.1.0 --as tensor` |

Using one of these names without the package is **MARMOT-E305**; the message has the exact `marmot add` line. With the package, nothing else changes: the same names, types, effects (`db` read/write, `net`) and permissions. The packages' documents (reference, rules, tests, examples) live in their repositories. `marmot add` (and `marmot fetch`) copies each package's `docs/reference.md` to `docs/packages/<name>.md` of your project, next to your code, and `marmot explain sqlite` (or `http-server`, `tensor`; also `db` and `http`) prints the same page from the locked package: read it before using the package. An unknown member of `db` or `http` (E205) suggests the nearest real name.

## Native packages
A package may carry Rust code for the runtime. Its own `marmot.json`:

```json
{ "name": "sqlite", "provides": ["db"],
  "native": { "cargo": "native/Cargo.toml", "modules": ["native/db.rs"] } }
```
- `provides`: the official features the checker accepts once the package is in the project (`db`, `http-server`, `tensor`). `prelude`: a marmot file the compiler adds as the `tensor` module.
- `native.modules`: Rust files that are **modules of the runtime** (`crates/marmot-rt`; each starts with `use super::*;` like every runtime file, defines its `#[no_mangle] extern "C" fn marmot_*` functions the compiled code calls, and `pub(crate) fn register()`). `native.cargo`: a `Cargo.toml` whose `[dependencies]` are added to the runtime's; a `Cargo.lock` next to it pins their versions.
- The runtime has one extension point, `src/ext.rs` (`ext_init`), and hooks in `src/hooks.rs` (a database package joins the units the runtime opens around a request or a worker message).
- **Build:** a program that uses no native package links `libmarmot_rt.a` next to `marmot` (the core runtime: no SQLite, no HTTP server, no gemm). A program that uses one (its feature is used by the checked code, or it imports its files) gets a runtime built by `marmot build` on first use: it copies the runtime crate into the cache (`~/.marmot/cache/native/<key>`), replaces `ext.rs` with a generated file declaring the packages' modules, merges the dependencies and runs `cargo build --release`. The key is the runtime source, the packages' content hashes, `rustc -vV` and the target, so the same inputs give the same library and later builds find it. It needs `cargo` and the runtime source (`crates/marmot-rt` of the marmot repository; `MARMOT_RT_SRC` names another place).
- Effects and permissions are inferred from the capability calls in marmot source, so they work unchanged for native packages (a C-declared function states its effects with capability parameters; a native package's functions are the standard names the checker already knows).
