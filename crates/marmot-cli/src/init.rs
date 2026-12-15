//! `marmot init [dir]`: a new project with what an AI agent needs to work in it. The files
//! are fixed text (the same bytes every time); a file that already exists is left alone.

use std::path::Path;

/// (file name, content): every file `init` creates.
const FILES: &[(&str, &str)] = &[
    ("AGENTS.md", include_str!("../templates/AGENTS.md")),
    ("intent.md", include_str!("../templates/intent.md")),
    ("main.marmot.ts", include_str!("../templates/main.marmot.ts")),
    ("main.test.marmot.ts", include_str!("../templates/main.test.marmot.ts")),
];

/// `marmot.json` with the project name (the folder's name) and no permissions yet (the
/// checker says which ones the program needs, E304).
fn manifest(name: &str) -> String {
    let v = serde_json::json!({ "dependencies": {}, "name": name, "permissions": {} });
    // keys in code point order, as `marmot add` writes it
    format!("{}\n", serde_json::to_string_pretty(&v).unwrap_or_default())
}

pub fn cmd_init(args: &[String]) -> u8 {
    let dir = match args {
        [] => ".".to_string(),
        [d] if !d.starts_with("--") => d.clone(),
        _ => {
            eprintln!("usage: marmot init [dir]");
            return 2;
        }
    };
    let root = Path::new(&dir);
    if let Err(e) = std::fs::create_dir_all(root) {
        eprintln!("cannot create directory: {dir}: {e}");
        return 2;
    }
    let name = std::fs::canonicalize(root)
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "app".to_string());
    let json = manifest(&name);
    let all = FILES.iter().map(|(n, c)| (*n, *c)).chain(std::iter::once(("marmot.json", json.as_str())));
    let (mut made, mut kept) = (0, 0);
    for (file, content) in all {
        let path = root.join(file);
        if path.exists() {
            println!("kept    {file} (already there)");
            kept += 1;
            continue;
        }
        if let Err(e) = std::fs::write(&path, content) {
            eprintln!("cannot write file: {}: {e}", path.display());
            return 2;
        }
        println!("created {file}");
        made += 1;
    }
    println!("{made} created, {kept} kept. Next: marmot check main.marmot.ts && marmot test");
    0
}
