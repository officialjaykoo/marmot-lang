//! `tests/ffi/edges`: a C library (compiled here with the C compiler on the PATH, `gcc` or `cc`,
//! and `ar`) gives awkward answers — bytes that are not UTF-8, NULL, a `bool` byte of 2 with junk
//! in the rest of the register, NaN, infinities, -0, the int64 ends, a buffer it changes later —
//! and takes awkward arguments (an inner NUL, an empty string, 200 000 bytes). Every value must
//! come back a valid marmot value, the program must free everything and pass check mode.
//! Skipped (with a message) when there is no C compiler or `ar`.

use std::path::Path;
use std::process::Command;

fn tool(names: &[&str]) -> Option<String> {
    names
        .iter()
        .find(|n| Command::new(n).arg("--version").output().is_ok_and(|o| o.status.success()))
        .map(|n| n.to_string())
}

#[test]
fn c_boundary_edges() {
    let (Some(cc), Some(ar)) = (tool(&["gcc", "cc"]), tool(&["ar"])) else {
        eprintln!("skipped: no C compiler (gcc, cc) or ar on the PATH");
        return;
    };
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/ffi/edges");
    let dir = std::env::temp_dir().join(format!("marmot-ffi-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let obj = dir.join("edges.o");
    let st = Command::new(&cc).args(["-O2", "-c"]).arg(root.join("edges.c")).arg("-o").arg(&obj).status();
    assert!(st.is_ok_and(|s| s.success()), "C compile");
    let st = Command::new(&ar).arg("rcs").arg(dir.join("libedges.a")).arg(&obj).status();
    assert!(st.is_ok_and(|s| s.success()), "ar");
    let out = Command::new(env!("CARGO_BIN_EXE_marmot"))
        .arg("build")
        .arg(root.join("main.marmot.ts"))
        .arg("--out")
        .arg(dir.join("bin"))
        .args(["--link", "edges", "--link-dir"])
        .arg(&dir)
        .output()
        .expect("marmot build");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let exe = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let want = std::fs::read_to_string(root.join("expected.txt")).expect("expected.txt").replace("\r\n", "\n");
    for rc in [false, true] {
        let mut cmd = Command::new(&exe);
        cmd.env("MARMOT_LEAK_CHECK", "1");
        if rc {
            cmd.env("MARMOT_RC_CHECK", "1");
        }
        let res = cmd.output().expect("runs");
        let err = String::from_utf8_lossy(&res.stderr);
        assert_eq!(res.status.code(), Some(0), "{err}");
        assert!(err.starts_with("marmot: live objects: 0\n"), "{err}");
        assert_eq!(String::from_utf8_lossy(&res.stdout), want);
    }
    // a C int64 TS would round (INT64_MAX) stops the program instead of changing silently
    let res = Command::new(&exe).arg("max").output().expect("runs");
    assert_eq!(res.status.code(), Some(101));
    let err = String::from_utf8_lossy(&res.stderr);
    assert!(err.starts_with("marmot: int result 9223372036854775807 is not exact as a TS number"), "{err}");
    // `marmot run` takes the linker options before the file
    let res = Command::new(env!("CARGO_BIN_EXE_marmot"))
        .args(["run", "--link", "edges", "--link-dir"])
        .arg(&dir)
        .arg(root.join("main.marmot.ts"))
        .output()
        .expect("marmot run");
    assert!(res.status.success(), "{}", String::from_utf8_lossy(&res.stderr));
    assert_eq!(String::from_utf8_lossy(&res.stdout), want);
    // without the library: the link fails and says to give it
    let res = Command::new(env!("CARGO_BIN_EXE_marmot"))
        .arg("run")
        .arg(root.join("main.marmot.ts"))
        .output()
        .expect("marmot run");
    assert_eq!(res.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&res.stderr).contains("--link name"), "{}", String::from_utf8_lossy(&res.stderr));
    let _ = std::fs::remove_dir_all(&dir);
}
