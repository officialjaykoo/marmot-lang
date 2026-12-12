//! MarmotLang compiler library: parse (oxc) → MMX-IR → verify → TS backend.

pub mod diag;
pub mod ir;
pub mod json;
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
    let mut diags = lowered.diags;
    diag::sort(&mut diags);
    Checked { module: lowered.module, diags }
}

/// `mmx check --effects`: each function's capabilities (filled in by the effects stage).
pub fn effects_report(_module: &ir::Module) -> String {
    String::new()
}

/// TS backend: (relative path, contents) of every generated file.
pub fn build_ts(_module: &ir::Module, _name: &str) -> Result<Vec<(String, String)>, String> {
    Err("TS 뒷단은 아직 없습니다 (4단계)".to_string())
}
