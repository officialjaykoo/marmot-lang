//! `marmot` command line: check | ir | build | run.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

mod lsp;
mod packages;

const USAGE: &str = "사용법:
  marmot check <파일.marmot.ts> [--format text|json] [--effects]   검증만 (빠름)
  marmot fix <파일.marmot.ts>...                                      오류의 '고치기 (marmot fix)'를 파일에 적용하고 다시 검사
  marmot ir <파일.marmot.ts>                                         Marmot IR JSON 덤프
  marmot build <파일.marmot.ts> [--out 폴더] [--link 이름] [--link-dir 폴더]  실행 파일 (기본 폴더: .marmot-out/<이름>; --link: C 라이브러리)
  marmot run [--link 이름] [--link-dir 폴더] <파일.marmot.ts> [인자...] [--이름 값...]  빌드 후 실행 (파일 뒤는 모두 프로그램 몫)
  marmot run <파일.marmot.ts> <함수> '<JSON 인자>'                     (main이 없을 때) 내보낸 함수 하나를 실행
  marmot test [파일·폴더...]                                       *.test.marmot.ts 의 test 함수 실행 (기본: 현재 폴더)
  marmot doc [--out 폴더]                                          API 레퍼런스 생성 (기본: docs/reference)
  marmot add <git 주소>@<태그> [--as 이름]                         패키지 추가 (marmot.json·marmot.lock)
  marmot fetch                                                     marmot.lock의 패키지를 받아 둠 (내용 해시 확인)
  marmot lsp                                                       언어 서버 (표준 입출력, VS Code 확장이 띄움)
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
        "lsp" => lsp::run(),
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
            eprintln!("레퍼런스를 만들 수 없습니다 (컴파일러 버그):\n{e}");
            return 1;
        }
    };
    if let Err(e) = std::fs::create_dir_all(&out) {
        eprintln!("폴더를 만들 수 없습니다: {}: {e}", out.display());
        return 2;
    }
    for (name, text) in &pages {
        if let Err(e) = std::fs::write(out.join(name), text) {
            eprintln!("파일을 쓸 수 없습니다: {name}: {e}");
            return 2;
        }
    }
    println!("{}개 파일: {}", pages.len(), display_path(&out.to_string_lossy()));
    0
}

/// Path as shown in diagnostics and generated files: forward slashes only.
fn display_path(p: &str) -> String {
    p.replace('\\', "/")
}

/// Loads and checks `path` with everything it imports.
fn load(path: &str) -> Result<marmot::program::Program, u8> {
    if !path.ends_with(".marmot.ts") {
        eprintln!("소스 파일은 .marmot.ts 로 끝나야 합니다: {path}");
        return Err(2);
    }
    let packages = match packages::resolve(path) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{e}");
            return Err(2);
        }
    };
    marmot::check_program(&display_path(path), &|p: &str| packages::read(&packages, p)).map_err(|e| {
        eprintln!("파일을 읽을 수 없습니다: {path}: {e}");
        2
    })
}

