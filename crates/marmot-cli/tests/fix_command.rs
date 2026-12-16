//! `marmot fix`: applies the diagnostics' exact edits to the named file, round after round, and
//! checks again. `tests/fix/before.marmot.ts` becomes `tests/fix/after.marmot.ts` byte for byte, which
//! passes the check; a second run changes nothing (deterministic, no edit left).

use std::path::{Path, PathBuf};
use std::process::Command;

fn marmot(args: &[&str]) -> (i32, String) {
    let res = Command::new(env!("CARGO_BIN_EXE_marmot")).args(args).output().expect("marmot runs");
    (res.status.code().unwrap_or(-1), String::from_utf8_lossy(&res.stdout).into_owned())
}

fn work(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("fix_command");
    std::fs::create_dir_all(&dir).expect("tmp dir");
    dir.join(name)
}

fn read(p: &Path) -> String {
    std::fs::read_to_string(p).expect("read").replace("\r\n", "\n")
}

#[test]
fn marmot_fix_applies_every_edit_and_checks_again() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let file = work("habits.marmot.ts");
    std::fs::write(&file, read(&root.join("tests/fix/before.marmot.ts"))).expect("copy");
    let path = file.to_string_lossy().into_owned();

    let (code, out) = marmot(&["fix", &path]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("applied 9 edits, no errors"), "{out}");
    assert_eq!(read(&file), read(&root.join("tests/fix/after.marmot.ts")));
    // the copy (`const zs = ys;`) and the field rewrites change what TS would do: said so
    assert!(out.contains("habits.marmot.ts:29: it copies"), "{out}");
    assert!(out.contains("habits.marmot.ts:28: it builds a new inner record"), "{out}");

    let (code, out) = marmot(&["fix", &path]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("applied 0 edits, no errors"), "{out}");
    assert_eq!(read(&file), read(&root.join("tests/fix/after.marmot.ts")));
}

#[test]
fn marmot_fix_leaves_what_has_no_exact_edit() {
    // an iterator object has no exact edit (the right loop depends on how it is used); `==`
    // next to it is still fixed
    let src = "export function f(xs: int[]): int {\n  const k = xs.keys();\n  if (xs.length == 0) {\n    return 0;\n  }\n  return 1;\n}\n";
    let file = work("partial.marmot.ts");
    std::fs::write(&file, src).expect("write");
    let path = file.to_string_lossy().into_owned();
    let (code, out) = marmot(&["fix", &path]);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("applied 1 edit; fix the remaining errors by hand"), "{out}");
    assert!(out.contains("MARMOT-E205"), "{out}");
    assert_eq!(read(&file), src.replace("length == 0", "length === 0"));

    // the JSON report carries the edit for editors
    let (_, json) = marmot(&["check", "--format", "json", &path]);
    assert!(!json.contains("\"edit\""), "{json}");
    std::fs::write(&file, "export function f(a: int): boolean { return a == 1; }\n").expect("write");
    let (_, json) = marmot(&["check", "--format", "json", &path]);
    assert!(json.contains("\"edit\"") && json.contains("\"text\": \"===\""), "{json}");
    assert!(json.contains("\"column\": 47") && json.contains("\"end_column\": 49"), "{json}");
}

#[test]
fn marmot_fix_rewrites_string_and_throw_habits() {
    let before = "export function head(s: string): string | undefined {\n  return s[0];\n}\n\
export function code(s: string): int | undefined {\n  return s.charCodeAt(1);\n}\n\
export function mid(s: string): string {\n  return s.substr(1, 2) + s.substr(3);\n}\n\
export function fail(n: int, ok: boolean): int {\n  if (n < 0) {\n    throw \"negative\";\n  }\n  if (n > 9) {\n    throw n;\n  }\n  if (ok) {\n    throw ok;\n  }\n  return n;\n}\n";
    let after = "export function head(s: string): string | undefined {\n  return s.at(0);\n}\n\
export function code(s: string): int | undefined {\n  return s.codePointAt(1);\n}\n\
export function mid(s: string): string {\n  return s.slice(1, 3) + s.slice(3);\n}\n\
export function fail(n: int, ok: boolean): int {\n  if (n < 0) {\n    throw new Error(\"negative\");\n  }\n  if (n > 9) {\n    throw new Error(String(n));\n  }\n  if (ok) {\n    throw new Error(String(ok));\n  }\n  return n;\n}\n";
    let file = work("string_habits.marmot.ts");
    std::fs::write(&file, before).expect("write");
    let path = file.to_string_lossy().into_owned();
    let (code, out) = marmot(&["fix", &path]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("applied 7 edits, no errors"), "{out}");
    assert!(out.contains("it gives an Option<int>: none instead of NaN"), "{out}");
    assert!(out.contains("catch gets an Error whose message is the text"), "{out}");
    assert_eq!(read(&file), after);
}

/// A missing permission (E304) is an edit of marmot.json: `marmot fix` adds every missing
/// permission at once, as narrow as the checker sees the values, and the program then passes.
#[test]
fn marmot_fix_adds_missing_permissions_to_marmot_json() {
    let dir = work("permissions");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    std::fs::write(dir.join("marmot.json"), "{\n  \"name\": \"app\"\n}\n").expect("manifest");
    let main = dir.join("main.marmot.ts");
    std::fs::write(
        &main,
        "export function main(cli: Cli, fs: Fs, clock: Clock, log: Log): Exit {\n  const r = fs.readToString(`data/${cli.args[0] ?? \"a.txt\"}`);\n  log.info(`${clock.nowMs()}`);\n  return { code: 0, stdout: r.kind === \"ok\" ? r.value : \"\", stderr: \"\" };\n}\n",
    )
    .expect("main");
    let path = main.to_string_lossy().into_owned();
    let (code, out) = marmot(&["check", &path]);
    assert_eq!(code, 1, "{out}");
    assert!(
        out.contains("error[MARMOT-E304]: `main` reads the file \"data/*\", which the permissions of this project in"),
        "{out}"
    );
    assert!(out.contains("error[MARMOT-E304]: `main` reads the clock"), "{out}");
    assert!(out.contains("= fix (marmot fix): add \"read\": [\"data\"] to \"permissions\" in"), "{out}");
    // the JSON form names the file the edit is for
    let (_, json) = marmot(&["check", "--format", "json", &path]);
    assert!(json.contains("\"file\": \"") && json.contains("marmot.json\""), "{json}");

    let (code, out) = marmot(&["fix", &path]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("added the missing permissions"), "{out}");
    let expected = "{\n  \"name\": \"app\",\n  \"permissions\": {\n    \"clock\": true,\n    \"read\": [\n      \"data\"\n    ]\n  }\n}\n";
    assert_eq!(read(&dir.join("marmot.json")), expected);
    let (code, out) = marmot(&["check", "--effects", &path]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("main(cli, fs, clock, log): read \"data/*\", clock, log"), "{out}");
}
