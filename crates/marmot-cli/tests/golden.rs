//! Golden tests: every folder under `tests/native/` holds a program (or names one with `entry`)
//! and `expected.json`, the runs to make and what each must print. The program is built with
//! `marmot build`, each run gets a fresh working folder (its `files` and `dirs`), and stdout, exit
//! code, stderr and the files it wrote (`after`) must match. `MARMOT_LEAK_CHECK=1`: a program that
//! ends normally must leave no heap value alive. `json: true` compares stdout as JSON.
//! `$BASE` in an argument is the address of a small local HTTP server.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A local HTTP server: `/` "hello", `/ok` "héllo ✓", `/moved` a redirect to `/ok`, else 404.
fn serve() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("address");
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 1024];
                while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
                    match stream.read(&mut chunk) {
                        Ok(0) | Err(_) => return,
                        Ok(n) => buf.extend_from_slice(&chunk[..n]),
                    }
                }
                let head = String::from_utf8_lossy(&buf).to_string();
                let path = head.split_whitespace().nth(1).unwrap_or("/").to_string();
                let (status, extra, body) = match path.as_str() {
                    "/" => ("200 OK", "", "hello"),
                    "/ok" => ("200 OK", "", "héllo ✓"),
                    "/moved" => ("302 Found", "Location: /ok\r\n", ""),
                    _ => ("404 Not Found", "", "nope"),
                };
                let resp = format!(
                    "HTTP/1.1 {status}\r\n{extra}Content-Type: text/plain;charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes());
            });
        }
    });
    format!("http://{addr}")
}

fn text(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or("").to_string()
}

/// Builds `entry` into `out`; the executable's path.
pub fn build(entry: &Path, out: &Path) -> Result<PathBuf, String> {
    let build = Command::new(env!("CARGO_BIN_EXE_marmot"))
        .arg("build")
        .arg(entry)
        .arg("--out")
        .arg(out)
        .output()
        .map_err(|e| e.to_string())?;
    if !build.status.success() {
        return Err(String::from_utf8_lossy(&build.stderr).to_string());
    }
    Ok(PathBuf::from(String::from_utf8_lossy(&build.stdout).trim()))
}

/// Checks one golden folder; returns the failures.
fn check(dir: &Path, base: &str, scratch: &Path) -> Vec<String> {
    let name = dir.file_name().unwrap_or_default().to_string_lossy().to_string();
    let spec: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("expected.json")).expect("expected.json"))
        .expect("expected.json is JSON");
    let entry = dir.join(spec["entry"].as_str().expect("entry"));
    let out = scratch.join(&name);
    let _ = std::fs::remove_dir_all(&out);
    let exe = match build(&entry, &out.join("bin")) {
        Ok(e) => e,
        Err(e) => return vec![format!("{name}: build failed: {e}")],
    };
    let mut fails = Vec::new();
    for (k, run) in spec["runs"].as_array().expect("runs").iter().enumerate() {
        let ws = out.join(format!("ws{k}"));
        prepare(&ws, run);
        let args: Vec<String> = run["args"]
            .as_array()
            .expect("args")
            .iter()
            .map(|a| a.as_str().unwrap_or("").replace("$BASE", base))
            .collect();
        // once as shipped, once in check mode (freed values poisoned: a double free or a use
        // after free stops the program with exit code 102)
        for rc_check in [false, true] {
            if rc_check {
                // the run may have written files: start again from the given ones
                let _ = std::fs::remove_dir_all(&ws);
                prepare(&ws, run);
            }
            let mut cmd = Command::new(&exe);
            cmd.args(&args).current_dir(&ws).env("MARMOT_LEAK_CHECK", "1");
            // `env`: environment variables of the run (for `env.get`)
            for (k, v) in run["env"].as_object().into_iter().flatten() {
                cmd.env(k, v.as_str().unwrap_or(""));
            }
            if rc_check {
                cmd.env("MARMOT_RC_CHECK", "1");
            }
            let label = format!("{name} run {k} {args:?}{}", if rc_check { " (MARMOT_RC_CHECK)" } else { "" });
            // `stdin`: the text the program reads on standard input (none: empty)
            let input = text(run, "stdin");
            cmd.stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped());
            let mut child = cmd.spawn().expect("runs");
            let mut si = child.stdin.take().expect("stdin");
            let feeder = std::thread::spawn(move || {
                let _ = si.write_all(input.as_bytes());
            });
            let output = child.wait_with_output().expect("finishes");
            let _ = feeder.join();
            fails.extend(compare(&label, &output, run, &ws));
        }
    }
    fails
}

