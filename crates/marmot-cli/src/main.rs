//! `marmot` command line: check | ir | build | run.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

mod init;
mod lsp;
mod native;
mod packages;

const USAGE: &str = "usage:
  marmot check <file.marmot.ts> [--format text|json] [--effects] [--strict]   check only (fast)
  marmot fix [--strict] <file.marmot.ts>...                          apply the errors' 'fix (marmot fix)' edits to the files, then check again
  marmot ir <file.marmot.ts>                                         Marmot IR JSON dump
  marmot build <file.marmot.ts> [--out dir] [--link name] [--link-dir dir] [--strict]  executable (default dir: .marmot-out/<name>; --link: C library)
  marmot run [--link name] [--link-dir dir] [--strict] <file.marmot.ts> [args...] [--name value...]  build, then run (everything after the file goes to the program)
  marmot run <file.marmot.ts> <function> '<JSON arguments>'            (without main) run one exported function
  marmot test [--strict] [files or dirs...]                          run the test functions of *.test.marmot.ts (default: current dir)

Warnings (a loop or recursion the checker cannot show to end) are reported but do not stop
check, build, run or test; --strict makes them errors.
  marmot doc [--out dir]                                             generate the API reference (default: docs/reference)
  marmot add <git url>@<tag> [--as name]                             add a package (marmot.json, marmot.lock)
  marmot fetch                                                       download the packages in marmot.lock (checks the content hash)
  marmot init [dir]                                                  new project: main.marmot.ts, a test, AGENTS.md, intent.md, marmot.json
  marmot lsp                                                         language server (standard input/output, started by the VS Code extension)
  marmot explain <E209|package>                                      print the page of one error code (cause, fix, example), or a package's reference (sqlite, http-server, tensor)
  marmot --version                                                   the version and the commit it was built from
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first() else {
        eprint!("{USAGE}");
        return ExitCode::from(2);
    };
    let rest = &args[1..];
    let code = match cmd.as_str() {
        "check" => cmd_check(rest),
        "fix" => cmd_fix(rest),
        "ir" => cmd_ir(rest),
        "build" => cmd_build(rest),
        "run" => cmd_run(rest),
        "test" => cmd_test(rest),
        "doc" => cmd_doc(rest),
        "add" => packages::cmd_add(rest),
        "fetch" => packages::cmd_fetch(rest),
        "init" => init::cmd_init(rest),
        "lsp" => lsp::run(),
        "explain" => match rest {
            [code] => match marmot::explain::page(code) {
                Some(page) => {
                    print!("{page}");
                    0
                }
                None if packages::explain_package(code).is_some() => match packages::explain_package(code) {
                    Some(Ok(page)) => {
                        print!("{page}");
                        0
                    }
                    Some(Err(e)) => {
                        eprintln!("{e}");
                        1
                    }
                    None => 2,
                },
                None => {
                    eprintln!("no such error code: {code} (codes look like E209; the list is docs/errors/README.md)");
                    2
                }
            },
            _ => {
                eprint!("{USAGE}");
                2
            }
        },
        "version" | "--version" | "-V" => {
            println!(
                "marmot {} (commit {}, {})",
                env!("CARGO_PKG_VERSION"),
                env!("MARMOT_COMMIT"),
                env!("MARMOT_TARGET")
            );
            0
        }
        "help" | "--help" | "-h" => {
            print!("{USAGE}");
            0
        }
        other => {
            eprintln!("unknown command: {other}\n{USAGE}");
            2
        }
    };
    ExitCode::from(code)
}

/// The package an official feature comes from (`db` → `sqlite`).
pub(crate) fn official_package_name(feature: &str) -> Option<&'static str> {
    marmot::official::package_of(feature).map(|p| p.1)
}

/// `marmot doc [--out dir]`: writes the API reference generated from the std definitions.
fn cmd_doc(args: &[String]) -> u8 {
    let out = match args {
        [] => PathBuf::from("docs/reference"),
        [flag, dir] if flag == "--out" => PathBuf::from(dir),
        _ => {
            eprint!("{USAGE}");
            return 2;
        }
    };
    let pages = match marmot::reference::pages() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("cannot generate the reference (compiler bug):\n{e}");
            return 1;
        }
    };
    if let Err(e) = std::fs::create_dir_all(&out) {
        eprintln!("cannot create directory: {}: {e}", out.display());
        return 2;
    }
    for (name, text) in &pages {
        if let Err(e) = std::fs::write(out.join(name), text) {
            eprintln!("cannot write file: {name}: {e}");
            return 2;
        }
    }
    println!("{} files: {}", pages.len(), display_path(&out.to_string_lossy()));
    0
}

