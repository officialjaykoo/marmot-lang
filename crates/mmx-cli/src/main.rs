//! `mmx` command line: check | ir | build | run.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "사용법:
  mmx check <파일.mmx.ts> [--format text|json] [--effects]   검증만 (빠름)
  mmx ir <파일.mmx.ts>                                         MMX-IR JSON 덤프
  mmx build <파일.mmx.ts> [--out 폴더]                          TS 출력 (기본 폴더: .mmx-out/<이름>)
  mmx build --target native <파일.mmx.ts> [--out 폴더]          실행 파일 (Cranelift, rustc로 링크)
  mmx run <파일.mmx.ts> [인자...] [--이름 값...]                 빌드 후 Bun으로 실행
  mmx test [파일·폴더...]                                       *.test.mmx.ts 의 test 함수 실행 (기본: 현재 폴더)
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
        "ir" => cmd_ir(rest),
        "build" => cmd_build(rest),
        "run" => cmd_run(rest),
        "test" => cmd_test(rest),
        "help" | "--help" | "-h" => {
            print!("{USAGE}");
            0
        }
        other => {
            eprintln!("알 수 없는 명령: {other}\n{USAGE}");
            2
        }
    };
    ExitCode::from(code)
}

/// Path as shown in diagnostics and generated files: forward slashes only.
fn display_path(p: &str) -> String {
    p.replace('\\', "/")
}

fn read_file(path: &str) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| e.to_string())
}

/// Loads and checks `path` with everything it imports.
fn load(path: &str) -> Result<mmx::program::Program, u8> {
    if !path.ends_with(".mmx.ts") {
        eprintln!("소스 파일은 .mmx.ts 로 끝나야 합니다: {path}");
        return Err(2);
    }
    mmx::check_program(&display_path(path), &read_file).map_err(|e| {
        eprintln!("파일을 읽을 수 없습니다: {path}: {e}");
        2
    })
}

/// Prints every file's diagnostics (text) to stderr or stdout; returns the error count.
fn report(prog: &mmx::program::Program, to_stderr: bool) -> usize {
    let mut text = String::new();
    for (f, diags) in prog.files.iter().zip(prog.diags.iter()) {
        if !diags.is_empty() {
            text.push_str(&mmx::diag::render_text(&f.path, &f.src, diags));
        }
    }
    let n = prog.error_count();
    if n > 0 {
        text.push_str(&format!("{}: 오류 {n}개\n", prog.files[prog.entry].path));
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
    native: bool,
}

fn parse_opts(args: &[String]) -> Result<Opts, u8> {
    let mut o = Opts { files: Vec::new(), format_json: false, effects: false, out: None, native: false };
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--format" => {
                i += 1;
                match args.get(i).map(|s| s.as_str()) {
                    Some("json") => o.format_json = true,
                    Some("text") => o.format_json = false,
                    _ => {
                        eprintln!("--format 은 text 또는 json 입니다");
                        return Err(2);
                    }
                }
            }
            "--effects" => o.effects = true,
            "--target" => {
                i += 1;
                match args.get(i).map(|s| s.as_str()) {
                    Some("native") => o.native = true,
                    Some("ts") => o.native = false,
                    _ => {
                        eprintln!("--target 은 ts 또는 native 입니다");
                        return Err(2);
                    }
                }
            }
            "--out" => {
                i += 1;
                match args.get(i) {
                    Some(v) => o.out = Some(v.clone()),
                    None => {
                        eprintln!("--out 다음에 폴더가 필요합니다");
                        return Err(2);
                    }
                }
            }
            s if s.starts_with("--") => {
                eprintln!("알 수 없는 옵션: {s}");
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
        let prog = match load(f) {
            Ok(p) => p,
            Err(c) => return c,
        };
        failed |= prog.error_count() > 0;
        if opts.format_json {
            for (file, diags) in prog.files.iter().zip(prog.diags.iter()) {
                reports.push(mmx::diag::to_json(&file.path, &file.src, diags));
            }
        } else if prog.error_count() == 0 {
            println!("{}: 문제 없음", prog.files[prog.entry].path);
            if opts.effects {
                let many = prog.modules.len() > 1;
                for (file, module) in prog.files.iter().zip(prog.modules.iter()) {
                    if many {
                        println!("[{}]", file.path);
                    }
                    print!("{}", mmx::effects_report(module));
                }
            }
        } else {
            report(&prog, false);
        }
    }
    if opts.format_json {
        let out = if reports.len() == 1 { reports.remove(0) } else { mmx::json::Json::Arr(reports) };
        print!("{}", out.pretty());
    }
    u8::from(failed)
}

