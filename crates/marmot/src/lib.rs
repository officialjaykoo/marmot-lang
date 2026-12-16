//! MarmotLang compiler library: parse (oxc) → Marmot IR → verify → native code (Cranelift).

pub mod cells;
pub mod check;
pub mod closures;
pub mod decreases;
pub mod diag;
pub mod effects;
pub mod errors;
pub mod explain;
pub mod fill;
pub mod flow;
pub mod ir;
pub mod json;
pub mod linear;
pub mod loops;
pub mod mutation;
pub mod native;
pub mod official;
pub mod program;
pub mod reference;
pub mod std;
pub mod syntax;
pub mod tensor;

use diag::Diagnostic;
use program::Program;

/// Result of checking one source file on its own (imports cannot be resolved).
pub struct Checked {
    pub module: ir::Module,
    pub diags: Vec<Diagnostic>,
}

/// Loads `entry` and everything it imports through `read`, and runs every verification stage.
/// Diagnostics end up in `Program::diags`, sorted, per file. `Err` if `entry` cannot be read.
pub fn check_program(entry: &str, read: &dyn Fn(&str) -> Result<String, String>) -> Result<Program, String> {
    check_program_with(entry, read, None)
}

/// [`check_program`], and with the permissions of `marmot.json` (`policy`), the effects every
/// function has must be allowed for its package (MARMOT-E304).
pub fn check_program_with(
    entry: &str,
    read: &dyn Fn(&str) -> Result<String, String>,
    policy: Option<&effects::Policy>,
) -> Result<Program, String> {
    check_program_ext(entry, read, policy, &program::Extensions::default())
}

/// [`check_program_with`] for a program that uses packages: `ext` is what they provide (the
/// features that the checker accepts, the source of the `tensor` module).
pub fn check_program_ext(
    entry: &str,
    read: &dyn Fn(&str) -> Result<String, String>,
    policy: Option<&effects::Policy>,
    ext: &program::Extensions,
) -> Result<Program, String> {
    let mut prog = program::load_with(entry, read, ext)?;
    let mut checker = check::Checker::new();
    checker.check_program(&mut prog);
    for (m, d) in checker.diags {
        prog.diags[m].push(d);
    }
    // permissions only for a program the checker accepted (effects of code with errors would
    // be guesses)
    if let Some(policy) = policy {
        if prog.error_count() == 0 {
            let found = effects::infer(&prog);
            for (m, d) in effects::enforce(&prog, &found, policy) {
                prog.diags[m].push(d);
            }
        }
    }
    for diags in &mut prog.diags {
        diags.dedup();
        diag::sort(diags);
        diags.dedup_by(|a, b| a.code == b.code && a.span == b.span);
        // an edit is exact only for code the checker understood: none over another error that
        // has no edit (e.g. a `return;` the lowering dropped inside a `forEach` body), except
        // the errors the edit resolves. Warnings (a loop not shown to end) say nothing about
        // whether the code was understood.
        let unfixed: Vec<(diag::Span, &str)> =
            diags.iter().filter(|d| d.edit.is_none() && !d.warning).map(|d| (d.span, d.code)).collect();
        for d in diags.iter_mut() {
            let over = |e: &diag::Edit| {
                unfixed
                    .iter()
                    .any(|(s, code)| e.span.start <= s.start && s.end <= e.span.end && !e.resolves.contains(code))
            };
            if d.edit.as_ref().is_some_and(over) {
                d.edit = None;
            }
        }
    }
    Ok(prog)
}

/// [`check_source`] with what packages provide (`program::Extensions::all_official()` in tests).
pub fn check_source_ext(file: &str, src: &str, ext: &program::Extensions) -> Checked {
    let wanted = program::normalize(file);
    let read = |p: &str| if p == wanted { Ok(src.to_string()) } else { Err("checking a single file".to_string()) };
    match check_program_ext(file, &read, None, ext) {
        Ok(mut prog) => {
            Checked { module: prog.modules.swap_remove(prog.entry), diags: prog.diags.swap_remove(prog.entry) }
        }
        Err(_) => Checked { module: syntax::parse_and_lower(file, src).module, diags: Vec::new() },
    }
}

/// Checks one source text as a program of one file.
pub fn check_source(file: &str, src: &str) -> Checked {
    let wanted = program::normalize(file);
    let read = |p: &str| if p == wanted { Ok(src.to_string()) } else { Err("checking a single file".to_string()) };
    match check_program(file, &read) {
        Ok(mut prog) => {
            Checked { module: prog.modules.swap_remove(prog.entry), diags: prog.diags.swap_remove(prog.entry) }
        }
        Err(_) => Checked { module: syntax::parse_and_lower(file, src).module, diags: Vec::new() },
    }
}

/// `marmot check --effects`: the inferred effects of each function, per module.
pub fn effects_report(prog: &Program) -> Vec<(String, String)> {
    let found = effects::infer(prog);
    (0..prog.modules.len())
        .filter(|&m| effects::package_of(prog, m).is_some())
        .map(|m| (prog.files[m].path.clone(), effects::report(prog, &found, m)))
        .collect()
}

/// Native backend: the object file of a checked program (link it with the runtime library `marmot-rt`).
pub fn build_native(prog: &Program) -> Result<Vec<u8>, String> {
    native::build_object(prog, false)
}

/// Native backend for `marmot test`: the program runs the test function named by its first argument.
pub fn build_native_tests(prog: &Program) -> Result<Vec<u8>, String> {
    native::build_object(prog, true)
}