/// Path as shown in diagnostics and generated files: forward slashes only.
fn display_path(p: &str) -> String {
    p.replace('\\', "/")
}

/// Loads and checks `path` with everything it imports; `strict`: warnings become errors.
fn load(path: &str, strict: bool) -> Result<marmot::program::Program, u8> {
    if !path.ends_with(".marmot.ts") {
        eprintln!("source files must end in .marmot.ts: {path}");
        return Err(2);
    }
    let packages = match packages::resolve(path) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{e}");
            return Err(2);
        }
    };
    // the permissions of the project's marmot.json (none without one)
    let policy = match packages::manifest_for(path) {
        Some(m) => {
            let text = std::fs::read_to_string(&m).map_err(|e| {
                eprintln!("cannot read file: {m}: {e}");
                2
            })?;
            Some(marmot::effects::Policy::parse(&m, &text).map_err(|e| {
                eprintln!("{e}");
                2
            })?)
        }
        None => None,
    };
    let ext = packages::infos(&packages).and_then(|i| packages::extensions(&i)).map_err(|e| {
        eprintln!("{e}");
        2
    })?;
    let mut prog =
        marmot::check_program_ext(&display_path(path), &|p: &str| packages::read(&packages, p), policy.as_ref(), &ext)
            .map_err(|e| {
                eprintln!("cannot read file: {path}: {e}");
                2
            })?;
    if strict {
        prog.make_strict();
    }
    Ok(prog)
}

/// Every file's diagnostics as text.
fn diag_text(prog: &marmot::program::Program) -> String {
    let mut text = String::new();
    for (f, diags) in prog.files.iter().zip(prog.diags.iter()) {
        if !diags.is_empty() {
            text.push_str(&marmot::diag::render_text(&f.path, &f.src, diags));
        }
    }
    text
}

/// "2 errors, 1 warning".
fn counts(errors: usize, warnings: usize) -> String {
    let plural = |n: usize, w: &str| format!("{n} {w}{}", if n == 1 { "" } else { "s" });
    match (errors, warnings) {
        (e, 0) => plural(e, "error"),
        (0, w) => plural(w, "warning"),
        (e, w) => format!("{}, {}", plural(e, "error"), plural(w, "warning")),
    }
}

/// Prints every file's diagnostics (text) to stderr or stdout; returns the error count
/// (warnings are printed but not counted).
fn report(prog: &marmot::program::Program, to_stderr: bool) -> usize {
    let mut text = diag_text(prog);
    let (n, w) = (prog.error_count(), prog.warning_count());
    // a new project's marmot.json allows nothing, so the first check of a program that touches
    // files, the network or a database ends with E304: say once, first, that one command fixes all
    let missing = prog.diags.iter().flatten().filter(|d| d.code == "MARMOT-E304").count();
    if missing > 0 {
        text.insert_str(
            0,
            &format!(
                "note: {missing} permission error{} (MARMOT-E304): `marmot fix {}` adds the permissions marmot.json lacks; add one only if the task needs it\n",
                if missing == 1 { "" } else { "s" },
                prog.files[prog.entry].path
            ),
        );
    }
    if n + w > 0 {
        text.push_str(&format!("{}: {}\n", prog.files[prog.entry].path, counts(n, w)));
    }
    if to_stderr {
        eprint!("{text}");
    } else {
        print!("{text}");
    }
    n
}

struct Opts {
    files: Vec<String>,
    format_json: bool,
    effects: bool,
    out: Option<String>,
    /// Linker arguments for C libraries: `--link name` → `-lname`, `--link-dir d` → `-Ld`.
    link: Vec<String>,
    /// Warnings become errors.
    strict: bool,
}

