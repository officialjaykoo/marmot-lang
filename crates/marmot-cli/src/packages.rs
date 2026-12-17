//! Packages: git repositories pinned by `marmot.lock` (commit and content hash), listed in
//! `marmot.json`, downloaded once into a cache folder (`MARMOT_CACHE`, else `~/.marmot/cache`). A file
//! imports `name/file.marmot.ts`; the loader reads it as `marmot:name/file.marmot.ts`, which [`read`]
//! maps to the package's folder after checking its content hash. Like Go modules (hash of the
//! content) and Zig's `build.zig.zon`: no registry, the git address is the name's source.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;
use sha2::{Digest, Sha256};

const MANIFEST: &str = "marmot.json";
const LOCK: &str = "marmot.lock";

/// A locked package: where it came from and exactly what was taken.
#[derive(Clone, PartialEq)]
struct Locked {
    git: String,
    tag: String,
    commit: String,
    hash: String,
}

/// The project folder: the nearest folder at or above `start` with `marmot.json`.
fn project_dir(start: &Path) -> Option<PathBuf> {
    let mut dir = std::fs::canonicalize(start).ok()?;
    loop {
        if dir.join(MANIFEST).is_file() {
            return Some(dir);
        }
        if !dir.pop() {
            return None;
        }
    }
}

pub(crate) fn cache_dir() -> PathBuf {
    if let Some(c) = std::env::var_os("MARMOT_CACHE") {
        return PathBuf::from(c);
    }
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).unwrap_or_default();
    PathBuf::from(home).join(".marmot").join("cache")
}

/// Where a package with content hash `hash` lives in the cache.
fn package_dir(hash: &str) -> PathBuf {
    cache_dir().join(hash.trim_start_matches("sha256-").chars().take(32).collect::<String>())
}

pub(crate) fn read_json(path: &Path) -> Result<Value, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// Pretty JSON with keys in code point order (the same bytes every time).
fn write_json(path: &Path, v: &Value) -> Result<(), String> {
    fn sorted(v: &Value) -> Value {
        match v {
            Value::Object(o) => {
                let m: BTreeMap<&String, Value> = o.iter().map(|(k, x)| (k, sorted(x))).collect();
                serde_json::to_value(m).unwrap_or(Value::Null)
            }
            Value::Array(xs) => Value::Array(xs.iter().map(sorted).collect()),
            x => x.clone(),
        }
    }
    let text = serde_json::to_string_pretty(&sorted(v)).map_err(|e| e.to_string())?;
    std::fs::write(path, format!("{text}\n")).map_err(|e| format!("{}: {e}", path.display()))
}

fn read_lock(dir: &Path) -> Result<BTreeMap<String, Locked>, String> {
    let path = dir.join(LOCK);
    if !path.is_file() {
        return Ok(BTreeMap::new());
    }
    let v = read_json(&path)?;
    let mut out = BTreeMap::new();
    if let Some(o) = v.get("packages").and_then(Value::as_object) {
        for (name, p) in o {
            let field = |k: &str| p.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
            out.insert(
                name.clone(),
                Locked { git: field("git"), tag: field("tag"), commit: field("commit"), hash: field("hash") },
            );
        }
    }
    Ok(out)
}

fn write_lock(dir: &Path, lock: &BTreeMap<String, Locked>) -> Result<(), String> {
    let packages: serde_json::Map<String, Value> = lock
        .iter()
        .map(|(n, l)| {
            let v = serde_json::json!({ "commit": l.commit, "git": l.git, "hash": l.hash, "tag": l.tag });
            (n.clone(), v)
        })
        .collect();
    write_json(&dir.join(LOCK), &serde_json::json!({ "packages": packages }))
}

/// The packages `marmot.json` asks for: name → (git, tag).
fn manifest_deps(manifest: &Value) -> BTreeMap<String, (String, String)> {
    let mut out = BTreeMap::new();
    if let Some(o) = manifest.get("dependencies").and_then(Value::as_object) {
        for (name, d) in o {
            let field = |k: &str| d.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
            out.insert(name.clone(), (field("git"), field("tag")));
        }
    }
    out
}

/// `sha256-<hex>` of every file under `dir` except `.git`: each as its `/` path, a NUL, its
/// length, a NUL and its bytes, in path order.
pub(crate) fn content_hash(dir: &Path) -> Result<String, String> {
    fn walk(base: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) -> std::io::Result<()> {
        for e in std::fs::read_dir(dir)? {
            let e = e?;
            let p = e.path();
            if e.file_name() == ".git" {
                continue;
            }
            if p.is_dir() {
                walk(base, &p, out)?;
            } else {
                let rel = p.strip_prefix(base).unwrap_or(&p).to_string_lossy().replace('\\', "/");
                out.push((rel, p));
            }
        }
        Ok(())
    }
    let mut files = Vec::new();
    walk(dir, dir, &mut files).map_err(|e| format!("{}: {e}", dir.display()))?;
    files.sort();
    let mut h = Sha256::new();
    for (rel, p) in files {
        let bytes = std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        h.update(rel.as_bytes());
        h.update([0]);
        h.update(bytes.len().to_string().as_bytes());
        h.update([0]);
        h.update(&bytes);
    }
    let hex: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    Ok(format!("sha256-{hex}"))
}

