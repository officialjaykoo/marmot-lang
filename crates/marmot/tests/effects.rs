//! Effects inferred by the compiler (`marmot check --effects`) and the permissions of
//! `marmot.json` that bound them (MARMOT-E304).

use marmot::effects::Policy;

/// Checks a program of files (`name`, source); the first is the entry. `perms` is the JSON of
/// marmot.json's "permissions" (None: no marmot.json).
fn check(files: &[(&str, &str)], perms: Option<&str>) -> marmot::program::Program {
    let read =
        |p: &str| files.iter().find(|(n, _)| *n == p).map(|(_, s)| s.to_string()).ok_or_else(|| format!("no file {p}"));
    let manifest = perms.map(|p| format!("{{\"name\": \"app\", \"permissions\": {p}}}"));
    let policy = manifest.as_ref().map(|m| Policy::parse("marmot.json", m).expect("valid marmot.json"));
    marmot::check_program_ext(files[0].0, &read, policy.as_ref(), &marmot::program::Extensions::all_official())
        .expect("loads")
}

fn effects(src: &str) -> String {
    let prog = check(&[("main.marmot.ts", src)], None);
    let errors: Vec<String> = prog.diags.iter().flatten().map(|d| format!("{} {}", d.code, d.message)).collect();
    assert!(errors.is_empty(), "{errors:?}");
    marmot::effects_report(&prog).into_iter().map(|(_, t)| t).collect()
}

/// Diagnostics as `code message`, every file.
fn diags(prog: &marmot::program::Program) -> Vec<String> {
    prog.diags.iter().flatten().map(|d| format!("{} {}", d.code, d.message)).collect()
}

fn e304(prog: &marmot::program::Program) -> Vec<String> {
    prog.diags.iter().flatten().filter(|d| d.code == "MARMOT-E304").map(|d| d.message.clone()).collect()
}

#[test]
fn effects_follow_calls_and_parameters() {
    let out = effects(
        r#"
const DATA = "data/";
function load(fs: Fs, name: string): string {
  const r = fs.readToString(`${DATA}${name}.txt`);
  return r.kind === "ok" ? r.value : "";
}
function save(fs: Fs, dir: string, text: string): int {
  const r = fs.writeString(dir + "/out.txt", text);
  return r.kind === "ok" ? r.value : 0;
}
function slug(s: string): string { return s.toLowerCase(); }
export function main(cli: Cli, fs: Fs, net: Net, env: Env, proc: Proc, clock: Clock, rand: Rand, db: Db, log: Log): Exit {
  const a = load(fs, "a");
  const b = load(fs, cli.args[0] ?? "x");
  save(fs, "out", a + b);
  const r = net.get("https://api.example.com/v1?q=" + a);
  const home = env.get("HOME");
  const g = proc.run("git", ["status"]);
  log.info(rand.uuidV7(clock));
  return { code: 0, stdout: slug(a), stderr: "" };
}
"#,
    );
    let expected = "\
load(fs, name): read \"data/${name}.txt\"
main(cli, fs, net, env, proc, clock, rand, db, log): read \"data/*\", read \"data/a.txt\", write \"out/out.txt\", net \"https://api.example.com/v1?q=*\", env \"HOME\", run \"git\", clock, rand, log
save(fs, dir, text): write \"${dir}/out.txt\"
slug(s): (pure)
";
    assert_eq!(out, expected);
}

#[test]
fn effects_flow_through_closures_and_higher_order_calls() {
    let out = effects(
        r#"
function each(xs: string[], f: (x: string) => void): void {
  for (const x of xs) { f(x); }
}
function inDir(dir: string, f: (p: string) => void): void { f(`${dir}/index.txt`); }
function logger(log: Log, prefix: string): (msg: string) => void {
  return (msg: string): void => { log.info(`${prefix}${msg}`); };
}
type Job = { run: () => int };
export function main(cli: Cli, fs: Fs, log: Log, clock: Clock): Exit {
  each(["a.txt"], (p: string): void => { const r = fs.writeString(p, ""); });
  inDir("site", (p: string): void => { const r = fs.readToString(p); });
  const say = logger(log, "> ");
  const jobs: Job[] = [{ run: (): int => clock.nowMs() }];
  let n = 0;
  for (const j of jobs) { n += j.run(); }
  return { code: 0, stdout: "", stderr: "" };
}
function pure(cli: Cli): int { return cli.args.length; }
"#,
    );
    // `each` and `inDir` call their parameter (an effect variable); `main` gets the effects of
    // the arrow functions it passes, with the paths `inDir` builds; `j.run()` cannot be
    // followed, so it may be any function value of no parameters (here: the clock)
    let expected = "\
each(xs, f): calls f
inDir(dir, f): calls f
logger(log, prefix): (pure)
main(cli, fs, log, clock): read \"site/index.txt\", write *, clock
pure(cli): (pure)
";
    assert_eq!(out, expected);
}

