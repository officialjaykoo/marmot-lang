//! `mmx` command line: check | ir | build | run.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "사용법:
  mmx check <파일.mmx.ts> [--format text|json] [--effects]   검증만 (빠름)
  mmx ir <파일.mmx.ts>                                         MMX-IR JSON 덤프
  mmx build <파일.mmx.ts> [--out 폴더]                          TS 출력 (기본 폴더: .mmx-out/<이름>)
  mmx run <파일.mmx.ts> [인자...] [--이름 값...]                 빌드 후 Bun으로 실행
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
}

fn parse_opts(args: &[String]) -> Result<Opts, u8> {
    let mut o = Opts { files: Vec::new(), format_json: false, effects: false, out: None };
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

/// Builds `file` (and its imports) into `out_dir`; returns (entry module, runner) paths.
fn build_to(file: &str, out_dir: &Path) -> Result<(PathBuf, PathBuf), u8> {
    let prog = load(file)?;
    if report(&prog, true) > 0 {
        return Err(1);
    }
    let files = match mmx::build_ts(&prog) {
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
