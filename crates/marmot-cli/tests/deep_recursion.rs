//! Recursion that shrinks an argument always ends, but it can be deep on a big input: the
//! program runs on a thread with a big stack (256 MiB reserved), so a million levels work. On
//! Windows a recursion deeper than the stack stops with a message and exit code 101 (the
//! runtime's other stops use 101 too) instead of a silent crash.

use std::process::Command;

const PROGRAM: &str = r#"
function down(n: int): int {
  if (n <= 0) {
    return 0;
  }
  return 1 + down(n - 1);
}

export function main(cli: Cli): Exit {
  const n = unwrapOr(toInt(unwrapOr(cli.args.at(0), "0")), 0);
  return { code: 0, stdout: `${down(n)}\n`, stderr: "" };
}
"#;

#[test]
fn deep_recursion_runs_and_too_deep_stops_with_a_message() {
    let dir = std::env::temp_dir().join(format!("marmot-deep-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("deep.marmot.ts");
    std::fs::write(&src, PROGRAM).expect("write program");
    let out = Command::new(env!("CARGO_BIN_EXE_marmot"))
        .arg("build")
        .arg(&src)
        .arg("--out")
        .arg(dir.join("bin"))
        .output()
        .expect("marmot build");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let exe = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let res = Command::new(&exe).arg("1000000").env("MARMOT_LEAK_CHECK", "1").output().expect("runs");
    let err = String::from_utf8_lossy(&res.stderr);
    assert_eq!(res.status.code(), Some(0), "{err}");
    assert_eq!(String::from_utf8_lossy(&res.stdout), "1000000\n");
    assert!(err.starts_with("marmot: live objects: 0\n"), "{err}");
    if cfg!(windows) {
        let res = Command::new(&exe).arg("100000000").output().expect("runs");
        assert_eq!(res.status.code(), Some(101));
        // the message, then the innermost calls (what recursed) and how many are not shown
        let err = String::from_utf8_lossy(&res.stderr);
        assert!(err.starts_with("marmot: stack overflow (recursion too deep)\n    at "), "{err}");
        assert!(err.contains("\n    ...\n"), "{err}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