fn parse_opts(args: &[String]) -> Result<Opts, u8> {
    let mut o =
        Opts { files: Vec::new(), format_json: false, effects: false, out: None, link: Vec::new(), strict: false };
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--format" => {
                i += 1;
                match args.get(i).map(|s| s.as_str()) {
                    Some("json") => o.format_json = true,
                    Some("text") => o.format_json = false,
                    _ => {
                        eprintln!("--format must be text or json");
                        return Err(2);
                    }
                }
            }
            "--effects" => o.effects = true,
            "--strict" => o.strict = true,
            "--out" => {
                i += 1;
                match args.get(i) {
                    Some(v) => o.out = Some(v.clone()),
                    None => {
                        eprintln!("--out needs a directory");
                        return Err(2);
                    }
                }
            }
            flag @ ("--link" | "--link-dir") => {
                i += 1;
                match args.get(i) {
                    Some(v) if flag == "--link" => o.link.push(format!("-l{v}")),
                    Some(v) => o.link.push(format!("-L{v}")),
                    None => {
                        eprintln!("{flag} needs a name");
                        return Err(2);
                    }
                }
            }
            s if s.starts_with("--") => {
                eprintln!("unknown option: {s}");
                return Err(2);
            }
            s => o.files.push(s.to_string()),
        }
        i += 1;
    }
    if o.files.is_empty() {
        eprint!("{USAGE}");
        return Err(2);
    }
    Ok(o)
}

fn cmd_check(args: &[String]) -> u8 {
    let opts = match parse_opts(args) {
        Ok(o) => o,
        Err(c) => return c,
    };
    let mut failed = false;
    let mut reports = Vec::new();
    for f in &opts.files {
        let prog = match load(f, opts.strict) {
            Ok(p) => p,
            Err(c) => return c,
        };
        failed |= prog.error_count() > 0;
        if opts.format_json {
            for (file, diags) in prog.files.iter().zip(prog.diags.iter()) {
                reports.push(marmot::diag::to_json(&file.path, &file.src, diags));
            }
        } else if prog.error_count() == 0 {
            let w = prog.warning_count();
            if w > 0 {
                print!("{}", diag_text(&prog));
                println!("{}: no errors ({})", prog.files[prog.entry].path, counts(0, w));
            } else {
                println!("{}: no errors", prog.files[prog.entry].path);
            }
            if opts.effects {
                let reports = marmot::effects_report(&prog);
                let many = reports.len() > 1;
                for (file, text) in reports {
                    if many {
                        println!("[{file}]");
                    }
                    print!("{text}");
                }
            }
        } else {
            report(&prog, false);
        }
    }
    if opts.format_json {
        let out = if reports.len() == 1 { reports.remove(0) } else { marmot::json::Json::Arr(reports) };
        print!("{}", out.pretty());
    }
    u8::from(failed)
}

/// `marmot fix <file>...`: writes the exact edits of the file's diagnostics into it, checking again
/// after each round (an edit can uncover the next one, or overlap another), then reports what is
/// left. Only the named files change, never the files they import.
fn cmd_fix(args: &[String]) -> u8 {
    let strict = args.iter().any(|a| a == "--strict");
    let files: Vec<&String> = args.iter().filter(|a| *a != "--strict").collect();
    if files.is_empty() || files.iter().any(|a| a.starts_with("--")) {
        eprint!("{USAGE}");
        return 2;
    }
    let mut failed = false;
    for f in files {
        let mut total = 0;
        // each round applies at least one edit; the bound only stops an edit that keeps coming back
        for _ in 0..20 {
            let prog = match load(f, strict) {
                Ok(p) => p,
                Err(c) => return c,
            };
            let (file, diags) = (&prog.files[prog.entry], &prog.diags[prog.entry]);
            let (text, mut n) = marmot::diag::apply_edits(&file.src, diags);
            // a missing permission (E304, in any file of the program) is an edit of marmot.json
            let all: Vec<marmot::diag::Diagnostic> = prog.diags.iter().flatten().cloned().collect();
            for (path, old, new) in marmot::diag::other_file_edits(&all) {
                if std::fs::read_to_string(&path).ok().as_deref() != Some(old.as_str()) {
                    continue;
                }
                if let Err(e) = std::fs::write(&path, new) {
                    eprintln!("cannot write file: {path}: {e}");
                    return 2;
                }
                println!("{path}: added the missing permissions");
                n += 1;
            }
            if n == 0 {
                break;
            }
            for note in marmot::diag::ts_changes(&file.path, &file.src, diags) {
                println!("warning: {note}");
            }
            if let Err(e) = std::fs::write(f, text) {
                eprintln!("cannot write file: {f}: {e}");
                return 2;
            }
            total += n;
        }
        let prog = match load(f, strict) {
            Ok(p) => p,
            Err(c) => return c,
        };
        let path = &prog.files[prog.entry].path;
        if prog.error_count() == 0 {
            println!("{path}: applied {total} edit{}, no errors", if total == 1 { "" } else { "s" });
            if prog.warning_count() > 0 {
                report(&prog, false);
            }
        } else {
            println!(
                "{path}: applied {total} edit{}; fix the remaining errors by hand",
                if total == 1 { "" } else { "s" }
            );
            report(&prog, false);
            failed = true;
        }
    }
    u8::from(failed)
}