/// Prints every file's diagnostics (text) to stderr or stdout; returns the error count.
fn report(prog: &marmot::program::Program, to_stderr: bool) -> usize {
    let mut text = String::new();
    for (f, diags) in prog.files.iter().zip(prog.diags.iter()) {
        if !diags.is_empty() {
            text.push_str(&marmot::diag::render_text(&f.path, &f.src, diags));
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
    /// Linker arguments for C libraries: `--link name` → `-lname`, `--link-dir d` → `-Ld`.
    link: Vec<String>,
}

fn parse_opts(args: &[String]) -> Result<Opts, u8> {
    let mut o = Opts { files: Vec::new(), format_json: false, effects: false, out: None, link: Vec::new() };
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
            flag @ ("--link" | "--link-dir") => {
                i += 1;
                match args.get(i) {
                    Some(v) if flag == "--link" => o.link.push(format!("-l{v}")),
                    Some(v) => o.link.push(format!("-L{v}")),
                    None => {
                        eprintln!("{flag} 다음에 이름이 필요합니다");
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
                reports.push(marmot::diag::to_json(&file.path, &file.src, diags));
            }
        } else if prog.error_count() == 0 {
            println!("{}: 문제 없음", prog.files[prog.entry].path);
            if opts.effects {
                let many = prog.modules.len() > 1;
                for (file, module) in prog.files.iter().zip(prog.modules.iter()) {
                    if many {
                        println!("[{}]", file.path);
                    }
                    print!("{}", marmot::effects_report(module));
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
    if args.is_empty() || args.iter().any(|a| a.starts_with("--")) {
        eprint!("{USAGE}");
        return 2;
    }
    let mut failed = false;
    for f in args {
        let mut total = 0;
        // each round applies at least one edit; the bound only stops an edit that keeps coming back
        for _ in 0..20 {
            let prog = match load(f) {
                Ok(p) => p,
                Err(c) => return c,
            };
            let (file, diags) = (&prog.files[prog.entry], &prog.diags[prog.entry]);
            let (text, n) = marmot::diag::apply_edits(&file.src, diags);
            if n == 0 {
                break;
            }
            for note in marmot::diag::ts_changes(&file.path, &file.src, diags) {
                println!("주의: {note}");
            }
            if let Err(e) = std::fs::write(f, text) {
                eprintln!("파일을 쓸 수 없습니다: {f}: {e}");
                return 2;
            }
            total += n;
        }
        let prog = match load(f) {
            Ok(p) => p,
            Err(c) => return c,
        };
        let path = &prog.files[prog.entry].path;
        if prog.error_count() == 0 {
            println!("{path}: {total}곳 고침, 문제 없음");
        } else {
            println!("{path}: {total}곳 고침, 남은 오류는 직접 고칩니다");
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
    let prog = match load(&opts.files[0]) {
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
fn build_file(file: &str, out_dir: &Path, link: &[String]) -> Result<PathBuf, u8> {
    let prog = load(file)?;
    if report(&prog, true) > 0 {
        return Err(1);
    }
    build_native(&prog, &stem(file), out_dir, false, link)
}

/// Native build: `<out>/<name>.o` from Cranelift, linked by the C linker with the runtime static
/// library (`marmot-rt`, built by cargo next to `marmot`) into `<out>/<name>` (`.exe` on Windows).
/// No rustc runs here. `tests`: the program runs the test function its first argument names.
/// `link`: arguments for C libraries the program's `declare function`s live in.
fn build_native(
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
        eprintln!("파일을 쓸 수 없습니다: {}: {e}", obj_path.display());
        return Err(2);
    }
    let lib = runtime_lib()?;
    let exe = out_dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    if env!("MARMOT_TARGET").ends_with("msvc") {
        eprintln!("네이티브 출력의 링크는 아직 MSVC 대상을 다루지 않습니다 (gnu 대상의 marmot를 쓰세요)");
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
                    "링크 실패: {linker}가 실패했습니다. `declare function`의 C 기호가 없다고 하면 \
                     C 라이브러리를 --link 이름 [--link-dir 폴더]로 주세요 (그 밖에는 컴파일러 버그일 수 있습니다)"
                );
            } else {
                eprintln!("링크 실패: {linker}가 실패했습니다 (컴파일러 버그일 수 있습니다)");
            }
            Err(3)
        }
        Err(e) => {
            eprintln!("네이티브 출력의 링크에는 C 링커가 필요합니다 ({linker}, MARMOT_LINKER로 바꿀 수 있음): {e}");
            Err(2)
        }
    }
}

/// The runtime static library: `MARMOT_RT_LIB`, else next to the `marmot` executable.
fn runtime_lib() -> Result<PathBuf, u8> {
    if let Some(p) = std::env::var_os("MARMOT_RT_LIB") {
        return Ok(PathBuf::from(p));
    }
    let lib = std::env::current_exe().ok().and_then(|exe| exe.parent().map(|d| d.join("libmarmot_rt.a")));
    match lib {
        Some(l) if l.is_file() => Ok(l),
        _ => {
            eprintln!("네이티브 런타임 라이브러리(libmarmot_rt.a)를 marmot 옆에서 찾지 못했습니다 (cargo build로 함께 만들거나 MARMOT_RT_LIB로 알려 주세요)");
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
    match build_file(f, Path::new(&out), &opts.link) {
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
    let mut i = 0;
    while let Some(flag @ ("--link" | "--link-dir")) = args.get(i).map(String::as_str) {
        let Some(v) = args.get(i + 1) else {
            eprintln!("{flag} 다음에 이름이 필요합니다");
            return 2;
        };
        link.push(if flag == "--link" { format!("-l{v}") } else { format!("-L{v}") });
        i += 2;
    }
    let Some(file) = args.get(i) else {
        eprint!("{USAGE}");
        return 2;
    };
    let exe = match build_file(file, &scratch("marmot-run", file), &link) {
        Ok(e) => e,
        Err(c) => return c,
    };
    let status = std::process::Command::new(&exe).args(&args[i + 1..]).status();
    match status {
        Ok(s) => s.code().map(|c| c.clamp(0, 255) as u8).unwrap_or(1),
        Err(e) => {
            eprintln!("실행 파일을 실행할 수 없습니다: {}: {e}", exe.display());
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
        eprintln!("테스트 파일(*.test.marmot.ts)을 찾지 못했습니다");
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
        let tests: Vec<String> = prog.modules[prog.entry]
            .items
            .iter()
            .filter_map(|it| match it {
                marmot::ir::Item::Fn(f) if f.name.starts_with("test") => Some(f.name.clone()),
                _ => None,
            })
            .collect();
        if tests.is_empty() {
            println!("  (test 함수 없음)");
            continue;
        }
        let out = scratch("marmot-test", &format!("{k}-{file}"));
        let _ = std::fs::remove_dir_all(&out);
        let exe = match build_native(&prog, &stem(file), &out, true, &[]) {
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
                    eprintln!("실행 파일을 실행할 수 없습니다: {}: {e}", exe.display());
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
                        println!("  통과  {name}");
                    }
                    (Some("FAIL"), Some(name), _) => {
                        failed += 1;
                        seen = true;
                        println!("  실패  {name}");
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
                println!("  실패  {name}");
                let msg = String::from_utf8_lossy(&output.stderr);
                println!("        실행 중 멈춤: {}", msg.trim());
            }
        }
    }
    println!("결과: 통과 {passed} · 실패 {failed} · 컴파일 실패 파일 {broken}");
    u8::from(failed > 0 || broken > 0)
}

/// Whether the program calls C functions (`declare function`).
fn prog_declares_c(prog: &marmot::program::Program) -> bool {
    prog.modules.iter().flat_map(|m| &m.items).any(|it| matches!(it, marmot::ir::Item::Fn(f) if f.external))
}