fn cmd_ir(args: &[String]) -> u8 {
    let opts = match parse_opts(args) {
        Ok(o) => o,
        Err(c) => return c,
    };
    let prog = match load(&opts.files[0]) {
        Ok(p) => p,
        Err(c) => return c,
    };
    if report(&prog, true) > 0 {
        return 1;
    }
    let mut dumps: Vec<mmx::json::Json> = prog.modules.iter().map(|m| m.to_json()).collect();
    let out = if dumps.len() == 1 { dumps.remove(0) } else { mmx::json::Json::Arr(dumps) };
    print!("{}", out.pretty());
    0
}

fn stem(path: &str) -> String {
    let name = Path::new(path).file_name().and_then(|n| n.to_str()).unwrap_or("main.mmx.ts");
    name.trim_end_matches(".mmx.ts").to_string()
}

/// Native build: `<out>/<stem>.o` from Cranelift, linked by `rustc` with the runtime library
/// (compiled once per runtime and rustc version, see `runtime_lib`) into `<out>/<stem>`
/// (`.exe` on Windows).
fn build_native(file: &str, out_dir: &Path) -> Result<PathBuf, u8> {
    let prog = load(file)?;
    if report(&prog, true) > 0 {
        return Err(1);
    }
    let obj = match mmx::build_native(&prog) {
        Ok(o) => o,
        Err(msg) => {
            eprintln!("{msg}");
            return Err(1);
        }
    };
    let name = stem(file);
    let write = |p: &Path, bytes: &[u8]| -> Result<(), u8> {
        std::fs::create_dir_all(out_dir).and_then(|_| std::fs::write(p, bytes)).map_err(|e| {
            eprintln!("파일을 쓸 수 없습니다: {}: {e}", p.display());
            2
        })
    };
    let obj_path = out_dir.join(format!("{name}.o"));
    let main_path = out_dir.join("mmx_native_main.rs");
    write(&obj_path, &obj)?;
    write(&main_path, b"fn main() {\n    mmx_rt::run();\n}\n")?;
    let lib = runtime_lib()?;
    let exe = out_dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    let status = std::process::Command::new("rustc")
        .args(["--edition", "2021", "-C", "panic=abort", "--extern"])
        .arg(format!("mmx_rt={}", lib.display()))
        .arg("-o")
        .arg(&exe)
        .arg(&main_path)
        .arg("-C")
        .arg(format!("link-arg={}", obj_path.display()))
        .status();
    rustc_done(status, "링크 실패")?;
    Ok(exe)
}

