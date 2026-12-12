//! The 7 examples check clean, and building is deterministic (AGENTS.md hard constraint 5):
//! the same source gives byte-identical TS, MMX-IR JSON and file list.

use std::path::Path;

fn examples() -> Vec<(String, String)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut out: Vec<(String, String)> = std::fs::read_dir(&dir)
        .expect("examples/ exists")
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.ends_with(".mmx.ts"))
        .map(|n| {
            let src = std::fs::read_to_string(dir.join(&n)).expect("readable");
            (n, src)
        })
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
    assert_eq!(all.len(), 7);
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    for (name, _) in &all {
        let path = dir.join(name).to_string_lossy().replace('\\', "/");
        let stem = name.trim_end_matches(".mmx.ts");
        let a = mmx::check_program(&path, &read).expect("loads");
        assert_eq!(a.error_count(), 0, "{name}: {:?}", a.diags);
        let b = mmx::check_program(&path, &read).expect("loads");
        assert_eq!(a.modules[0].to_json().pretty(), b.modules[0].to_json().pretty(), "{name}: IR dump differs");
        let ta = mmx::build_ts(&a).expect("builds");
        let tb = mmx::build_ts(&b).expect("builds");
        assert_eq!(ta, tb, "{name}: TS output differs");
        let names: Vec<&str> = ta.iter().map(|(p, _)| p.as_str()).collect();
        let main_file = format!("{stem}.ts");
        let run_file = format!("{stem}.run.ts");
        assert_eq!(names, vec!["mmx_rt.ts", "mmx_types.ts", run_file.as_str(), main_file.as_str()]);
        for (_, text) in &ta[1..] {
            assert!(!text.contains(": any"), "{name}: `any` in output");
            assert!(!text.contains("as unknown as") && !text.contains("@ts-"), "{name}: type bypass in output");
        }
    }
}
