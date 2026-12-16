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
    assert!(lines.contains(&"pass  testAdd"), "{stdout}");
    // `db: Db` tests, each with its own in-memory database
    assert!(lines.contains(&"pass  testInsertOnce"), "{stdout}");
    assert!(lines.contains(&"pass  testInsertAgain"), "{stdout}");
    assert!(lines.contains(&"fail  testWrong"), "{stdout}");
    assert!(lines.contains(&"tests/test-command/math.test.marmot.ts:6:38  assertEqual: expected 5, got 4"), "{stdout}");
    assert!(lines.contains(&"fail  testStop"), "{stdout}");
    assert!(
        lines.iter().any(|l| l.starts_with("crashed: marmot: int result 9007199254740993 is not exact as a TS number")),
        "{stdout}"
    );
    // a test's clock is fixed and its randomness seeded (tests/test-command/fakes.test.marmot.ts)
    assert!(lines.contains(&"pass  testFixedClock"), "{stdout}");
    assert!(lines.contains(&"pass  testSeededIds"), "{stdout}");
    assert!(lines.contains(&"result: 5 passed, 2 failed, 0 files did not compile"), "{stdout}");
    assert!(!stdout.contains("memory error"), "{stdout}");
    assert_eq!(res.status.code(), Some(1));
}
