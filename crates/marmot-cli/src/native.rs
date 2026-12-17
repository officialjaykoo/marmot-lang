//! Native packages: a package may carry Rust modules of the runtime (`marmot.json` of the
//! package: `"native": { "modules": [...], "cargo": "native/Cargo.toml" }`). A program that uses
//! such a package gets its own runtime library: this module copies the runtime crate
//! (`crates/marmot-rt`) into the cache, replaces its extension point (`src/ext.rs`) with a
//! generated file that declares the packages' modules (each is a module of the runtime, like
//! every file in it), adds the packages' `[dependencies]` to its `Cargo.toml`, and builds it with
//! `cargo` (the way Go builds a cgo package: the toolchain of the host, once, cached by content).
//! A program that uses no native package never gets here: it links the core runtime that sits
//! next to `marmot`, and carries none of their code (docs/rules/10-packages.md).
//!
//! The cache key is everything the result depends on: the runtime's source, each package's
//! content hash, the Rust compiler and the target. The same inputs give the same library.

use std::path::{Path, PathBuf};
use std::process::Command;

use sha2::{Digest, Sha256};

use crate::packages::{cache_dir, content_hash, PackageInfo};

/// The runtime crate of this source tree (`MARMOT_RT_SRC` replaces it).
fn runtime_source() -> Result<PathBuf, String> {
    let dir =
        std::env::var_os("MARMOT_RT_SRC").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(env!("MARMOT_RT_SRC")));
    if dir.join("Cargo.toml").is_file() && dir.join("src/lib.rs").is_file() {
        Ok(dir)
    } else {
        Err(format!(
            "a package with native code needs the runtime's source (crates/marmot-rt of the marmot repository), \
             which is not at {}: set MARMOT_RT_SRC to it",
            dir.display()
        ))
    }
}

