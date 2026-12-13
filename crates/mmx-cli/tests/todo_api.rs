//! `apps/todo-api`: builds the HTTP server, starts it on a free port (`--port 0`) with a fresh
//! SQLite file, and walks through the REST scenario with plain HTTP/1.1 requests. A second start
//! on the same file checks that the data was stored.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use serde_json::{json, Value};

struct Server {
    child: Child,
    port: u16,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn start(exe: &Path, db: &Path) -> Server {
    let mut child =
        Command::new(exe).args(["--port", "0", "--db"]).arg(db).stdout(Stdio::piped()).spawn().expect("server starts");
    let mut line = String::new();
    BufReader::new(child.stdout.take().expect("stdout")).read_line(&mut line).expect("first line");
    let port = line
        .trim()
        .rsplit(':')
        .next()
        .and_then(|p| p.parse().ok())
        .unwrap_or_else(|| panic!("listening line: {line:?}"));
    Server { child, port }
}

/// One request; (status, JSON body or `null` when empty).
fn call(port: u16, method: &str, path: &str, body: &str) -> (u16, Value) {
    let (status, _, value) = call_head(port, method, path, body);
    (status, value)
}

/// One request; (status, lower-cased head, JSON body or `null` when empty).
fn call_head(port: u16, method: &str, path: &str, body: &str) -> (u16, String, Value) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    s.write_all(req.as_bytes()).expect("send");
    let mut raw = String::new();
    s.read_to_string(&mut raw).expect("read");
    let (head, text) = raw.split_once("\r\n\r\n").expect("response");
    let status = head.split(' ').nth(1).and_then(|c| c.parse().ok()).expect("status");
    let head = head.to_ascii_lowercase();
    if text.is_empty() {
        return (status, head, Value::Null);
    }
    assert!(head.contains("content-type: application/json"), "{head}");
    (status, head, serde_json::from_str(text).unwrap_or_else(|e| panic!("{e}: {text}")))
}

#[test]
fn todo_api_scenario() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = std::env::temp_dir().join(format!("mmx-todo-{}", std::process::id()));
    let out = Command::new(env!("CARGO_BIN_EXE_mmx"))
        .arg("build")
        .arg(root.join("apps/todo-api/main.mmx.ts"))
        .arg("--out")
        .arg(&dir)
        .output()
        .expect("mmx build");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let exe = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
    let db = dir.join("todos.db");

    let server = start(&exe, &db);
    let p = server.port;
    assert_eq!(call(p, "GET", "/todos", ""), (200, json!({ "items": [] })));
    let (s, head, milk) = call_head(p, "POST", "/todos", r#"{"title":"우유 사기"}"#);
    assert_eq!((s, &milk["title"], &milk["done"]), (201, &json!("우유 사기"), &json!(false)));
    assert!(head.contains(&format!("location: /todos/{}", milk["id"].as_str().expect("id"))), "{head}");
    let (s, report) = call(p, "POST", "/todos", r#"{"title":"  보고서 쓰기  "}"#);
    assert_eq!((s, &report["title"]), (201, &json!("보고서 쓰기")));
    let bad = |body: &str, msg: &str| {
        let want = json!({ "error": { "code": "BAD_REQUEST", "message": msg } });
        assert_eq!(call(p, "POST", "/todos", body), (400, want), "{body}");
    };
    bad(r#"{"title":""}"#, "title must have 1 to 200 characters");
    bad("not json", "invalid JSON");
    bad(r#"{"name":"x"}"#, "$.title: missing field");
    bad(r#"{"title":5}"#, "$.title: expected a string, got a number");

    let id = milk["id"].as_str().expect("id").to_string();
    let one = format!("/todos/{id}");
    let (s, done) = call(p, "PATCH", &one, r#"{"done":true}"#);
    assert_eq!((s, &done["done"], &done["id"]), (200, &json!(true), &json!(id)));
    assert_eq!(call(p, "PATCH", &one, r#"{"done":"yes"}"#).0, 400);
    assert_eq!(call(p, "PATCH", "/todos/nope", r#"{"done":true}"#).0, 404);
    let (s, all) = call(p, "GET", "/todos", "");
    assert_eq!(s, 200);
    let titles: Vec<&Value> = all["items"].as_array().expect("items").iter().map(|t| &t["title"]).collect();
    assert_eq!(titles, [&json!("우유 사기"), &json!("보고서 쓰기")]);
    let (s, done_items) = call(p, "GET", "/todos?done=true", "");
    assert_eq!((s, done_items["items"].as_array().map(Vec::len)), (200, Some(1)));
    assert_eq!(call(p, "GET", "/todos?done=false", "").1["items"][0]["title"], json!("보고서 쓰기"));
    assert_eq!(call(p, "GET", "/todos?done=maybe", "").0, 400);
    let (s, head, body) = call_head(p, "DELETE", &one, "");
    assert_eq!((s, body), (204, Value::Null));
    assert!(!head.contains("content-type"), "{head}");
    assert_eq!(call(p, "DELETE", &one, "").0, 404);
    assert_eq!(call(p, "GET", "/nothing", "").0, 404);
    assert_eq!(call(p, "GET", "/todos?x=1", "").1["items"].as_array().map(Vec::len), Some(1));
    drop(server);

    // the rows are in the SQLite file
    let again = start(&exe, &db);
    let (s, all) = call(again.port, "GET", "/todos", "");
    assert_eq!(
        (s, all["items"][0]["title"].clone(), all["items"].as_array().map(Vec::len)),
        (200, json!("보고서 쓰기"), Some(1))
    );
    drop(again);
    let _ = std::fs::remove_dir_all(&dir);
}
