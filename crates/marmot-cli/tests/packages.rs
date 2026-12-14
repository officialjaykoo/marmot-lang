//! Packages: `marmot add <git>@<tag>` pins a local git repository in `marmot.json` and `marmot.lock`,
//! a program imports `name/file.marmot.ts`, a changed cache is refused, and `marmot fetch` restores it.

use std::path::Path;
use std::process::{Command, Output};

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "core.autocrlf=false"])
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git runs");
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

fn marmot(dir: &Path, cache: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_marmot"))
        .args(args)
        .current_dir(dir)
        .env("MARMOT_CACHE", cache)
        .output()
        .expect("marmot runs")
}

fn text(o: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
}

#[test]
fn add_import_verify_and_fetch() {
    let root = std::env::temp_dir().join(format!("marmot-pkg-{}", std::process::id()));
    let (lib, app, cache) = (root.join("textlib"), root.join("app"), root.join("cache"));
    std::fs::create_dir_all(lib.join("src")).expect("lib dir");
    std::fs::create_dir_all(&app).expect("app dir");

    // a library repository with a tag
    std::fs::write(
        lib.join("src/shout.marmot.ts"),
        "import { mark } from \"./mark.marmot.ts\";\nexport function shout(s: string): string {\n  return mark(s.toUpperCase());\n}\n",
    )
    .expect("write");
    std::fs::write(lib.join("src/mark.marmot.ts"), "export function mark(s: string): string {\n  return `${s}!`;\n}\n")
        .expect("write");
    git(&lib, &["init", "-q"]);
    git(&lib, &["add", "."]);
    git(&lib, &["commit", "-q", "-m", "v1"]);
    git(&lib, &["tag", "v1.0.0"]);

    std::fs::write(
        app.join("main.marmot.ts"),
        "import { shout } from \"textlib/src/shout.marmot.ts\";\nexport function main(): int {\n  return shout(\"hi\").length;\n}\n",
    )
    .expect("write");
    let spec = format!("{}@v1.0.0", lib.to_string_lossy());
    let added = marmot(&app, &cache, &["add", &spec]);
    assert!(added.status.success(), "{}", text(&added));
    let manifest = std::fs::read_to_string(app.join("marmot.json")).expect("marmot.json");
    assert!(manifest.contains("\"textlib\"") && manifest.contains("\"tag\": \"v1.0.0\""), "{manifest}");
    let lock = std::fs::read_to_string(app.join("marmot.lock")).expect("marmot.lock");
    assert!(lock.contains("\"commit\"") && lock.contains("\"hash\": \"sha256-"), "{lock}");

    let run = marmot(&app, &cache, &["run", "main.marmot.ts"]);
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "3", "{}", text(&run));

    // a changed cache is refused, and fetch brings the locked content back
    let cached = std::fs::read_dir(&cache)
        .expect("cache")
        .flatten()
        .map(|e| e.path())
        .find(|p| p.join("src/mark.marmot.ts").is_file())
        .expect("cached package");
    std::fs::write(cached.join("src/mark.marmot.ts"), "export function mark(s: string): string {\n  return s;\n}\n")
        .expect("tamper");
    let refused = marmot(&app, &cache, &["run", "main.marmot.ts"]);
    assert!(!refused.status.success() && text(&refused).contains("marmot.lock"), "{}", text(&refused));
    let fetched = marmot(&app, &cache, &["fetch"]);
    assert!(fetched.status.success(), "{}", text(&fetched));
    let again = marmot(&app, &cache, &["run", "main.marmot.ts"]);
    assert_eq!(String::from_utf8_lossy(&again.stdout).trim(), "3", "{}", text(&again));

    // a package that marmot.json does not list
    std::fs::write(
        app.join("bad.marmot.ts"),
        "import { x } from \"nopkg/a.marmot.ts\";\nexport function main(): int {\n  return 0;\n}\n",
    )
    .expect("write");
    let bad = marmot(&app, &cache, &["check", "bad.marmot.ts"]);
    assert!(text(&bad).contains("MARMOT-E118"), "{}", text(&bad));
    let _ = std::fs::remove_dir_all(&root);
}
