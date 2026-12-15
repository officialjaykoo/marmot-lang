//! `marmot init`: the scaffold passes `marmot check` and `marmot test`, runs, and a second
//! `init` changes nothing (files that exist are kept).

use std::path::PathBuf;
use std::process::Command;

fn marmot(dir: &std::path::Path, args: &[&str]) -> (i32, String) {
    let res = Command::new(env!("CARGO_BIN_EXE_marmot")).current_dir(dir).args(args).output().expect("marmot runs");
    let text = format!("{}{}", String::from_utf8_lossy(&res.stdout), String::from_utf8_lossy(&res.stderr));
    (res.status.code().unwrap_or(-1), text)
}

fn fresh(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("init_command").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("tmp dir");
    dir
}

#[test]
fn init_makes_a_project_that_verifies() {
    let dir = fresh("proj");
    let (code, out) = marmot(&dir, &["init"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("6 created, 0 kept"), "{out}");
    for f in ["AGENTS.md", "intent.md", "VERIFIED.md", "main.marmot.ts", "main.test.marmot.ts", "marmot.json"] {
        assert!(dir.join(f).is_file(), "{f} missing");
    }
    let main = std::fs::read_to_string(dir.join("main.marmot.ts")).expect("main");
    assert!(main.starts_with("// marmot: TS syntax, no async/Promise/npm\n"), "{main}");
    assert!(std::fs::read_to_string(dir.join("AGENTS.md"))
        .expect("agents")
        .contains("TS syntax, no async/Promise/npm"));

    let (code, out) = marmot(&dir, &["check", "main.marmot.ts"]);
    assert_eq!((code, out.contains("no errors")), (0, true), "{out}");
    let (code, out) = marmot(&dir, &["test"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("2 passed") || out.contains("passed"), "{out}");
    let (code, out) = marmot(&dir, &["run", "main.marmot.ts", "Ada"]);
    assert_eq!((code, out.as_str()), (0, "Hello, Ada!\n"));

    // a second run keeps everything, and what the user changed stays
    std::fs::write(dir.join("intent.md"), "mine\n").expect("write");
    let (code, out) = marmot(&dir, &["init"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("0 created, 6 kept"), "{out}");
    assert_eq!(std::fs::read_to_string(dir.join("intent.md")).expect("read"), "mine\n");
}

#[test]
fn init_is_deterministic_and_names_the_project_after_the_folder() {
    let (a, b) = (fresh("same-a"), fresh("same-b"));
    marmot(&a, &["init", "app"]);
    marmot(&b, &["init", "app"]);
    for f in ["AGENTS.md", "intent.md", "VERIFIED.md", "main.marmot.ts", "main.test.marmot.ts", "marmot.json"] {
        let (x, y) =
            (std::fs::read(a.join("app").join(f)).expect("a"), std::fs::read(b.join("app").join(f)).expect("b"));
        assert_eq!(x, y, "{f} differs between two runs");
    }
    let manifest = std::fs::read_to_string(a.join("app/marmot.json")).expect("manifest");
    assert!(manifest.contains("\"name\": \"app\""), "{manifest}");
}