fn git(args: &[&str], dir: Option<&Path>) -> Result<String, String> {
    let mut c = Command::new("git");
    if let Some(d) = dir {
        c.arg("-C").arg(d);
    }
    let out = c.args(args).output().map_err(|e| format!("cannot run git: {e}"))?;
    if !out.status.success() {
        return Err(format!("git {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Downloads `git` at `rev` (a tag or a commit) into the cache; (commit, hash, folder).
fn download(git_url: &str, rev: &str) -> Result<(String, String, PathBuf), String> {
    let cache = cache_dir();
    std::fs::create_dir_all(&cache).map_err(|e| format!("{}: {e}", cache.display()))?;
    let tmp = cache.join(format!("tmp-{}", std::process::id()));
    if tmp.exists() {
        std::fs::remove_dir_all(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
    }
    let tmp_s = tmp.to_string_lossy().to_string();
    git(&["clone", "-q", git_url, &tmp_s], None)?;
    git(&["-c", "advice.detachedHead=false", "checkout", "-q", "--detach", rev], Some(&tmp))?;
    let commit = git(&["rev-parse", "HEAD"], Some(&tmp))?;
    std::fs::remove_dir_all(tmp.join(".git")).map_err(|e| format!("{}: {e}", tmp.display()))?;
    let hash = content_hash(&tmp)?;
    let dest = package_dir(&hash);
    // the folder is named by the content hash: one that is there already (another marmot is
    // adding the same package at this moment, or an earlier add) has the same files
    if dest.exists() && content_hash(&dest).ok().as_deref() == Some(hash.as_str()) {
        let _ = std::fs::remove_dir_all(&tmp);
        return Ok((commit, hash, dest));
    }
    if dest.exists() {
        std::fs::remove_dir_all(&dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    }
    std::fs::rename(&tmp, &dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    Ok((commit, hash, dest))
}

/// Adds `name` (git, tag) to the lock, then the packages its own `marmot.json` lists.
fn add_locked(name: &str, git_url: &str, tag: &str, lock: &mut BTreeMap<String, Locked>) -> Result<(), String> {
    if let Some(l) = lock.get(name) {
        if l.git == git_url && l.tag == tag {
            return Ok(());
        }
        if !(l.git == git_url) {
            return Err(format!("package name `{name}` already points to another repository ({})", l.git));
        }
    }
    let (commit, hash, dir) = download(git_url, tag)?;
    println!("{name} {tag} ({}) {hash}", &commit[..commit.len().min(12)]);
    lock.insert(name.to_string(), Locked { git: git_url.into(), tag: tag.into(), commit, hash });
    if dir.join(MANIFEST).is_file() {
        for (dep, (g, t)) in manifest_deps(&read_json(&dir.join(MANIFEST))?) {
            if let Some(l) = lock.get(&dep) {
                if l.git != g || l.tag != t {
                    return Err(format!("`{name}` wants `{dep}` {t}, but {} is already chosen", l.tag));
                }
                continue;
            }
            add_locked(&dep, &g, &t, lock)?;
        }
    }
    Ok(())
}

/// `marmot add <git>@<tag> [--as name]`: records the package in `marmot.json` (made if missing) and
/// pins it (and what it needs) in `marmot.lock`.
pub fn cmd_add(args: &[String]) -> u8 {
    let (mut spec, mut alias) = (None, None);
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--as" {
            i += 1;
            alias = args.get(i).cloned();
        } else {
            spec = Some(args[i].clone());
        }
        i += 1;
    }
    let Some((git_url, tag)) = spec.as_deref().and_then(|s| s.rsplit_once('@')) else {
        eprintln!("usage: marmot add <git url>@<tag> [--as name]");
        return 2;
    };
    let name = alias.unwrap_or_else(|| {
        let last = git_url.trim_end_matches('/').rsplit(['/', '\\', ':']).next().unwrap_or("");
        last.trim_end_matches(".git").to_ascii_lowercase()
    });
    let ok_name = !name.is_empty()
        && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_');
    if !ok_name {
        eprintln!("package name `{name}` may use only lowercase letters, digits, - and _ (choose one with --as name)");
        return 2;
    }
    let dir = std::env::current_dir().unwrap_or_default();
    let manifest_path = dir.join(MANIFEST);
    let mut manifest = if manifest_path.is_file() {
        match read_json(&manifest_path) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("{e}");
                return 2;
            }
        }
    } else {
        let project = dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        serde_json::json!({ "name": project, "dependencies": {} })
    };
    let result = read_lock(&dir).and_then(|mut lock| {
        add_locked(&name, git_url, tag, &mut lock)?;
        write_lock(&dir, &lock)?;
        sync_docs(&dir, &lock)
    });
    if let Err(e) = result {
        eprintln!("{e}");
        return 1;
    }
    if !manifest.get("dependencies").is_some_and(Value::is_object) {
        manifest["dependencies"] = serde_json::json!({});
    }
    manifest["dependencies"][&name] = serde_json::json!({ "git": git_url, "tag": tag });
    match write_json(&manifest_path, &manifest) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            2
        }
    }
}

/// `marmot fetch`: makes the cache hold every package in `marmot.lock`, checked by content hash.
pub fn cmd_fetch(_args: &[String]) -> u8 {
    let dir = std::env::current_dir().unwrap_or_default();
    let lock = match read_lock(&dir) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("{e}");
            return 2;
        }
    };
    for (name, l) in &lock {
        if content_hash(&package_dir(&l.hash)).ok().as_deref() == Some(l.hash.as_str()) {
            continue;
        }
        match download(&l.git, &l.commit) {
            Ok((_, hash, _)) if hash == l.hash => println!("{name} {} fetched", l.tag),
            Ok((_, hash, _)) => {
                eprintln!("the content of `{name}` differs from marmot.lock (expected {}, got {hash})", l.hash);
                return 1;
            }
            Err(e) => {
                eprintln!("{name}: {e}");
                return 1;
            }
        }
    }
    if let Err(e) = sync_docs(&dir, &lock) {
        eprintln!("{e}");
        return 1;
    }
    0
}