fn cmd_ir(args: &[String]) -> u8 {
    let opts = match parse_opts(args) {
        Ok(o) => o,
        Err(c) => return c,
    };
    let prog = match load(&opts.files[0], opts.strict) {
        Ok(p) => p,
        Err(c) => return c,
    };
    if report(&prog, true) > 0 {
        return 1;
    }
    let mut dumps: Vec<marmot::json::Json> = prog.modules.iter().map(|m| m.to_json()).collect();
    let out = if dumps.len() == 1 { dumps.remove(0) } else { marmot::json::Json::Arr(dumps) };
    print!("{}", out.pretty());
    0
}

fn stem(path: &str) -> String {
    let name = Path::new(path).file_name().and_then(|n| n.to_str()).unwrap_or("main.marmot.ts");
    name.trim_end_matches(".marmot.ts").to_string()
}

/// Loads, checks and builds `file` into `out_dir`; returns the executable's path.
fn build_file(file: &str, out_dir: &Path, link: &[String], strict: bool) -> Result<PathBuf, u8> {
    let prog = load(file, strict)?;
    if report(&prog, true) > 0 {
        return Err(1);
    }
    build_native(file, &prog, &stem(file), out_dir, false, link)
}

/// Native build: `<out>/<name>.o` from Cranelift, linked by the C linker with the runtime static
/// library (`marmot-rt`, built by cargo next to `marmot`) into `<out>/<name>` (`.exe` on Windows).
/// No rustc runs here. `tests`: the program runs the test function its first argument names.
/// `link`: arguments for C libraries the program's `declare function`s live in.
fn build_native(
    entry: &str,
    prog: &marmot::program::Program,
    name: &str,
    out_dir: &Path,
    tests: bool,
    link: &[String],
) -> Result<PathBuf, u8> {
    let built = if tests { marmot::build_native_tests(prog) } else { marmot::build_native(prog) };
    let obj = match built {
        Ok(o) => o,
        Err(msg) => {
            eprintln!("{msg}");
            return Err(1);
        }
    };
    let obj_path = out_dir.join(format!("{name}.o"));
    if let Err(e) = std::fs::create_dir_all(out_dir).and_then(|_| std::fs::write(&obj_path, &obj)) {
        eprintln!("cannot write file: {}: {e}", obj_path.display());
        return Err(2);
    }
    let lib = runtime_lib(entry, prog)?;
    let exe = out_dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    if env!("MARMOT_TARGET").ends_with("msvc") {
        eprintln!("linking native output does not support MSVC targets yet (use a marmot built for a gnu target)");
        return Err(2);
    }
    // MARMOT_LINKER: a C linker driver (gcc, clang, cc) to use instead of the recorded one.
    let linker = std::env::var("MARMOT_LINKER").unwrap_or_else(|_| env!("MARMOT_DEFAULT_LINKER").to_string());
    let split = |args: &'static str| args.split('|').filter(|a| !a.is_empty());
    let status = std::process::Command::new(&linker)
        .args(split(env!("MARMOT_LINK_PRE")))
        .arg(&obj_path)
        .args(link)
        .arg(&lib)
        .args(split(env!("MARMOT_LINK_POST")))
        .arg("-o")
        .arg(&exe)
        .status();
    match status {
        Ok(s) if s.success() => Ok(exe),
        Ok(_) => {
            if prog_declares_c(prog) {
                eprintln!(
                    "link failed: {linker} failed. If it reports missing C symbols of a `declare function`, \
                     pass the C library with --link name [--link-dir dir] (otherwise this may be a compiler bug)"
                );
            } else {
                eprintln!("link failed: {linker} failed (this may be a compiler bug)");
            }
            Err(3)
        }
        Err(e) => {
            eprintln!("linking native output needs a C linker ({linker}; set MARMOT_LINKER to change it): {e}");
            Err(2)
        }
    }
}