/// The native runtime as a Rust library, compiled on first use into a cache folder named by a
/// hash of the runtime source and `rustc -vV` (`MMX_CACHE_DIR`, default `<temp>/mmx-cache`).
fn runtime_lib() -> Result<PathBuf, u8> {
    let version = match std::process::Command::new("rustc").arg("-vV").output() {
        Ok(o) if o.status.success() => o.stdout,
        Ok(_) | Err(_) => {
            eprintln!("네이티브 출력의 링크에는 rustc가 필요합니다");
            return Err(2);
        }
    };
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in mmx::native::RUNTIME.as_bytes().iter().chain(&version) {
        h = (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3);
    }
    let root =
        std::env::var_os("MMX_CACHE_DIR").map(PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join("mmx-cache"));
    let dir = root.join(format!("native-rt-{h:016x}"));
    let lib = dir.join("libmmx_rt.rlib");
    if lib.is_file() {
        return Ok(lib);
    }
    // Build in a private folder, then move into place: parallel builds never see half a file.
    let tmp = dir.join(format!("tmp-{}", std::process::id()));
    let src = tmp.join("mmx_rt.rs");
    if let Err(e) = std::fs::create_dir_all(&tmp).and_then(|_| std::fs::write(&src, mmx::native::RUNTIME)) {
        eprintln!("파일을 쓸 수 없습니다: {}: {e}", src.display());
        return Err(2);
    }
    let status = std::process::Command::new("rustc")
        .args(["--edition", "2021", "--crate-type", "rlib", "--crate-name", "mmx_rt"])
        .args(["-C", "opt-level=2", "-C", "panic=abort", "-C", "codegen-units=1", "--out-dir"])
        .arg(&tmp)
        .arg(&src)
        .status();
    rustc_done(status, "런타임 빌드 실패")?;
    if std::fs::rename(tmp.join("libmmx_rt.rlib"), &lib).is_err() && !lib.is_file() {
        eprintln!("파일을 쓸 수 없습니다: {}", lib.display());
        return Err(2);
    }
    let _ = std::fs::remove_dir_all(&tmp);
    Ok(lib)
}

fn rustc_done(status: std::io::Result<std::process::ExitStatus>, what: &str) -> Result<(), u8> {
    match status {
        Ok(s) if s.success() => Ok(()),
        Ok(_) => {
            eprintln!("{what}: rustc가 실패했습니다 (컴파일러 버그일 수 있습니다)");
            Err(3)
        }
        Err(e) => {
            eprintln!("네이티브 출력의 링크에는 rustc가 필요합니다: {e}");
            Err(2)
        }
    }
}

/// Builds `file` (and its imports) into `out_dir`; returns (entry module, runner) paths.
fn build_to(file: &str, out_dir: &Path) -> Result<(PathBuf, PathBuf), u8> {
    let prog = load(file)?;
    if report(&prog, true) > 0 {
        return Err(1);
    }
    write_build(&prog, out_dir)
}

/// Writes the TS build of a checked program into `out_dir`.
fn write_build(prog: &mmx::program::Program, out_dir: &Path) -> Result<(PathBuf, PathBuf), u8> {
    let files = match mmx::build_ts(prog) {
        Ok(f) => f,
        Err(msg) => {
            eprintln!("컴파일러 내부 오류 (우리 잘못입니다): {msg}");
            return Err(3);
        }
    };
    for (rel, text) in &files {
        let p = out_dir.join(rel);
        if let Some(dir) = p.parent() {
            if let Err(e) = std::fs::create_dir_all(dir) {
                eprintln!("폴더를 만들 수 없습니다: {}: {e}", dir.display());
                return Err(2);
            }
        }
        if let Err(e) = std::fs::write(&p, text) {
            eprintln!("파일을 쓸 수 없습니다: {}: {e}", p.display());
            return Err(2);
        }
    }
    let id = &prog.files[prog.entry].id;
    Ok((out_dir.join(mmx::ts::out_path(id)), out_dir.join(mmx::ts::run_path(id))))
}

fn cmd_build(args: &[String]) -> u8 {
    let opts = match parse_opts(args) {
        Ok(o) => o,
        Err(c) => return c,
    };
    let f = &opts.files[0];
    let out = opts.out.clone().unwrap_or_else(|| format!(".mmx-out/{}", stem(f)));
    if opts.native {
        return match build_native(f, Path::new(&out)) {
            Ok(exe) => {
                println!("{}", display_path(&exe.to_string_lossy()));
                0
            }
            Err(c) => c,
        };
    }
    match build_to(f, Path::new(&out)) {
        Ok((entry, _)) => {
            println!("{}", display_path(&entry.to_string_lossy()));
            0
        }
        Err(c) => c,
    }
}

fn cmd_run(args: &[String]) -> u8 {
    let Some(file) = args.first() else {
        eprint!("{USAGE}");
        return 2;
    };
    let out = std::env::temp_dir().join("mmx-run").join(stem(file));
    let runner = match build_to(file, &out) {
        Ok((_, r)) => r,
        Err(c) => return c,
    };
    let status = std::process::Command::new("bun").arg(&runner).args(&args[1..]).status();
    match status {
        Ok(s) => s.code().map(|c| c.clamp(0, 255) as u8).unwrap_or(1),
        Err(e) => {
            eprintln!("bun을 실행할 수 없습니다: {e}");
            2
        }
    }
}

