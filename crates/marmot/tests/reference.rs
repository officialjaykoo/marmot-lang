//! `docs/reference/` is generated from the std definitions: every name resolves, every example
//! passes the verifier, and the committed pages equal the generated ones.
//! `MARMOT_UPDATE_REFERENCE=1 cargo test -p marmot --test reference` rewrites them (same as `marmot doc`).

use std::path::Path;

#[test]
fn every_example_passes_the_verifier() {
    let mut bad = Vec::new();
    for (name, ex) in marmot::reference::examples() {
        let src = marmot::reference::example_program(&ex);
        let d = marmot::check_source("ex.marmot.ts", &src).diags;
        if !d.is_empty() {
            bad.push(format!("{name}: {ex}\n  {:?}", d.iter().map(|d| (d.code, &d.message)).collect::<Vec<_>>()));
        }
    }
    assert!(bad.is_empty(), "examples fail the checker:\n{}", bad.join("\n"));
}

#[test]
fn committed_reference_is_up_to_date() {
    let pages = marmot::reference::pages().unwrap_or_else(|e| panic!("generating the reference failed:\n{e}"));
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/reference");
    if std::env::var_os("MARMOT_UPDATE_REFERENCE").is_some() {
        std::fs::create_dir_all(&dir).expect("mkdir");
        for (name, text) in &pages {
            std::fs::write(dir.join(name), text).expect("write");
        }
    }
    let mut stale = Vec::new();
    for (name, text) in &pages {
        let have = std::fs::read_to_string(dir.join(name)).unwrap_or_default().replace("\r\n", "\n");
        if &have != text {
            stale.push(name.clone());
        }
    }
    assert!(
        stale.is_empty(),
        "docs/reference/ differs from the generated pages: {stale:?}\nregenerate with `marmot doc` or MARMOT_UPDATE_REFERENCE=1 cargo test -p marmot --test reference"
    );
}