/// The reference page of a locked package, if it has one (`docs/reference.md` in the package).
fn package_reference(l: &Locked) -> Option<String> {
    std::fs::read_to_string(package_dir(&l.hash).join("docs").join("reference.md")).ok()
}

/// Copies each locked package's reference page to `docs/packages/<name>.md` of the project, so
/// an agent finds it the way it finds the core's `docs/` (the same bytes every time; a page
/// that is already identical is left alone). The pages are generated: edit the package instead.
fn sync_docs(dir: &Path, lock: &BTreeMap<String, Locked>) -> Result<(), String> {
    for (name, l) in lock {
        let Some(page) = package_reference(l) else { continue };
        let text = format!(
            "<!-- Copied by `marmot add` / `marmot fetch` from package `{name}` {} ({}). Do not edit; `marmot explain {name}` prints the same page. -->\n\n{page}",
            l.tag,
            l.commit.chars().take(12).collect::<String>()
        );
        let path = dir.join("docs").join("packages").join(format!("{name}.md"));
        if std::fs::read_to_string(&path).ok().as_deref() == Some(text.as_str()) {
            continue;
        }
        let parent = path.parent().unwrap_or(dir);
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
        println!("reference: docs/packages/{name}.md");
    }
    Ok(())
}

/// `marmot explain <package>`: the reference page of a package of this project (by its name, or
/// by the feature it provides: `db`, `http`, `http-server`, `tensor`). `None`: not a package name.
pub fn explain_package(word: &str) -> Option<Result<String, String>> {
    let feature = match word {
        "db" => "db",
        "http" => "http-server",
        w => w,
    };
    let name = crate::official_package_name(feature).unwrap_or(word);
    let dir = project_dir(&std::env::current_dir().ok()?);
    let lock = dir.as_deref().and_then(|d| read_lock(d).ok()).unwrap_or_default();
    let known_official = crate::official_package_name(feature).is_some() || lock.contains_key(name);
    if !known_official {
        return None;
    }
    Some(match lock.get(name) {
        None => Err(format!(
            "package `{name}` is not in this project: add it first (the MARMOT-E305 message has the exact `marmot add` line)"
        )),
        Some(l) => package_reference(l).ok_or_else(|| format!("package `{name}` has no docs/reference.md")),
    })
}

/// The `marmot.json` that governs `entry` (the nearest one at or above its folder), as a path
/// relative to the current folder when it is below it, with `/` separators.
pub fn manifest_for(entry: &str) -> Option<String> {
    let start = Path::new(entry).parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let dir = project_dir(start)?;
    let file = dir.join(MANIFEST);
    let cwd = std::env::current_dir().ok().and_then(|c| std::fs::canonicalize(c).ok());
    let shown = match cwd.as_ref().and_then(|c| file.strip_prefix(c).ok()) {
        Some(rel) => rel.to_path_buf(),
        None => file.clone(),
    };
    let s = shown.to_string_lossy().replace('\\', "/");
    Some(s.strip_prefix("//?/").unwrap_or(&s).to_string())
}

