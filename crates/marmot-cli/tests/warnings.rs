//! Warnings (a loop or recursion not shown to end) are reported but do not fail `check`,
//! `build` or `run`; `--strict` turns them into errors. The JSON report gives each diagnostic's
//! severity.

use std::path::{Path, PathBuf};
use std::process::Command;

fn marmot(args: &[&str]) -> (i32, String, String) {
    let res = Command::new(env!("CARGO_BIN_EXE_marmot")).args(args).output().expect("marmot runs");
    (
        res.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&res.stdout).into_owned(),
        String::from_utf8_lossy(&res.stderr).into_owned(),
    )
}

fn work(name: &str, src: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("warnings");
    std::fs::create_dir_all(&dir).expect("tmp dir");
    let p = dir.join(name);
    std::fs::write(&p, src).expect("write");
    p
}

const COLLATZ: &str = r#"function steps(n: int): int {
  let x = n;
  let k = 0;
  while (x !== 1) {
    x = x % 2 === 0 ? intDiv(x, 2) : 3 * x + 1;
    k++;
  }
  return k;
}

export function main(cli: Cli): Exit {
  return { code: 0, stdout: `${steps(6)}\n`, stderr: "" };
}
"#;

#[test]
fn warnings_do_not_fail_unless_strict() {
    let file = work("collatz.marmot.ts", COLLATZ);
    let path = file.to_string_lossy().into_owned();

    let (code, out, _) = marmot(&["check", &path]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("warning[MARMOT-E400]: cannot show that this loop ends"), "{out}");
    assert!(out.contains("no errors (1 warning)"), "{out}");

    let (code, out, _) = marmot(&["check", "--strict", &path]);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("error[MARMOT-E400]"), "{out}");
    assert!(out.contains(": 1 error"), "{out}");

    let (code, json, _) = marmot(&["check", "--format", "json", &path]);
    assert_eq!(code, 0, "{json}");
    let v: serde_json::Value = serde_json::from_str(&json).expect("json");
    assert_eq!(v["ok"], true, "{json}");
    assert_eq!(v["diagnostics"][0]["severity"], "WARNING", "{json}");
    assert!(v["diagnostics"][0]["fix"].as_str().unwrap_or_default().contains("decreases("), "{json}");
    let (code, json, _) = marmot(&["check", "--strict", "--format", "json", &path]);
    assert_eq!(code, 1, "{json}");
    assert!(json.contains("\"severity\": \"ERROR\""), "{json}");

    // run: the warning goes to stderr, the program runs
    let (code, out, err) = marmot(&["run", &path]);
    assert_eq!((code, out.as_str()), (0, "8\n"), "{err}");
    assert!(err.contains("warning[MARMOT-E400]"), "{err}");
    let (code, _, err) = marmot(&["run", "--strict", &path]);
    assert_eq!(code, 1, "{err}");
}

#[test]
fn endless_recursion_is_an_error() {
    let src = "export function f(n: int): int {\n  return f(n - 1);\n}\n";
    let path = work("forever.marmot.ts", src).to_string_lossy().into_owned();
    let (code, out, _) = marmot(&["check", &path]);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("error[MARMOT-E405]: every path through `f` calls it again"), "{out}");
}
