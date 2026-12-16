//! The `tensor` namespace and the `Tensor<[R, C]>` type (the `tensor` package): a
//! module written in marmot (the package's `tensor.marmot.ts`), added to a program that mentions
//! them, the way the built-in `Error` is. The shape check is the checker's ordinary generic
//! unification over a tuple of dimensions (`Ty::dim`), so a mismatch is a type error.

use crate::ir::*;
use crate::program::Program;

pub const STD_ID: &str = "std/tensor";
pub const TENSOR: &str = "Tensor";

/// The checked name of the prelude function behind `tensor.<name>`.
pub fn fn_name(name: &str) -> String {
    format!("{STD_ID}{QUAL}tensor${name}")
}

/// Whether some file of the program uses tensors (a cheap text test: a false hit only adds
/// the module).
pub fn needed(p: &Program) -> bool {
    p.files.iter().any(|f| f.src.contains("tensor.") || f.src.contains("Tensor<"))
}

pub fn std_module(source: &str) -> Module {
    let mut m = crate::syntax::parse_and_lower(STD_ID, source).module;
    m.file = STD_ID.into();
    m
}