/// The runtime static library for `prog`: `MARMOT_RT_LIB`, else (when the program uses packages
/// that carry native code) the runtime built with them (`native.rs`), else the core one next to
/// the `marmot` executable.
fn runtime_lib(entry: &str, prog: &marmot::program::Program) -> Result<PathBuf, u8> {
    if let Some(p) = std::env::var_os("MARMOT_RT_LIB") {
        return Ok(PathBuf::from(p));
    }
    let used = packages::resolve(entry)
        .and_then(|p| packages::infos(&p))
        .map(|i| packages::native_for(&i, prog))
        .map_err(|e| {
            eprintln!("{e}");
            2u8
        })?;
    if !used.is_empty() {
        return native::combined_runtime(&used).map_err(|e| {
            eprintln!("{e}");
            3u8
        });
    }
    let lib = std::env::current_exe().ok().and_then(|exe| exe.parent().map(|d| d.join("libmarmot_rt.a")));
    match lib {
        Some(l) if l.is_file() => Ok(l),
        _ => {
            eprintln!("cannot find the native runtime library (libmarmot_rt.a) next to marmot (build it with cargo build, or set MARMOT_RT_LIB)");
            Err(2)
        }
    }
}

fn cmd_build(args: &[String]) -> u8 {
    let opts = match parse_opts(args) {
        Ok(o) => o,
        Err(c) => return c,
    };
    let f = &opts.files[0];
    let out = opts.out.clone().unwrap_or_else(|| format!(".marmot-out/{}", stem(f)));
    match build_file(f, Path::new(&out), &opts.link, opts.strict) {
        Ok(exe) => {
            println!("{}", display_path(&exe.to_string_lossy()));
            0
        }
        Err(c) => c,
    }
}

/// A folder of its own under the temporary folder for building `file`.
fn scratch(kind: &str, file: &str) -> PathBuf {
    let abs = std::fs::canonicalize(file).map(|p| p.to_string_lossy().to_string()).unwrap_or_else(|_| file.to_string());
    let tag = marmot::native::shape(&[abs.as_str()]) as u64;
    std::env::temp_dir().join(kind).join(format!("{}-{tag:016x}", stem(file)))
}

fn cmd_run(args: &[String]) -> u8 {
    // `--link`/`--link-dir` before the file are for the linker; everything after the file is the
    // program's
    let mut link = Vec::new();
    let mut strict = false;
    let mut i = 0;
    while let Some(flag @ ("--link" | "--link-dir" | "--strict")) = args.get(i).map(String::as_str) {
        if flag == "--strict" {
            strict = true;
            i += 1;
            continue;
        }
        let Some(v) = args.get(i + 1) else {
            eprintln!("{flag} needs a name");
            return 2;
        };
        link.push(if flag == "--link" { format!("-l{v}") } else { format!("-L{v}") });
        i += 2;
    }
    let Some(file) = args.get(i) else {
        eprint!("{USAGE}");
        return 2;
    };
    let exe = match build_file(file, &scratch("marmot-run", file), &link, strict) {
        Ok(e) => e,
        Err(c) => return c,
    };
    let status = std::process::Command::new(&exe).args(&args[i + 1..]).status();
    match status {
        Ok(s) => s.code().map(|c| c.clamp(0, 255) as u8).unwrap_or(1),
        Err(e) => {
            eprintln!("cannot run the executable: {}: {e}", exe.display());
            2
        }
    }
}

/// `*.test.marmot.ts` files under `path` (a file or a folder), skipping hidden, `node_modules`
/// and `target` folders.
fn find_tests(path: &Path, out: &mut Vec<String>) {
    if path.is_file() {
        out.push(display_path(&path.to_string_lossy()));
        return;
    }
    let Ok(rd) = std::fs::read_dir(path) else { return };
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let p = entry.path();
        if p.is_dir() {
            if !name.starts_with('.') && name != "node_modules" && name != "target" {
                find_tests(&p, out);
            }
        } else if name.ends_with(".test.marmot.ts") {
            out.push(display_path(&p.to_string_lossy()));
        }
    }
}

