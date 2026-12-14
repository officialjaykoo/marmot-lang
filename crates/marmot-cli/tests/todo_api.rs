//! `apps/todo-api`: builds the HTTP server, starts it on a free port (`--port 0`) with a fresh
//! SQLite file, and walks through the REST scenario with plain HTTP/1.1 requests. A second start
//! on the same file checks that the data was stored. Servers run with `MARMOT_LEAK_CHECK=1` (each
//! request must free every value it made) and `MARMOT_RC_CHECK=1` (no value used after it is freed).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use serde_json::{json, Value};

struct Server {
    child: Child,
    port: u16,
    /// Where the server's stderr goes.
    log: PathBuf,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let err = std::fs::read_to_string(&self.log).unwrap_or_default();
        if !std::thread::panicking() {
            assert!(!err.contains("values alive") && !err.contains("memory error"), "{err}");
        }
    }
}

fn start(exe: &Path, db: &Path) -> Server {
    let log = db.with_extension(format!("{}.log", std::process::id()));
    let mut child = Command::new(exe)
        .args(["--port", "0", "--db"])
        .arg(db)
        .env("MARMOT_LEAK_CHECK", "1")
        .env("MARMOT_RC_CHECK", "1")
        .stdout(Stdio::piped())
        .stderr(std::fs::File::create(&log).expect("log file"))
        .spawn()
        .expect("server starts");
    let mut line = String::new();
    BufReader::new(child.stdout.take().expect("stdout")).read_line(&mut line).expect("first line");
    let port = line
        .trim()
        .rsplit(':')
        .next()
        .and_then(|p| p.parse().ok())
        .unwrap_or_else(|| panic!("listening line: {line:?}"));
    Server { child, port, log }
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
    let dir = std::env::temp_dir().join(format!("marmot-todo-{}", std::process::id()));
    let out = Command::new(env!("CARGO_BIN_EXE_marmot"))
        .arg("build")
        .arg(root.join("apps/todo-api/main.marmot.ts"))
        .arg("--out")
        .arg(&dir)
        .output()
        .expect("marmot build");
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

/// A crash in one request (division by zero) gets 500 and is logged; the server goes on with
/// the same in-memory database. Also: request headers come in lower case, and a response
/// header with a line break is refused (500) rather than sent.
#[test]
fn server_survives_a_crash() {
    let dir = std::env::temp_dir().join(format!("marmot-crash-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("crash.marmot.ts");
    std::fs::write(
        &src,
        r#"type Hit = { id: string; n: int };
const hits: Table<Hit> = table("hits");

export function handle(req: HttpRequest, db: Db): HttpResponse {
  if (req.path === "/add") {
    const saved = db.insert(hits, { id: `${db.all(hits).length}`, n: 1 });
    return http.json(200, json.encode({ ok: saved.kind === "ok" }));
  }
  if (req.path === "/count") {
    return http.json(200, json.encode({ count: db.all(hits).length }));
  }
  if (req.path === "/crash") {
    return http.json(200, json.encode({ x: intDiv(10, req.query.size) }));
  }
  if (req.path === "/agent") {
    return http.text(200, unwrapOr(req.headers.get("x-agent"), "none"));
  }
  const res = http.empty(204);
  return { ...res, headers: map.set(res.headers, "x-bad", "a\r\nset-cookie: x=1") };
}
"#,
    )
    .expect("write program");
    let out = Command::new(env!("CARGO_BIN_EXE_marmot"))
        .arg("build")
        .arg(&src)
        .arg("--out")
        .arg(&dir)
        .output()
        .expect("marmot build");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let exe = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
    let log = dir.join("stderr.log");
    let mut child = Command::new(&exe)
        .args(["--port", "0"])
        .env("MARMOT_LEAK_CHECK", "1")
        .env("MARMOT_RC_CHECK", "1")
        .stdout(Stdio::piped())
        .stderr(std::fs::File::create(&log).expect("log file"))
        .spawn()
        .expect("server starts");
    let mut line = String::new();
    BufReader::new(child.stdout.take().expect("stdout")).read_line(&mut line).expect("first line");
    let port: u16 = line.trim().rsplit(':').next().and_then(|p| p.parse().ok()).expect("port");
    let server = Server { child, port, log: log.clone() };

    assert_eq!(call(port, "GET", "/add", ""), (200, json!({ "ok": true })));
    let internal = json!({ "error": "internal error" });
    assert_eq!(call(port, "GET", "/crash", ""), (500, internal.clone()));
    assert_eq!(call(port, "GET", "/crash?a=1", ""), (200, json!({ "x": 10 })));
    assert_eq!(call(port, "GET", "/crash", ""), (500, internal.clone()));
    assert_eq!(call(port, "GET", "/add", ""), (200, json!({ "ok": true })));
    assert_eq!(call(port, "GET", "/count", ""), (200, json!({ "count": 2 })));
    assert_eq!(call(port, "GET", "/bad", ""), (500, internal));

    let mut s = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    s.write_all(b"GET /agent HTTP/1.1\r\nHost: x\r\nX-Agent: probe\r\nConnection: close\r\n\r\n").expect("send");
    let mut raw = String::new();
    s.read_to_string(&mut raw).expect("read");
    assert!(raw.ends_with("\r\n\r\nprobe"), "{raw}");
    assert!(raw.to_ascii_lowercase().contains("content-type: text/plain; charset=utf-8"), "{raw}");

    drop(server);
    let err = std::fs::read_to_string(&log).expect("stderr text");
    assert_eq!(err.matches("GET /crash crashed: division by zero in intDiv").count(), 2, "{err}");
    assert!(err.contains("bad header \"x-bad\""), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}
