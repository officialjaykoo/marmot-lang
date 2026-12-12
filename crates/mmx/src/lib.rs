//! MarmotLang compiler library: parse (oxc) → MMX-IR → verify → TS backend.

pub mod check;
pub mod diag;
pub mod flow;
pub mod ir;
pub mod json;
pub mod std;
pub mod syntax;

use diag::Diagnostic;

/// Result of checking one source file.
pub struct Checked {
    pub module: ir::Module,
    pub diags: Vec<Diagnostic>,
}

/// Runs every verification stage that exists so far on one `.mmx.ts` source.
pub fn check_source(file: &str, src: &str) -> Checked {
    let lowered = syntax::parse_and_lower(file, src);
    let mut module = lowered.module;
    let mut diags = lowered.diags;
    let mut checker = check::Checker::new();
    checker.check_module(&mut module);
    diags.extend(checker.diags);
    diags.dedup();
    diag::sort(&mut diags);
    diags.dedup_by(|a, b| a.code == b.code && a.span == b.span);
    Checked { module, diags }
}

/// `mmx check --effects`: each function's capabilities (filled in by the effects stage).
pub fn effects_report(_module: &ir::Module) -> String {
    String::new()
}

/// TS backend: (relative path, contents) of every generated file.
pub fn build_ts(_module: &ir::Module, _name: &str) -> Result<Vec<(String, String)>, String> {
    Err("TS 뒷단은 아직 없습니다 (4단계)".to_string())
}
