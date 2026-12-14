//! `marmot fix`: applies the diagnostics' exact edits to the named file, round after round, and
//! checks again. `tests/fix/before.marmot.ts` becomes `tests/fix/after.marmot.ts` byte for byte, which
//! passes the check; a second run changes nothing (deterministic, no edit left).

use std::path::{Path, PathBuf};
use std::process::Command;

fn marmot(args: &[&str]) -> (i32, String) {
    let res = Command::new(env!("CARGO_BIN_EXE_marmot")).args(args).output().expect("marmot runs");
    (res.status.code().unwrap_or(-1), String::from_utf8_lossy(&res.stdout).into_owned())
}

fn work(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("fix_command");
    std::fs::create_dir_all(&dir).expect("tmp dir");
    dir.join(name)
}

fn read(p: &Path) -> String {
    std::fs::read_to_string(p).expect("read").replace("\r\n", "\n")
}

#[test]
fn marmot_fix_applies_every_edit_and_checks_again() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let file = work("habits.marmot.ts");
    std::fs::write(&file, read(&root.join("tests/fix/before.marmot.ts"))).expect("copy");
    let path = file.to_string_lossy().into_owned();

    let (code, out) = marmot(&["fix", &path]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("applied 12 edits, no errors"), "{out}");
    assert_eq!(read(&file), read(&root.join("tests/fix/after.marmot.ts")));
    // the copy (`const zs = ys;`) and the field rewrites change what TS would do: said so
    assert!(out.contains("habits.marmot.ts:29: it copies"), "{out}");
    assert!(out.contains("habits.marmot.ts:28: it builds a new inner record"), "{out}");

    let (code, out) = marmot(&["fix", &path]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("applied 0 edits, no errors"), "{out}");
    assert_eq!(read(&file), read(&root.join("tests/fix/after.marmot.ts")));
}

#[test]
fn marmot_fix_leaves_what_has_no_exact_edit() {
    // a `return` inside forEach means "next element": for...of would leave the function, so
    // there is no edit; `==` next to it is still fixed
    let src = "export function f(xs: int[]): int {\n  let t = 0;\n  xs.forEach((x) => {\n    if (x == 0) {\n      return;\n    }\n    t += x;\n  });\n  return t;\n}\n";
    let file = work("partial.marmot.ts");
    std::fs::write(&file, src).expect("write");
    let path = file.to_string_lossy().into_owned();
    let (code, out) = marmot(&["fix", &path]);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("applied 1 edit; fix the remaining errors by hand"), "{out}");
    assert!(out.contains("MARMOT-E205"), "{out}");
    assert_eq!(read(&file), src.replace("x == 0", "x === 0"));

    // the JSON report carries the edit for editors
    let (_, json) = marmot(&["check", "--format", "json", &path]);
    assert!(!json.contains("\"edit\""), "{json}");
    std::fs::write(&file, "export function f(a: int): boolean { return a == 1; }\n").expect("write");
    let (_, json) = marmot(&["check", "--format", "json", &path]);
    assert!(json.contains("\"edit\"") && json.contains("\"text\": \"===\""), "{json}");
    assert!(json.contains("\"column\": 47") && json.contains("\"end_column\": 49"), "{json}");
}
