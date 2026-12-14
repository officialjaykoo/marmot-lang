//! `marmot test`: runs test functions natively, reports each failing check at its source line, and
//! a runtime stop (an int TS would round) fails only its own test; a `db: Db` test gets a fresh database.
//! Runs in check mode (`MARMOT_RC_CHECK=1`): a memory error would stop a test and change the counts.

use std::path::Path;
use std::process::Command;

#[test]
fn marmot_test_reports_passes_failures_and_stops() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let res = Command::new(env!("CARGO_BIN_EXE_marmot"))
        .args(["test", "tests/test-command"])
        .current_dir(&root)
        .env("MARMOT_RC_CHECK", "1")
        .output()
        .expect("marmot runs");
    let stdout = String::from_utf8_lossy(&res.stdout);
    let lines: Vec<&str> = stdout.lines().map(str::trim).collect();
    assert!(lines.contains(&"통과  testAdd"), "{stdout}");
    // `db: Db` tests, each with its own in-memory database
    assert!(lines.contains(&"통과  testInsertOnce"), "{stdout}");
    assert!(lines.contains(&"통과  testInsertAgain"), "{stdout}");
    assert!(lines.contains(&"실패  testWrong"), "{stdout}");
    assert!(lines.contains(&"tests/test-command/math.test.marmot.ts:6:38  assertEqual: 기대 5, 실제 4"), "{stdout}");
    assert!(lines.contains(&"실패  testStop"), "{stdout}");
    assert!(
        lines.iter().any(|l| l.starts_with("실행 중 멈춤: marmot: int result not exact as a TS number")),
        "{stdout}"
    );
    assert!(lines.contains(&"결과: 통과 3 · 실패 2 · 컴파일 실패 파일 0"), "{stdout}");
    assert!(!stdout.contains("memory error"), "{stdout}");
    assert_eq!(res.status.code(), Some(1));
}
