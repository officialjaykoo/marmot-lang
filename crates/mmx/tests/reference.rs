//! `docs/reference/` is generated from the std definitions: every name resolves, every example
//! passes the verifier, and the committed pages equal the generated ones.
//! `MMX_UPDATE_REFERENCE=1 cargo test -p mmx --test reference` rewrites them (same as `mmx doc`).

use std::path::Path;

#[test]
fn every_example_passes_the_verifier() {
    let mut bad = Vec::new();
    for (name, ex) in mmx::reference::examples() {
        let src = mmx::reference::example_program(&ex);
        let d = mmx::check_source("ex.mmx.ts", &src).diags;
        if !d.is_empty() {
            bad.push(format!("{name}: {ex}\n  {:?}", d.iter().map(|d| (d.code, &d.message)).collect::<Vec<_>>()));
        }
    }
    assert!(bad.is_empty(), "예가 검증기를 통과하지 못합니다:\n{}", bad.join("\n"));
}

#[test]
fn committed_reference_is_up_to_date() {
    let pages = mmx::reference::pages().unwrap_or_else(|e| panic!("레퍼런스 생성 실패:\n{e}"));
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/reference");
    if std::env::var_os("MMX_UPDATE_REFERENCE").is_some() {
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
        "docs/reference/가 생성 결과와 다릅니다: {stale:?}\n`mmx doc`이나 MMX_UPDATE_REFERENCE=1 cargo test -p mmx --test reference로 다시 만드세요"
    );
}