/// Every file of `dir` as (`/` path relative to `dir`, bytes), in path order.
fn files_of(dir: &Path) -> Result<Vec<(String, Vec<u8>)>, String> {
    fn walk(base: &Path, dir: &Path, out: &mut Vec<(String, Vec<u8>)>) -> std::io::Result<()> {
        for e in std::fs::read_dir(dir)? {
            let p = e?.path();
            if p.is_dir() {
                walk(base, &p, out)?;
            } else {
                let rel = p.strip_prefix(base).unwrap_or(&p).to_string_lossy().replace('\\', "/");
                out.push((rel, std::fs::read(&p)?));
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out).map_err(|e| format!("{}: {e}", dir.display()))?;
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

/// The text of `cargo`'s lock file entries (`[[package]]` blocks) with the header kept.
fn lock_blocks(text: &str) -> (String, Vec<(String, String)>) {
    let mut header = String::new();
    let mut blocks: Vec<(String, String)> = Vec::new();
    let mut cur: Option<String> = None;
    let flush = |cur: &mut Option<String>, blocks: &mut Vec<(String, String)>| {
        if let Some(b) = cur.take() {
            let field = |k: &str| b.lines().find_map(|l| l.strip_prefix(k)).unwrap_or_default().to_string();
            let key = format!("{}{}{}", field("name = "), field("version = "), field("source = "));
            blocks.push((key, b));
        }
    };
    for line in text.replace("\r\n", "\n").lines() {
        if line.trim() == "[[package]]" {
            flush(&mut cur, &mut blocks);
            cur = Some(String::new());
        }
        match &mut cur {
            Some(b) => {
                b.push_str(line);
                b.push('\n');
            }
            None => {
                header.push_str(line);
                header.push('\n');
            }
        }
    }
    flush(&mut cur, &mut blocks);
    (header, blocks)
}

/// The core's lock file plus the entries only the packages' own lock files have: the versions
/// the packages were made with are the ones that get built.
fn merged_lock(pkgs: &[PackageInfo]) -> String {
    let core = std::fs::read_to_string(env!("MARMOT_WORKSPACE_LOCK")).unwrap_or_default();
    let (header, mut blocks) = lock_blocks(&core);
    for p in pkgs {
        let Some(cargo) = &p.native_cargo else { continue };
        let lock = p.dir.join(cargo).with_file_name("Cargo.lock");
        let Ok(text) = std::fs::read_to_string(lock) else { continue };
        for (key, block) in lock_blocks(&text).1 {
            if !blocks.iter().any(|(k, _)| *k == key) {
                blocks.push((key, block));
            }
        }
    }
    let mut out = if header.trim().is_empty() { "version = 4\n".to_string() } else { header };
    for (_, b) in blocks {
        out.push('\n');
        out.push_str(&b);
    }
    out
}

/// The lines of a package's `[dependencies]` table (until the next table).
fn dependencies_of(cargo_toml: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for line in cargo_toml.replace("\r\n", "\n").lines() {
        let t = line.trim();
        if t.starts_with('[') {
            inside = t == "[dependencies]";
            continue;
        }
        if inside {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

fn sanitize(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect()
}

/// The runtime library for a program that uses `pkgs` (each with native modules): built the
/// first time, then taken from the cache.
pub fn combined_runtime(pkgs: &[PackageInfo]) -> Result<PathBuf, String> {
    let rt = runtime_source()?;
    let rustc_version = Command::new(std::env::var("RUSTC").unwrap_or_else(|_| "rustc".into()))
        .arg("-vV")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        .unwrap_or_default();
    let mut h = Sha256::new();
    h.update(b"marmot-native-runtime-v1\0");
    h.update(env!("MARMOT_TARGET").as_bytes());
    h.update(rustc_version.as_bytes());
    for (path, bytes) in
        files_of(&rt.join("src"))?.into_iter().chain(files_of(&rt)?.into_iter().filter(|f| f.0 == "Cargo.toml"))
    {
        h.update(path.as_bytes());
        h.update([0]);
        h.update((bytes.len() as u64).to_le_bytes());
        h.update(&bytes);
    }
    for p in pkgs {
        h.update(p.name.as_bytes());
        h.update([0]);
        h.update(content_hash(&p.dir)?.as_bytes());
    }
    let key: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect::<String>().chars().take(32).collect();
    let dest = cache_dir().join("native").join(&key);
    let lib = dest.join("libmarmot_rt.a");
    if lib.is_file() {
        return Ok(lib);
    }
    let names: Vec<&str> = pkgs.iter().map(|p| p.name.as_str()).collect();
    eprintln!(
        "marmot: building the runtime with the native code of {} (first time only; it is cached in {})",
        names.join(", "),
        dest.display()
    );
    let work = cache_dir().join("native").join(format!("tmp-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    let krate = work.join("crate");
    // a copy of the runtime crate
    for (path, bytes) in files_of(&rt.join("src"))? {
        let to = krate.join("src").join(&path);
        std::fs::create_dir_all(to.parent().unwrap_or(&krate)).map_err(|e| format!("{}: {e}", to.display()))?;
        std::fs::write(&to, bytes).map_err(|e| format!("{}: {e}", to.display()))?;
    }
    // Cargo.toml: no workspace, the packages' dependencies, the release settings of the core
    let mut deps = String::new();
    for p in pkgs {
        if let Some(c) = &p.native_cargo {
            let text = std::fs::read_to_string(p.dir.join(c)).map_err(|e| format!("package `{}`: {c}: {e}", p.name))?;
            deps.push_str(&format!("# package {}\n{}", p.name, dependencies_of(&text)));
        }
    }
    let manifest = std::fs::read_to_string(rt.join("Cargo.toml")).map_err(|e| format!("{}: {e}", rt.display()))?;
    let mut toml = String::new();
    for line in manifest.replace("\r\n", "\n").lines() {
        let l = line.trim();
        if l.starts_with("version.workspace") {
            toml.push_str(&format!("version = \"{}\"\n", env!("CARGO_PKG_VERSION")));
        } else if l.starts_with("edition.workspace") {
            toml.push_str("edition = \"2021\"\n");
        } else if l.starts_with("license.workspace") {
            toml.push_str("license = \"MIT\"\n");
        } else {
            toml.push_str(line);
            toml.push('\n');
            if l == "[dependencies]" {
                toml.push_str(&deps);
            }
        }
    }
    toml.push_str("\n[workspace]\n\n[profile.release]\nlto = true\ncodegen-units = 1\n");
    // SQLite's C amalgamation is the longest step of a first build (about 150 s at -O3, 60 s at
    // -O1: the whole first build of a DB program falls from 4m30s to 2m35s on 8 cores). The price:
    // a 30,000-row insert/find/get program that waits for the disk ran in a median 1.3-1.4 s at
    // -O1 against 1.1 s at -O3 (the disk's own noise is about 20%).
    if deps.contains("rusqlite") {
        toml.push_str("\n[profile.release.package.libsqlite3-sys]\nopt-level = 1\n");
    }
    std::fs::write(krate.join("Cargo.toml"), toml).map_err(|e| e.to_string())?;
    std::fs::write(krate.join("Cargo.lock"), merged_lock(pkgs)).map_err(|e| e.to_string())?;
    // the generated extension point
    let mut ext = String::from(
        "// Generated by `marmot build` (crates/marmot-cli/src/native.rs): the native modules of the\n\
         // packages this program uses, each a module of the runtime.\n\
         #[allow(unused_imports)]\nuse super::*;\n\n",
    );
    let mut init = String::new();
    for p in pkgs {
        for m in &p.native_modules {
            let name = format!(
                "pkg_{}_{}",
                sanitize(&p.name),
                sanitize(Path::new(m).file_stem().and_then(|s| s.to_str()).unwrap_or("m"))
            );
            let abs = p.dir.join(m).to_string_lossy().replace('\\', "/");
            ext.push_str(&format!("#[path = \"{abs}\"]\nmod {name};\n"));
            init.push_str(&format!("    {name}::register();\n"));
        }
    }
    ext.push_str(&format!("\npub(crate) fn ext_init() {{\n{init}}}\n"));
    std::fs::write(krate.join("src/ext.rs"), ext).map_err(|e| e.to_string())?;
    // build
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let status = Command::new(&cargo)
        .args(["build", "--release", "--manifest-path"])
        .arg(krate.join("Cargo.toml"))
        .arg("--target-dir")
        .arg(work.join("target"))
        .status()
        .map_err(|e| format!("a package with native code is built with cargo ({cargo}), which could not run: {e}"))?;
    if !status.success() {
        return Err(format!(
            "building the runtime with the native code of {} failed (see the cargo output above; the sources are in {})",
            names.join(", "),
            krate.display()
        ));
    }
    let built = work.join("target/release/libmarmot_rt.a");
    std::fs::create_dir_all(&dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    std::fs::copy(&built, &lib).map_err(|e| format!("{}: {e}", built.display()))?;
    let _ = std::fs::remove_dir_all(&work);
    Ok(lib)
}
