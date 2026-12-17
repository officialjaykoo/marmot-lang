//! Records, for `marmot build`, how to link a program without rustc on this host (Windows gnu,
//! Linux, macOS): the C linker driver and the system libraries the runtime static library
//! (`marmot-rt`) needs, as rustc reports them with `--print native-static-libs`.
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    // the commit the binary was built from (no date: the same commit gives the same text).
    // `.git/HEAD` holds only `ref: refs/heads/<branch>` and does not change on a commit, so the
    // branch's own ref file and `packed-refs` are watched too (a new commit rewrites one of them).
    let git = |args: &[&str]| {
        Command::new("git")
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
    };
    for what in ["HEAD", "packed-refs"] {
        if let Some(p) = git(&["rev-parse", "--git-path", what]) {
            println!("cargo:rerun-if-changed={}", p);
        }
    }
    if let Some(r) = git(&["symbolic-ref", "-q", "HEAD"]) {
        if let Some(p) = git(&["rev-parse", "--git-path", &r]) {
            println!("cargo:rerun-if-changed={}", p);
        }
    }
    let commit = git(&["rev-parse", "--short=12", "HEAD"]).unwrap_or_else(|| "unknown".into());
    let dirty = git(&["status", "--porcelain", "--untracked-files=no"]).is_some_and(|s| !s.is_empty());
    println!("cargo:rustc-env=MARMOT_COMMIT={commit}{}", if dirty { "+dirty" } else { "" });
    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".into());
    let target = std::env::var("TARGET").unwrap_or_default();
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap_or_else(|_| ".".into()));
    println!("cargo:rustc-env=MARMOT_TARGET={target}");
    // The runtime crate and the lock file of this source tree: `marmot build` compiles programs
    // that use native packages against them (native.rs).
    let here = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default().replace('\\', "/");
    println!("cargo:rustc-env=MARMOT_RT_SRC={here}/../marmot-rt");
    println!("cargo:rustc-env=MARMOT_WORKSPACE_LOCK={here}/../../Cargo.lock");
    println!("cargo:rustc-env=MARMOT_DEFAULT_LINKER={}", linker(&rustc, &target));
    // Arguments before the program's object and after the runtime library, separated by `|`.
    let mut libs = native_libs(&rustc, &target, &out);
    // The probe above has no dependencies; the runtime's (getrandom, ring, rustls, mimalloc, and
    // SQLite from the `sqlite` package) also need these on Windows.
    if target.contains("windows") {
        libs.extend(
            ["-ladvapi32", "-lbcrypt", "-lcrypt32", "-lsecur32", "-lpsapi", "-lshell32", "-luser32"].map(String::from),
        );
    }
    let (pre, post) = match self_contained(&rustc, &target) {
        // What rustc itself gives the mingw gcc that ships with Rust: no LTO plugin, Rust's
        // start and end objects, and the mingw libraries that ship with it.
        Some((sc, lib)) => (
            vec![
                "-fno-use-linker-plugin".to_string(),
                "-m64".into(),
                "-nostartfiles".into(),
                "-nodefaultlibs".into(),
                format!("-L{sc}"),
                format!("{sc}/crt2.o"),
                format!("{lib}/rsbegin.o"),
            ],
            libs.into_iter()
                .chain(
                    ["-lgcc_eh", "-l:libpthread.a", "-lmsvcrt", "-lmingwex", "-lmingw32", "-lgcc"]
                        .into_iter()
                        .chain(["-lmsvcrt", "-lmingwex", "-luser32", "-lkernel32"])
                        .map(String::from),
                )
                .chain([format!("{lib}/rsend.o")])
                .collect(),
        ),
        None => (Vec::new(), libs),
    };
    // Smaller programs: drop unused sections and the symbol and debug tables (the runtime's
    // debug information is most of a debug build's size; programs carry none of their own).
    let mut post = post;
    if target.contains("apple") {
        post.push("-Wl,-dead_strip".into());
    } else {
        post.extend(["-Wl,--gc-sections".to_string(), "-s".into()]);
    }
    println!("cargo:rustc-env=MARMOT_LINK_PRE={}", pre.join("|"));
    println!("cargo:rustc-env=MARMOT_LINK_POST={}", post.join("|"));
}

/// What rustc reports a static library needs from the system (`-lkernel32 ...`).
fn native_libs(rustc: &str, target: &str, out: &Path) -> Vec<String> {
    let src = out.join("marmot_probe.rs");
    if std::fs::write(&src, "").is_err() {
        return Vec::new();
    }
    let res = Command::new(rustc)
        .args(["--crate-type", "staticlib", "--crate-name", "marmot_probe", "--target", target])
        .args(["--print", "native-static-libs", "--out-dir"])
        .arg(out)
        .arg(&src)
        .output();
    let Ok(res) = res else { return Vec::new() };
    let text = String::from_utf8_lossy(&res.stderr).into_owned();
    text.lines()
        .find_map(|l| l.split_once("native-static-libs: "))
        .map(|(_, libs)| libs.split_whitespace().map(String::from).collect())
        .unwrap_or_default()
}

fn target_dir(rustc: &str, target: &str) -> Option<PathBuf> {
    let s = Command::new(rustc).args(["--print", "sysroot"]).output().ok()?;
    let root = String::from_utf8_lossy(&s.stdout).trim().to_string();
    Some(Path::new(&root).join("lib/rustlib").join(target))
}

fn self_contained_gcc(rustc: &str, target: &str) -> Option<PathBuf> {
    if !target.ends_with("windows-gnu") {
        return None;
    }
    let gcc = target_dir(rustc, target)?.join("bin/self-contained/x86_64-w64-mingw32-gcc.exe");
    gcc.is_file().then_some(gcc)
}

/// The library folders that go with the mingw gcc that ships with Rust: (mingw, Rust).
fn self_contained(rustc: &str, target: &str) -> Option<(String, String)> {
    self_contained_gcc(rustc, target)?;
    let lib = target_dir(rustc, target)?.join("lib");
    let show = |p: &Path| p.display().to_string().replace('\\', "/");
    Some((show(&lib.join("self-contained")), show(&lib)))
}

/// The C linker driver: on windows-gnu the mingw gcc that ships with Rust (what rustc itself
/// links with), else `gcc` there and `cc` elsewhere.
fn linker(rustc: &str, target: &str) -> String {
    match self_contained_gcc(rustc, target) {
        Some(gcc) => gcc.display().to_string().replace('\\', "/"),
        None if target.contains("windows") => "gcc".into(),
        None => "cc".into(),
    }
}
