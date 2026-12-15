//! Differential tests against Node: every `tests/diff/*.marmot.ts` is a TS program that both
//! marmot and Node run (`tests/diff/driver.mjs` calls its `main` and prints the returned `Exit`).
//! The programs use only TS syntax and TS built-ins (no marmot-only names), so the output Node
//! gives is the meaning marmot must have: stdout and exit code must be equal. marmot runs each
//! program three times: plain, with `MARMOT_LEAK_CHECK=1` (no heap value left at the end) and
//! with `MARMOT_RC_CHECK=1` (reference counts checked). Without `node` on the PATH the
//! comparison is skipped (the marmot runs still are); Node 22.7+ is needed to run TS.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn marmot(file: &Path, env: Option<&str>) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_marmot"));
    cmd.arg("run").arg(file);
    if let Some(var) = env {
        cmd.env(var, "1");
    }
    cmd.output().expect("run marmot")
}

fn node(file: &Path) -> Option<Output> {
    Command::new("node")
        .arg("--no-warnings")
        .arg("--experimental-transform-types")
        .arg(repo().join("tests/diff/driver.mjs"))
        .arg(file)
        .output()
        .ok()
}

#[test]
fn programs_print_what_node_prints() {
    let dir = repo().join("tests/diff");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .expect("tests/diff")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.to_string_lossy().ends_with(".marmot.ts"))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "no programs in tests/diff");
    // Node 22.7+ runs TS files (types stripped, enums transformed)
    let have_node = Command::new("node")
        .args(["--no-warnings", "--experimental-transform-types", "-e", ""])
        .output()
        .is_ok_and(|o| o.status.success());
    if !have_node {
        eprintln!("node_diff: no `node` that runs TS (22.7+), comparing with Node skipped");
    }
    let mut failures = Vec::new();
    for f in &files {
        let name = f.file_name().unwrap_or_default().to_string_lossy().to_string();
        let plain = marmot(f, None);
        let out = String::from_utf8_lossy(&plain.stdout).to_string();
        // an exception nothing catches: no output and exit code 1 in both
        let uncaught = String::from_utf8_lossy(&plain.stderr).contains("marmot: uncaught exception");
        if !plain.status.success() && out.is_empty() && !uncaught {
            failures.push(format!("{name}: marmot failed:\n{}", String::from_utf8_lossy(&plain.stderr)));
            continue;
        }
        for var in ["MARMOT_LEAK_CHECK", "MARMOT_RC_CHECK"] {
            let checked = marmot(f, Some(var));
            if checked.status.code() != plain.status.code() || checked.stdout != plain.stdout {
                failures.push(format!("{name}: with {var}=1:\n{}", String::from_utf8_lossy(&checked.stderr)));
            }
            let err = String::from_utf8_lossy(&checked.stderr);
            if var == "MARMOT_LEAK_CHECK" && !err.contains("live objects: 0") {
                failures.push(format!("{name}: heap values left:\n{err}"));
            }
        }
        if !have_node {
            continue;
        }
        let Some(n) = node(f) else { continue };
        let want = String::from_utf8_lossy(&n.stdout).to_string();
        if !n.status.success() && want.is_empty() && !uncaught {
            failures.push(format!("{name}: node failed:\n{}", String::from_utf8_lossy(&n.stderr)));
            continue;
        }
        if out != want || plain.status.code() != n.status.code() {
            failures.push(format!(
                "{name}: marmot and Node differ\n--- marmot (exit {:?})\n{out}--- node (exit {:?})\n{want}",
                plain.status.code(),
                n.status.code()
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}
