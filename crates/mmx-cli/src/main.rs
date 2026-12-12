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

fn read_source(path: &str) -> Result<String, u8> {
    if !path.ends_with(".mmx.ts") {
        eprintln!("소스 파일은 .mmx.ts 로 끝나야 합니다: {path}");
        return Err(2);
    }
    std::fs::read_to_string(path).map_err(|e| {
        eprintln!("파일을 읽을 수 없습니다: {path}: {e}");
        2
    })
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
        let src = match read_source(f) {
            Ok(s) => s,
            Err(c) => return c,
        };
        let shown = display_path(f);
        let checked = mmx::check_source(&shown, &src);
        failed |= !checked.diags.is_empty();
        if opts.format_json {
            reports.push(mmx::diag::to_json(&shown, &src, &checked.diags));
        } else if checked.diags.is_empty() {
            println!("{shown}: 문제 없음");
            if opts.effects {
                print!("{}", mmx::effects_report(&checked.module));
            }
        } else {
            print!("{}", mmx::diag::render_text(&shown, &src, &checked.diags));
            println!("{shown}: 오류 {}개", checked.diags.len());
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
    let f = &opts.files[0];
    let src = match read_source(f) {
        Ok(s) => s,
        Err(c) => return c,
    };
    let shown = display_path(f);
    let checked = mmx::check_source(&shown, &src);
    if !checked.diags.is_empty() {
        eprint!("{}", mmx::diag::render_text(&shown, &src, &checked.diags));
        return 1;
    }
    print!("{}", checked.module.to_json().pretty());
    0
}

fn stem(path: &str) -> String {
    let name = Path::new(path).file_name().and_then(|n| n.to_str()).unwrap_or("main.mmx.ts");
    name.trim_end_matches(".mmx.ts").to_string()
}

/// Builds `file` into `out_dir`; returns the entry module path on success.
fn build_to(file: &str, out_dir: &Path) -> Result<PathBuf, u8> {
    let src = read_source(file)?;
    let shown = display_path(file);
    let checked = mmx::check_source(&shown, &src);
    if !checked.diags.is_empty() {
        eprint!("{}", mmx::diag::render_text(&shown, &src, &checked.diags));
        eprintln!("{shown}: 오류 {}개", checked.diags.len());
        return Err(1);
    }
    let name = stem(file);
    let files = match mmx::build_ts(&checked.module, &name) {
        Ok(f) => f,
        Err(msg) => {
            eprintln!("컴파일러 내부 오류 (우리 잘못입니다): {msg}");
            return Err(3);
        }
    };
    if let Err(e) = std::fs::create_dir_all(out_dir) {
        eprintln!("폴더를 만들 수 없습니다: {}: {e}", out_dir.display());
        return Err(2);
    }
    for (rel, text) in &files {
        let p = out_dir.join(rel);
        if let Err(e) = std::fs::write(&p, text) {
            eprintln!("파일을 쓸 수 없습니다: {}: {e}", p.display());
            return Err(2);
        }
    }
    Ok(out_dir.join(format!("{name}.ts")))
}

fn cmd_build(args: &[String]) -> u8 {
    let opts = match parse_opts(args) {
        Ok(o) => o,
        Err(c) => return c,
    };
    let f = &opts.files[0];
    let out = opts.out.clone().unwrap_or_else(|| format!(".mmx-out/{}", stem(f)));
    match build_to(f, Path::new(&out)) {
        Ok(entry) => {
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
    let entry = match build_to(file, &out) {
        Ok(e) => e,
        Err(c) => return c,
    };
    let runner = entry.with_file_name(format!("{}.run.ts", stem(file)));
    let status = std::process::Command::new("bun").arg(&runner).args(&args[1..]).status();
    match status {
        Ok(s) => s.code().map(|c| c.clamp(0, 255) as u8).unwrap_or(1),
        Err(e) => {
            eprintln!("bun을 실행할 수 없습니다: {e}");
            2
        }
    }
}
