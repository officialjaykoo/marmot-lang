//! MarmotLang compiler library: parse (oxc) → MMX-IR → verify → TS backend.

pub mod check;
pub mod diag;
pub mod flow;
pub mod ir;
pub mod json;
pub mod std;
pub mod syntax;
pub mod ts;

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

/// `mmx check --effects`: each function's capabilities. Capabilities only arrive as parameters
/// (no globals, no storing), so a function's parameter list is its complete effect set.
pub fn effects_report(module: &ir::Module) -> String {
    let mut lines: Vec<String> = module
        .items
        .iter()
        .filter_map(|it| match it {
            ir::Item::Fn(f) => {
                let params = f.params.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ");
                let caps = f
                    .params
                    .iter()
                    .filter(|p| matches!(p.ty, ir::Ty::Cap(_)))
                    .map(|p| p.name.as_str())
                    .collect::<Vec<_>>();
                let caps = if caps.is_empty() { "(순수)".to_string() } else { caps.join(", ") };
                Some(format!("{}({params}): {caps}\n", f.name))
            }
            _ => None,
        })
        .collect();
    lines.sort();
    lines.concat()
}

/// TS backend: (relative path, contents) of every generated file for module `stem`.
pub fn build_ts(module: &ir::Module, stem: &str) -> Result<Vec<(String, String)>, String> {
    ts::build(module, stem)
}