fn unescape_line(s: &str) -> String {
    let mut o = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('n') => o.push('\n'),
                Some('t') => o.push('\t'),
                Some(x) => o.push(x),
                None => {}
            }
        } else {
            o.push(c);
        }
    }
    o
}

fn cmd_test(args: &[String]) -> u8 {
    let strict = args.iter().any(|a| a == "--strict");
    let args: Vec<String> = args.iter().filter(|a| *a != "--strict").cloned().collect();
    let roots: Vec<String> = if args.is_empty() { vec![".".to_string()] } else { args };
    let mut files = Vec::new();
    for r in &roots {
        if r.starts_with("--") {
            eprintln!("unknown option: {r}");
            return 2;
        }
        let p = Path::new(r);
        if !p.exists() {
            eprintln!("no such path: {r}");
            return 2;
        }
        find_tests(p, &mut files);
    }
    files.sort();
    files.dedup();
    if files.is_empty() {
        eprintln!("no test files (*.test.marmot.ts) found");
        return 2;
    }
    let (mut passed, mut failed, mut broken) = (0, 0, 0);
    for (k, file) in files.iter().enumerate() {
        println!("{file}");
        let prog = match load(file, strict) {
            Ok(p) => p,
            Err(c) => return c,
        };
        if report(&prog, false) > 0 {
            broken += 1;
            continue;
        }
        let tests: Vec<String> = prog.modules[prog.entry]
            .items
            .iter()
            .filter_map(|it| match it {
                marmot::ir::Item::Fn(f) if f.name.starts_with("test") => Some(f.name.clone()),
                _ => None,
            })
            .collect();
        if tests.is_empty() {
            println!("  (no test functions)");
            continue;
        }
        let out = scratch("marmot-test", &format!("{k}-{file}"));
        let _ = std::fs::remove_dir_all(&out);
        let exe = match build_native(file, &prog, &stem(file), &out, true, &[]) {
            Ok(e) => e,
            Err(_) => {
                broken += 1;
                continue;
            }
        };
        for name in &tests {
            let output = match std::process::Command::new(&exe).arg(name).output() {
                Ok(o) => o,
                Err(e) => {
                    eprintln!("cannot run the executable: {}: {e}", exe.display());
                    return 2;
                }
            };
            let stdout = String::from_utf8_lossy(&output.stdout);
            let mut seen = false;
            for line in stdout.lines() {
                let mut parts = line.splitn(3, '\t');
                match (parts.next(), parts.next(), parts.next()) {
                    (Some("PASS"), Some(name), _) => {
                        passed += 1;
                        seen = true;
                        println!("  pass  {name}");
                    }
                    (Some("FAIL"), Some(name), _) => {
                        failed += 1;
                        seen = true;
                        println!("  fail  {name}");
                    }
                    (Some("AT"), Some(at), Some(msg)) => {
                        // module id → the path the user knows
                        let shown = match at.rsplit_once(':').and_then(|(rest, col)| {
                            rest.rsplit_once(':').map(|(id, line)| (id, format!("{line}:{col}")))
                        }) {
                            Some((id, pos)) => match prog.files.iter().find(|f| f.id == id) {
                                Some(f) => format!("{}:{pos}", f.path),
                                None => at.to_string(),
                            },
                            None => at.to_string(),
                        };
                        println!("        {shown}  {}", unescape_line(msg));
                    }
                    _ => {}
                }
            }
            if !seen {
                // the test stopped (a runtime stop such as int overflow): its message is on stderr
                failed += 1;
                println!("  fail  {name}");
                let msg = String::from_utf8_lossy(&output.stderr);
                // the message, then the call chain (`    at fn (file:line:col)`)
                for (i, l) in msg.trim().lines().enumerate() {
                    println!("        {}{l}", if i == 0 { "crashed: " } else { "" });
                }
            }
        }
    }
    println!("result: {passed} passed, {failed} failed, {broken} files did not compile");
    u8::from(failed > 0 || broken > 0)
}

/// Whether the program calls C functions (`declare function`).
fn prog_declares_c(prog: &marmot::program::Program) -> bool {
    prog.modules.iter().flat_map(|m| &m.items).any(|it| matches!(it, marmot::ir::Item::Fn(f) if f.external))
}
