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

#[test]
fn examples_check_clean_and_build_deterministically() {
    let all = examples();
    assert_eq!(all.len(), 7);
    for (name, src) in &all {
        let file = format!("examples/{name}");
        let stem = name.trim_end_matches(".mmx.ts");
        let a = mmx::check_source(&file, src);
        assert!(a.diags.is_empty(), "{name}: {:?}", a.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
        let b = mmx::check_source(&file, src);
        assert_eq!(a.module.to_json().pretty(), b.module.to_json().pretty(), "{name}: IR dump differs");
        let ta = mmx::build_ts(&a.module, stem).expect("builds");
        let tb = mmx::build_ts(&b.module, stem).expect("builds");
        assert_eq!(ta, tb, "{name}: TS output differs");
        let names: Vec<&str> = ta.iter().map(|(p, _)| p.as_str()).collect();
        let main_file = format!("{stem}.ts");
        let run_file = format!("{stem}.run.ts");
        assert_eq!(names, vec!["mmx_rt.ts", run_file.as_str(), main_file.as_str()]);
        let main = &ta[2].1;
        assert!(!main.contains(": any"), "{name}: `any` in output");
        assert!(!main.contains("as unknown as") && !main.contains("@ts-"), "{name}: type bypass in output");
    }
}