/// Makes a run's working folder: its `dirs` and `files`.
fn prepare(ws: &Path, run: &Value) {
    std::fs::create_dir_all(ws).expect("workspace");
    for d in run.get("dirs").and_then(Value::as_array).into_iter().flatten() {
        std::fs::create_dir_all(ws.join(d.as_str().unwrap_or(""))).expect("dir");
    }
    for (rel, content) in run.get("files").and_then(Value::as_object).into_iter().flatten() {
        let p = ws.join(rel);
        std::fs::create_dir_all(p.parent().expect("parent")).expect("dir");
        std::fs::write(&p, content.as_str().unwrap_or("")).expect("file");
    }
}

/// What one run got wrong against its expectations.
fn compare(label: &str, res: &std::process::Output, run: &Value, ws: &Path) -> Vec<String> {
    let mut fails = Vec::new();
    let stdout = String::from_utf8_lossy(&res.stdout).to_string();
    let mut stderr = String::from_utf8_lossy(&res.stderr).to_string();
    let code = res.status.code().unwrap_or(-1);
    if i64::from(code) != run["code"].as_i64().unwrap_or(0) {
        fails.push(format!("{label}: exit code {code}, expected {}\nstderr: {stderr}", run["code"]));
    }
    let want = text(run, "stdout");
    let same = if run.get("json").and_then(Value::as_bool) == Some(true) {
        serde_json::from_str::<Value>(&stdout).ok() == serde_json::from_str::<Value>(&want).ok()
    } else {
        stdout == want
    };
    if !same {
        fails.push(format!("{label}: stdout\n  got:  {stdout:?}\n  want: {want:?}"));
    }
    // the leak report closes stderr when the program ends normally (not after a stop)
    if let Some(i) = stderr.rfind("marmot: live objects: ") {
        let report = stderr.split_off(i);
        if !report.starts_with("marmot: live objects: 0\n") {
            fails.push(format!("{label}: leaked: {report}"));
        }
        if let Some(n) = run.get("reused").and_then(Value::as_i64) {
            if !report.contains(&format!("marmot: reused: {n}\n")) {
                fails.push(format!("{label}: reuse count: {report}, expected {n}"));
            }
        }
    } else if code == 0 {
        fails.push(format!("{label}: no leak report on stderr: {stderr:?}"));
    }
    if stderr != text(run, "stderr") {
        fails.push(format!("{label}: stderr\n  got:  {stderr:?}\n  want: {:?}", text(run, "stderr")));
    }
    for (rel, content) in run.get("after").and_then(Value::as_object).into_iter().flatten() {
        let got = std::fs::read_to_string(ws.join(rel)).unwrap_or_else(|e| format!("<{e}>"));
        if got != content.as_str().unwrap_or("") {
            fails.push(format!("{label}: file {rel}\n  got:  {got:?}\n  want: {content}"));
        }
    }
    fails
}

#[test]
fn golden_programs() {
    let root = repo().join("tests/native");
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(&root)
        .expect("tests/native")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.join("expected.json").is_file())
        .collect();
    dirs.sort();
    // `MARMOT_GOLDEN=name`: only the folders whose name contains it (to run the related ones)
    if let Ok(only) = std::env::var("MARMOT_GOLDEN") {
        dirs.retain(|d| d.file_name().is_some_and(|n| n.to_string_lossy().contains(only.as_str())));
        assert!(!dirs.is_empty(), "no golden folder matches MARMOT_GOLDEN={only}");
    } else {
        assert!(dirs.len() >= 20, "golden folders: {}", dirs.len());
    }
    let base = serve();
    let scratch = std::env::temp_dir().join(format!("marmot-golden-{}", std::process::id()));
    let fails: Vec<String> = std::thread::scope(|s| {
        let handles: Vec<_> = dirs.iter().map(|d| s.spawn(|| check(d, &base, &scratch))).collect();
        handles.into_iter().flat_map(|h| h.join().expect("no panic")).collect()
    });
    let _ = std::fs::remove_dir_all(&scratch);
    assert!(fails.is_empty(), "{}", fails.join("\n"));
}
