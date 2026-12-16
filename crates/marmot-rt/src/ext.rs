// The extension point for native packages (docs/rules/10-packages.md "Native packages").
//
// This is the core's version: nothing is added. When a program uses packages that carry native
// code (`marmot.json` of the package: `"native"`), `marmot build` makes a copy of this crate in
// its cache, puts the package's Rust modules next to the runtime's own (each is a module of
// this crate, `use super::*;`, like every file here), merges their `[dependencies]`, and
// replaces THIS file with a generated one that declares them and calls their `register()` from
// `ext_init`. Symbols the compiled code calls (`marmot_db_get`, `marmot_serve`, ...) are
// `#[no_mangle]` functions of those modules, so a program that does not use a package never
// links, or even mentions, them.

#[allow(unused_imports)]
use super::*;

/// Called once, first thing when the program starts (before `main`), on the main thread.
pub(crate) fn ext_init() {}