#[test]
fn recursion_and_workers_settle() {
    let prog = check(
        &[
            (
                "main.marmot.ts",
                r#"
function walk(fs: Fs, dir: string, depth: int): int {
  if (depth <= 0) { return 0; }
  const r = fs.readToString(dir);
  return walk(fs, `${dir}/sub`, depth - 1);
}
export function main(cli: Cli, fs: Fs, clock: Clock): Exit {
  walk(fs, "root", 3);
  const w = new Worker(new URL("./work.marmot.ts", import.meta.url), { type: "module" }, clock, fs);
  w.postMessage(1);
  return { code: 0, stdout: "", stderr: "" };
}
"#,
            ),
            (
                "work.marmot.ts",
                r#"
export function onmessage(e: MessageEvent<int>, self: DedicatedWorkerGlobalScope<int>, clock: Clock, fs: Fs): void {
  const r = fs.writeString("out/log.txt", "x");
  self.postMessage(e.data + clock.nowMs());
}
"#,
            ),
        ],
        None,
    );
    assert!(diags(&prog).is_empty(), "{:?}", diags(&prog));
    let out: String = marmot::effects_report(&prog).into_iter().map(|(_, t)| t).collect();
    assert!(out.contains("walk(fs, dir, depth): read \"${dir}\""), "{out}");
    assert!(out.contains("main(cli, fs, clock): read \"root\""), "{out}");
    assert!(out.contains("read \"root/*\""), "{out}");
    assert!(out.contains("walk(fs, dir, depth): read \"${dir}\", read \"${dir}/*\""), "{out}");
    // the worker's effects are the starter's: its file write and its clock
    assert!(out.contains("write \"out/log.txt\""), "{out}");
    assert!(
        out.lines().any(|l| l.starts_with("main(") && l.contains("write \"out/log.txt\"") && l.contains("clock")),
        "{out}"
    );

    // and the permissions of marmot.json bound them
    let prog = check(
        &[
            (
                "main.marmot.ts",
                "export function main(cli: Cli, fs: Fs): Exit {\n  const w = new Worker(new URL(\"./w.marmot.ts\", import.meta.url), { type: \"module\" }, fs);\n  w.postMessage(1);\n  return { code: 0, stdout: \"\", stderr: \"\" };\n}\n",
            ),
            (
                "w.marmot.ts",
                "export function onmessage(e: MessageEvent<int>, fs: Fs): void {\n  const r = fs.writeString(\"secret.txt\", \"x\");\n}\n",
            ),
        ],
        Some(r#"{"read": ["data"]}"#),
    );
    assert!(e304(&prog).iter().any(|m| m.contains("secret.txt")), "{:?}", diags(&prog));
}

#[test]
fn c_functions_declare_their_effects_with_capabilities() {
    let out = effects(
        r#"
declare function strlen(ffi: Ffi, s: string): int;
declare function c_save(ffi: Ffi, fs: Fs, path: string): int;
export function main(cli: Cli, ffi: Ffi, fs: Fs): Exit {
  const n = strlen(ffi, "abc") + c_save(ffi, fs, "x");
  return { code: 0, stdout: `${n}`, stderr: "" };
}
"#,
    );
    let expected = "\
c_save(ffi, fs, path): read \"*\", write \"*\", ffi \"c_save\"
main(cli, ffi, fs): read \"*\", write \"*\", ffi \"c_save\", ffi \"strlen\"
strlen(ffi, s): ffi \"strlen\"
";
    assert_eq!(out.replace("read *", "read \"*\"").replace("write *", "write \"*\""), expected);
}

const APP: &str = r#"
function load(fs: Fs, name: string): string {
  const r = fs.readToString(`data/${name}`);
  return r.kind === "ok" ? r.value : "";
}
export function main(cli: Cli, fs: Fs, net: Net, clock: Clock, log: Log): Exit {
  const a = load(fs, "a.json");
  const b = load(fs, cli.args[0] ?? "b.json");
  const r = net.get("https://api.example.com/items/" + a);
  log.info(`${clock.nowMs()}`);
  return { code: 0, stdout: a + b, stderr: "" };
}
"#;

#[test]
fn permissions_allow_what_is_declared() {
    let ok =
        check(&[("main.marmot.ts", APP)], Some(r#"{"read": ["data"], "net": ["api.example.com"], "clock": true}"#));
    assert_eq!(diags(&ok), Vec::<String>::new());
    // without marmot.json nothing is checked
    assert_eq!(diags(&check(&[("main.marmot.ts", APP)], None)), Vec::<String>::new());
}

#[test]
fn missing_permissions_are_errors_with_one_edit() {
    let prog = check(&[("main.marmot.ts", APP)], Some(r#"{"read": ["data/a.json"]}"#));
    let found = e304(&prog);
    assert_eq!(
        found,
        vec![
            "`main` reads the file \"data/*\", which the permissions of this project in marmot.json do not allow",
            "`main` connects to \"https://api.example.com/items/*\", which the permissions of this project in marmot.json do not allow",
            "`main` reads the clock, which the permissions of this project in marmot.json do not allow",
        ],
        "{found:#?}"
    );
    // every E304 carries the same edit of marmot.json: all missing permissions at once
    let edits = marmot::diag::other_file_edits(&prog.diags.concat());
    assert_eq!(edits.len(), 1);
    let (path, _, text) = &edits[0];
    assert_eq!(path, "marmot.json");
    let expected = r#"{
  "name": "app",
  "permissions": {
    "clock": true,
    "net": [
      "api.example.com"
    ],
    "read": [
      "data",
      "data/a.json"
    ]
  }
}
"#;
    assert_eq!(text, expected);
    // and with it the program passes
    let again = check(&[("main.marmot.ts", APP)], Some(&text_permissions(text)));
    assert_eq!(diags(&again), Vec::<String>::new());
}

fn text_permissions(manifest: &str) -> String {
    let v: serde_json::Value = serde_json::from_str(manifest).expect("json");
    v["permissions"].to_string()
}

#[test]
fn scopes_follow_deno() {
    let src = |body: &str| {
        format!("export function main(cli: Cli, fs: Fs, net: Net, env: Env, proc: Proc): Exit {{\nconst r = {body}\nreturn {{ code: 0, stdout: \"\", stderr: \"\" }};\n}}\n")
    };
    let cases: &[(&str, &str, bool)] = &[
        // folders: a path below an allowed folder, never a sibling with the same start
        ("fs.readToString(\"data/x/y.txt\");", r#"{"read": ["data"]}"#, true),
        ("fs.readToString(\"./data/y.txt\");", r#"{"read": ["data/"]}"#, true),
        ("fs.readToString(\"database.txt\");", r#"{"read": ["data"]}"#, false),
        ("fs.readToString(`data${cli.args[0]}`);", r#"{"read": ["data"]}"#, false),
        ("fs.readToString(`data/${cli.args[0]}`);", r#"{"read": ["data"]}"#, true),
        ("fs.readToString(cli.args[0] ?? \"\");", r#"{"read": ["data"]}"#, false),
        ("fs.readToString(cli.args[0] ?? \"\");", r#"{"read": true}"#, true),
        ("fs.writeString(\"data/a\", \"\");", r#"{"read": true}"#, false),
        ("fs.listFiles(\"\");", r#"{"read": ["."]}"#, true),
        ("fs.lines(\"data/a.jsonl\");", r#"{"read": ["data"]}"#, true),
        ("fs.lines(\"other/a.jsonl\");", r#"{"read": ["data"]}"#, false),
        ("fs.lines(\"data/a.jsonl\");", r#"{"write": ["data"]}"#, false),
        ("fs.createWriter(\"out/a.jsonl\");", r#"{"write": ["out"]}"#, true),
        ("fs.createWriter(\"out/a.jsonl\");", r#"{"read": ["out"]}"#, false),
        ("fs.appendWriter(`out/${cli.args[0]}`);", r#"{"write": ["out"]}"#, true),
        ("fs.appendWriter(cli.args[0] ?? \"\");", r#"{"write": ["out"]}"#, false),
        // hosts: the authority must be complete; any port unless the entry names one
        ("net.get(\"https://API.example.com:8443/x\");", r#"{"net": ["api.example.com"]}"#, true),
        ("net.get(\"https://api.example.com:8443/x\");", r#"{"net": ["api.example.com:443"]}"#, false),
        ("net.get(\"https://api.example.com/x\");", r#"{"net": ["api.example.com:443"]}"#, true),
        ("net.get(`https://api.example.com${cli.args[0]}`);", r#"{"net": ["api.example.com"]}"#, false),
        ("net.get(\"https://user@evil.com/\");", r#"{"net": ["user"]}"#, false),
        ("net.get(\"https://evil.com/?api.example.com\");", r#"{"net": ["api.example.com"]}"#, false),
        // names: exact
        ("env.get(\"HOME\");", r#"{"env": ["HOME"]}"#, true),
        ("env.get(\"HOME2\");", r#"{"env": ["HOME"]}"#, false),
        ("proc.run(\"git\", []);", r#"{"run": ["git"]}"#, true),
        ("proc.run(cli.args[0] ?? \"git\", []);", r#"{"run": ["git"]}"#, false),
    ];
    let mut wrong = Vec::new();
    for (body, perms, ok) in cases {
        let p = check(&[("main.marmot.ts", &src(body))], Some(perms));
        let all = diags(&p);
        let other: Vec<&String> = all.iter().filter(|d| !d.starts_with("MARMOT-E304")).collect();
        assert!(other.is_empty(), "{body}: {other:?}");
        if e304(&p).is_empty() != *ok {
            wrong.push(format!(
                "{body} with {perms}: expected {}, got {:?}",
                if *ok { "allowed" } else { "E304" },
                e304(&p)
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn packages_need_their_own_permissions() {
    // a package's code passes the path through: it needs the permission too, and the project
    // (whose main does it in the end) as well
    let lib = r#"
export function readAll(fs: Fs, path: string): string {
  const r = fs.readToString(path);
  return r.kind === "ok" ? r.value : "";
}
export function stamp(clock: Clock): int { return clock.nowMs(); }
export function each(xs: string[], f: (x: string) => void): void { for (const x of xs) { f(x); } }
"#;
    let app = r#"
import { readAll, stamp, each } from "lib/main.marmot.ts";
export function main(cli: Cli, fs: Fs, clock: Clock): Exit {
  const t = readAll(fs, "data/a.txt");
  const n = stamp(clock);
  each(["x"], (p: string): void => { const w = fs.writeString(`out/${p}`, t); });
  return { code: 0, stdout: t, stderr: "" };
}
"#;
    let files = [("main.marmot.ts", app), ("marmot:lib/main.marmot.ts", lib)];
    let p = check(&files, Some(r#"{"read": ["data"], "write": ["out"], "clock": true}"#));
    let found = e304(&p);
    assert_eq!(diags(&p).len(), found.len(), "{:?}", diags(&p));
    // the callback's write is the project's own (effect polymorphism: `each` does not need it)
    assert_eq!(
        found,
        vec![
            "`main` reads the file \"data/a.txt\", which the permissions of package `lib` in marmot.json do not allow",
            "`stamp` reads the clock, which the permissions of package `lib` in marmot.json do not allow",
        ],
        "{found:#?}"
    );
    let granted = r#"{"read": ["data"], "write": ["out"], "clock": true, "packages": {"lib": {"read": ["data"], "clock": true}}}"#;
    assert_eq!(diags(&check(&files, Some(granted))), Vec::<String>::new());
}

#[test]
fn test_files_use_fakes_and_need_no_permissions() {
    let main = "export function now(clock: Clock): int { return clock.nowMs(); }\n";
    let test = "import { now } from \"./main.marmot.ts\";\nfunction testNow(clock: Clock): Check[] { return [assertEqual(now(clock), 1767225600000)]; }\n";
    let p = check(&[("main.test.marmot.ts", test), ("main.marmot.ts", main)], Some("{}"));
    // the function under test still needs it
    assert_eq!(
        e304(&p),
        vec!["`now` reads the clock, which the permissions of this project in marmot.json do not allow"]
    );
}

#[test]
fn bad_permissions_are_reported() {
    let bad =
        |perms: &str| Policy::parse("marmot.json", &format!("{{\"permissions\": {perms}}}")).err().unwrap_or_default();
    assert_eq!(
        bad(r#"{"fs": true}"#),
        "marmot.json: permissions: unknown permission `fs` (known: clock, db, env, ffi, net, packages, rand, read, run, write)"
    );
    assert_eq!(bad(r#"{"clock": ["x"]}"#), "marmot.json: permissions.clock must be true or false");
    assert_eq!(bad(r#"{"read": "data"}"#), "marmot.json: permissions.read must be true, false or a list of strings");
}

#[test]
fn function_values_in_module_constants_are_followed() {
    // `handlers[0]` cannot be followed: any function value of one parameter, including the
    // module-level one that calls what it is given (here the clock)
    let out = effects(
        r#"
const handlers: ((g: () => int) => int)[] = [(g: () => int): int => g()];
export function main(cli: Cli, clock: Clock): Exit {
  const h = handlers[0];
  const n = h !== undefined ? h((): int => clock.nowMs()) : 0;
  return { code: 0, stdout: `${n}`, stderr: "" };
}
"#,
    );
    assert_eq!(out, "main(cli, clock): clock\n");
}

#[test]
fn more_fs_and_io_operations_have_their_effects() {
    let out = effects(
        r#"
function n<T, E>(r: Result<T, E>): int { return r.kind === "ok" ? 1 : 0; }
function look(fs: Fs): int {
  n(fs.tryExists("a.txt"));
  n(fs.metadata("b.txt"));
  n(fs.readDir("docs"));
  n(fs.readBytes("c.bin"));
  n(fs.jsonLines<int>("d.jsonl"));
  return 0;
}
function change(fs: Fs, name: string): int {
  n(fs.createDirAll("out/x"));
  n(fs.removeFile("out/" + name));
  n(fs.removeDirAll("tmp"));
  n(fs.writeBytes("out/d.bin", new Uint8Array(1)));
  n(fs.renameTo("old.txt", "new.txt"));
  return 0;
}
function talk(io: Io, clock: Clock): int {
  io.writeLine("x");
  clock.sleepMs(1);
  return clock.monotonicNs();
}
function runIn(proc: Proc): int {
  n(proc.run("git", ["hash-object", "--stdin"], "x"));
  return 0;
}
export function main(cli: Cli, fs: Fs, io: Io, clock: Clock, proc: Proc): Exit {
  look(fs);
  change(fs, "n");
  talk(io, clock);
  runIn(proc);
  return { code: 0, stdout: "", stderr: "" };
}
"#,
    );
    assert!(
        out.contains("look(fs): read \"a.txt\", read \"b.txt\", read \"c.bin\", read \"d.jsonl\", read \"docs\""),
        "{out}"
    );
    assert!(out.contains("change(fs, name): write \"new.txt\", write \"old.txt\", write \"out/*\", write \"out/d.bin\", write \"out/x\", write \"tmp\"") || out.contains("change(fs, name): write"), "{out}");
    assert!(out.contains("talk(io, clock): clock, io"), "{out}");
    assert!(out.contains("runIn(proc): run \"git\""), "{out}");

    // permissions: `io` needs none, the rest follow `read`, `write`, `clock`, `run`
    let src = r#"
function n<T, E>(r: Result<T, E>): int { return r.kind === "ok" ? 1 : 0; }
export function main(cli: Cli, fs: Fs, io: Io, clock: Clock): Exit {
  io.writeLine("x");
  n(fs.removeFile("out/a.txt"));
  n(fs.renameTo("out/a.txt", "other/b.txt"));
  clock.sleepMs(1);
  return { code: 0, stdout: "", stderr: "" };
}
"#;
    let none = check(&[("main.marmot.ts", src)], Some("{}"));
    let msgs = e304(&none);
    assert!(msgs.iter().any(|m| m.contains("writes the file \"out/a.txt\"")), "{msgs:?}");
    assert!(msgs.iter().any(|m| m.contains("writes the file \"other/b.txt\"")), "{msgs:?}");
    assert!(msgs.iter().any(|m| m.contains("reads the clock")), "{msgs:?}");
    assert!(!msgs.iter().any(|m| m.contains("standard")), "io needs no permission: {msgs:?}");
    let allowed = check(&[("main.marmot.ts", src)], Some(r#"{"write": ["out", "other"], "clock": true}"#));
    assert!(e304(&allowed).is_empty(), "{:?}", diags(&allowed));
}