/// Package folders for a program whose entry file is `entry`: name → folder, each checked
/// against its hash in `marmot.lock`. Empty without `marmot.json`.
pub fn resolve(entry: &str) -> Result<BTreeMap<String, PathBuf>, String> {
    let start = Path::new(entry).parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let Some(dir) = project_dir(start) else { return Ok(BTreeMap::new()) };
    let lock = read_lock(&dir)?;
    let mut out = BTreeMap::new();
    for (name, l) in lock {
        let pdir = package_dir(&l.hash);
        if !pdir.is_dir() {
            return Err(format!("package `{name}` is not downloaded yet: run marmot fetch"));
        }
        let got = content_hash(&pdir)?;
        if got != l.hash {
            return Err(format!(
                "the content of package `{name}` differs from marmot.lock (download it again with marmot fetch)"
            ));
        }
        out.insert(name, pdir);
    }
    Ok(out)
}

/// Reads a source file; `marmot:name/rest` from the package `name`.
pub fn read(packages: &BTreeMap<String, PathBuf>, path: &str) -> Result<String, String> {
    match path.strip_prefix(marmot::program::PACKAGE_PREFIX) {
        Some(rest) => {
            let (name, file) = rest.split_once('/').unwrap_or((rest, ""));
            let dir =
                packages.get(name).ok_or_else(|| format!("package `{name}` is not in marmot.json and marmot.lock"))?;
            std::fs::read_to_string(dir.join(file)).map_err(|e| e.to_string())
        }
        None => std::fs::read_to_string(path).map_err(|e| e.to_string()),
    }
}

/// What a package's own `marmot.json` says about what it gives the compiler.
///
/// ```json
/// { "name": "sqlite", "provides": ["db"],
///   "prelude": "tensor.marmot.ts",
///   "native": { "modules": ["native/db.rs"], "cargo": "native/Cargo.toml" } }
/// ```
/// `provides`: the official features (`db`, `http-server`, `tensor`) the checker accepts once the
/// package is in the project. `prelude`: a marmot file the compiler adds as the `tensor` module.
/// `native`: Rust modules of the runtime that `marmot build` compiles into the program's runtime
/// (docs/rules/10-packages.md, "Native packages").
#[derive(Clone, Debug, Default)]
pub struct PackageInfo {
    pub name: String,
    pub dir: PathBuf,
    pub provides: Vec<String>,
    pub prelude: Option<String>,
    /// Rust modules, as paths below the package folder.
    pub native_modules: Vec<String>,
    /// The package's `Cargo.toml` (only its `[dependencies]` count), below the package folder.
    pub native_cargo: Option<String>,
}

fn strings(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
        .unwrap_or_default()
}

/// The packages' manifests, in name order.
pub fn infos(packages: &BTreeMap<String, PathBuf>) -> Result<Vec<PackageInfo>, String> {
    let mut out = Vec::new();
    for (name, dir) in packages {
        let mut info = PackageInfo { name: name.clone(), dir: dir.clone(), ..PackageInfo::default() };
        let manifest = dir.join(MANIFEST);
        if manifest.is_file() {
            let m = read_json(&manifest)?;
            info.provides = strings(m.get("provides"));
            info.prelude = m.get("prelude").and_then(Value::as_str).map(String::from);
            if let Some(n) = m.get("native") {
                info.native_modules = strings(n.get("modules"));
                info.native_cargo = n.get("cargo").and_then(Value::as_str).map(String::from);
                for module in &info.native_modules {
                    if !dir.join(module).is_file() {
                        return Err(format!("package `{name}`: native module {module} is missing"));
                    }
                }
            }
        }
        out.push(info);
    }
    Ok(out)
}

/// What the packages give the checker: features and the `tensor` module's source.
pub fn extensions(infos: &[PackageInfo]) -> Result<marmot::program::Extensions, String> {
    let mut ext = marmot::program::Extensions::default();
    for i in infos {
        ext.features.extend(i.provides.iter().cloned());
        if let Some(p) = &i.prelude {
            let text = std::fs::read_to_string(i.dir.join(p)).map_err(|e| format!("package `{}`: {p}: {e}", i.name))?;
            ext.tensor_prelude = Some(text);
        }
    }
    Ok(ext)
}

/// The packages whose native code the program needs: those whose feature the checked code
/// really uses, and those with native code whose files the program imports.
pub fn native_for(infos: &[PackageInfo], prog: &marmot::program::Program) -> Vec<PackageInfo> {
    infos
        .iter()
        .filter(|i| !i.native_modules.is_empty())
        .filter(|i| {
            i.provides.iter().any(|f| prog.used_features.contains(f))
                || prog
                    .files
                    .iter()
                    .any(|f| f.path.starts_with(&format!("{}{}/", marmot::program::PACKAGE_PREFIX, i.name)))
        })
        .cloned()
        .collect()
}
