//! Packages: `mmx add <git>@<tag>` pins a local git repository in `mmx.json` and `mmx.lock`,
//! a program imports `name/file.mmx.ts`, a changed cache is refused, and `mmx fetch` restores it.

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

fn mmx(dir: &Path, cache: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mmx"))
        .args(args)
        .current_dir(dir)
        .env("MMX_CACHE", cache)
        .output()
        .expect("mmx runs")
}

fn text(o: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
}

#[test]
fn add_import_verify_and_fetch() {
    let root = std::env::temp_dir().join(format!("mmx-pkg-{}", std::process::id()));
    let (lib, app, cache) = (root.join("textlib"), root.join("app"), root.join("cache"));
    std::fs::create_dir_all(lib.join("src")).expect("lib dir");
    std::fs::create_dir_all(&app).expect("app dir");

    // a library repository with a tag
    std::fs::write(
        lib.join("src/shout.mmx.ts"),
        "import { mark } from \"./mark.mmx.ts\";\nexport function shout(s: string): string {\n  return mark(s.toUpperCase());\n}\n",
    )
    .expect("write");
    std::fs::write(lib.join("src/mark.mmx.ts"), "export function mark(s: string): string {\n  return `${s}!`;\n}\n")
        .expect("write");
    git(&lib, &["init", "-q"]);
    git(&lib, &["add", "."]);
    git(&lib, &["commit", "-q", "-m", "v1"]);
    git(&lib, &["tag", "v1.0.0"]);

    std::fs::write(
        app.join("main.mmx.ts"),
        "import { shout } from \"textlib/src/shout.mmx.ts\";\nexport function main(): int {\n  return shout(\"hi\").length;\n}\n",
    )
    .expect("write");
    let spec = format!("{}@v1.0.0", lib.to_string_lossy());
    let added = mmx(&app, &cache, &["add", &spec]);
    assert!(added.status.success(), "{}", text(&added));
    let manifest = std::fs::read_to_string(app.join("mmx.json")).expect("mmx.json");
    assert!(manifest.contains("\"textlib\"") && manifest.contains("\"tag\": \"v1.0.0\""), "{manifest}");
    let lock = std::fs::read_to_string(app.join("mmx.lock")).expect("mmx.lock");
    assert!(lock.contains("\"commit\"") && lock.contains("\"hash\": \"sha256-"), "{lock}");

    let run = mmx(&app, &cache, &["run", "main.mmx.ts"]);
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "3", "{}", text(&run));

    // a changed cache is refused, and fetch brings the locked content back
    let cached = std::fs::read_dir(&cache)
        .expect("cache")
        .flatten()
        .map(|e| e.path())
        .find(|p| p.join("src/mark.mmx.ts").is_file())
        .expect("cached package");
    std::fs::write(cached.join("src/mark.mmx.ts"), "export function mark(s: string): string {\n  return s;\n}\n")
        .expect("tamper");
    let refused = mmx(&app, &cache, &["run", "main.mmx.ts"]);
    assert!(!refused.status.success() && text(&refused).contains("mmx.lock"), "{}", text(&refused));
    let fetched = mmx(&app, &cache, &["fetch"]);
    assert!(fetched.status.success(), "{}", text(&fetched));
    let again = mmx(&app, &cache, &["run", "main.mmx.ts"]);
    assert_eq!(String::from_utf8_lossy(&again.stdout).trim(), "3", "{}", text(&again));

    // a package that mmx.json does not list
    std::fs::write(
        app.join("bad.mmx.ts"),
        "import { x } from \"nopkg/a.mmx.ts\";\nexport function main(): int {\n  return 0;\n}\n",
    )
    .expect("write");
    let bad = mmx(&app, &cache, &["check", "bad.mmx.ts"]);
    assert!(text(&bad).contains("MMX-E118"), "{}", text(&bad));
    let _ = std::fs::remove_dir_all(&root);
}