/// `*.test.mmx.ts` files under `path` (a file or a folder), skipping hidden, `node_modules`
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
        } else if name.ends_with(".test.mmx.ts") {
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
    let roots: Vec<String> = if args.is_empty() { vec![".".to_string()] } else { args.to_vec() };
    let mut files = Vec::new();
    for r in &roots {
        if r.starts_with("--") {
            eprintln!("알 수 없는 옵션: {r}");
            return 2;
        }
        let p = Path::new(r);
        if !p.exists() {
            eprintln!("없는 경로: {r}");
            return 2;
        }
        find_tests(p, &mut files);
    }
    files.sort();
    files.dedup();
    if files.is_empty() {
        eprintln!("테스트 파일(*.test.mmx.ts)을 찾지 못했습니다");
        return 2;
    }
    let (mut passed, mut failed, mut broken) = (0, 0, 0);
    for (k, file) in files.iter().enumerate() {
        println!("{file}");
        let prog = match load(file) {
            Ok(p) => p,
            Err(c) => return c,
        };
        if report(&prog, false) > 0 {
            broken += 1;
            continue;
        }
        let out = std::env::temp_dir().join("mmx-test").join(format!("{k}-{}", stem(file)));
        let _ = std::fs::remove_dir_all(&out);
        let entry = match write_build(&prog, &out) {
            Ok((e, _)) => e,
            Err(c) => return c,
        };
        let entry_name = entry.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let runner = entry.with_file_name("__test.ts");
        let rt = mmx::ts::out_path(&prog.files[prog.entry].id).matches('/').count();
        let rt = if rt == 0 { "./".to_string() } else { "../".repeat(rt) };
        let text = format!(
            "import * as __rt from \"{rt}mmx_rt.ts\";\nimport {{ __tests }} from \"./{entry_name}\";\n\n\
             process.exitCode = __rt.runTests(__tests) > 0 ? 1 : 0;\n"
        );
        if let Err(e) = std::fs::write(&runner, text) {
            eprintln!("파일을 쓸 수 없습니다: {}: {e}", runner.display());
            return 2;
        }
        let output = match std::process::Command::new("bun").arg(&runner).output() {
            Ok(o) => o,
            Err(e) => {
                eprintln!("bun을 실행할 수 없습니다: {e}");
                return 2;
            }
        };
        let stdout = String::from_utf8_lossy(&output.stdout);
        let mut file_tests = 0;
        for line in stdout.lines() {
            let mut parts = line.splitn(3, '\t');
            match (parts.next(), parts.next(), parts.next()) {
                (Some("PASS"), Some(name), _) => {
                    passed += 1;
                    file_tests += 1;
                    println!("  통과  {name}");
                }
                (Some("FAIL"), Some(name), _) => {
                    failed += 1;
                    file_tests += 1;
                    println!("  실패  {name}");
                }
                (Some("AT"), Some(at), Some(msg)) => {
                    // module id → the path the user knows
                    let shown = match at.split_once(':') {
                        Some((id, pos)) => match prog.files.iter().find(|f| f.id == id) {
                            Some(f) => format!("{}:{pos}", f.path),
                            None => at.to_string(),
                        },
                        None => at.to_string(),
                    };
                    if shown.is_empty() {
                        println!("        {}", unescape_line(msg));
                    } else {
                        println!("        {shown}  {}", unescape_line(msg));
                    }
                }
                _ => {}
            }
        }
        if !output.status.success() && file_tests == 0 {
            broken += 1;
            eprint!("{}", String::from_utf8_lossy(&output.stderr));
        } else if file_tests == 0 {
            println!("  (test 함수 없음)");
        }
    }
    println!("결과: 통과 {passed} · 실패 {failed} · 컴파일 실패 파일 {broken}");
    u8::from(failed > 0 || broken > 0)
}
