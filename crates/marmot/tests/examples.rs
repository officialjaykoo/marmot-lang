//! The examples check clean, and building is deterministic (AGENTS.md hard constraint 5): the
//! same source gives a byte-identical Marmot IR JSON dump and native object file.

use std::path::Path;

fn examples() -> Vec<String> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut out: Vec<String> = std::fs::read_dir(&dir)
        .expect("examples/ exists")
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.ends_with(".marmot.ts"))
        .collect();
    out.sort();
    out
}

fn read(p: &str) -> Result<String, String> {
    std::fs::read_to_string(p).map_err(|e| e.to_string())
}

#[test]
fn examples_check_clean_and_build_deterministically() {
    let all = examples();
    assert_eq!(all.len(), 6);
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    for name in &all {
        let path = dir.join(name).to_string_lossy().replace('\\', "/");
        let a = marmot::check_program(&path, &read).expect("loads");
        assert_eq!(a.error_count(), 0, "{name}: {:?}", a.diags);
        let b = marmot::check_program(&path, &read).expect("loads");
        assert_eq!(a.modules[0].to_json().pretty(), b.modules[0].to_json().pretty(), "{name}: IR dump differs");
        let oa = marmot::build_native(&a).expect("builds");
        let ob = marmot::build_native(&b).expect("builds");
        assert!(oa == ob, "{name}: object file differs");
    }
}
