//! `marmot lsp` driven like an editor: JSON-RPC over standard input and output.

use std::io::{BufRead, BufReader, Read, Write};
use std::process::{ChildStdin, ChildStdout, Command, Stdio};

use serde_json::{json, Value};

struct Client {
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next: i64,
}

impl Client {
    fn send(&mut self, v: Value) {
        let body = v.to_string();
        write!(self.stdin, "Content-Length: {}\r\n\r\n{body}", body.len()).expect("send");
        self.stdin.flush().expect("flush");
    }

    fn read(&mut self) -> Value {
        let mut len = 0;
        loop {
            let mut line = String::new();
            self.stdout.read_line(&mut line).expect("header");
            let line = line.trim();
            if line.is_empty() {
                break;
            }
            if let Some(n) = line.strip_prefix("Content-Length: ") {
                len = n.parse().expect("length");
            }
        }
        let mut buf = vec![0; len];
        self.stdout.read_exact(&mut buf).expect("body");
        serde_json::from_slice(&buf).expect("json")
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.next += 1;
        let id = self.next;
        self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        loop {
            let m = self.read();
            if m.get("id") == Some(&json!(id)) {
                return m["result"].clone();
            }
        }
    }

    fn notify(&mut self, method: &str, params: Value) {
        self.send(json!({ "jsonrpc": "2.0", "method": method, "params": params }));
    }

    /// The next diagnostics published for `uri`.
    fn diagnostics(&mut self, uri: &str) -> Vec<Value> {
        loop {
            let m = self.read();
            if m["method"] == "textDocument/publishDiagnostics" && m["params"]["uri"] == uri {
                return m["params"]["diagnostics"].as_array().cloned().unwrap_or_default();
            }
        }
    }
}

fn file_uri(p: &std::path::Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    let s = if s.starts_with('/') { s } else { format!("/{s}") };
    format!("file://{}", s.replace(':', "%3A"))
}

const LIB: &str = "export class Counter {\n  constructor(readonly count: int) {}\n  inc(): Counter {\n    return new Counter(this.count + 1);\n  }\n}\n";

#[test]
fn language_server_checks_hovers_jumps_and_completes() {
    let dir = std::env::temp_dir().join(format!("marmot-lsp-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    std::fs::write(dir.join("lib.marmot.ts"), LIB).expect("lib");
    let main = dir.join("main.marmot.ts");
    let uri = file_uri(&main);
    let lib_uri = file_uri(&dir.join("lib.marmot.ts"));

    let mut child = Command::new(env!("CARGO_BIN_EXE_marmot"))
        .arg("lsp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("marmot lsp");
    let mut c = Client {
        stdin: child.stdin.take().expect("stdin"),
        stdout: BufReader::new(child.stdout.take().expect("stdout")),
        next: 0,
    };
    let init = c.request("initialize", json!({ "capabilities": {} }));
    assert_eq!(init["capabilities"]["hoverProvider"], true);
    c.notify("initialized", json!({}));

    // an error, with the TS habit and the fix
    let bad = "import { Counter } from \"./lib.marmot.ts\";\nexport function f(): int {\n  return \"a\";\n}\n";
    c.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": uri, "languageId": "marmot", "version": 1, "text": bad } }),
    );
    let d = c.diagnostics(&uri);
    assert_eq!(d.len(), 1, "{d:?}");
    assert_eq!(d[0]["code"], "MARMOT-E201");
    assert_eq!(d[0]["range"]["start"], json!({ "line": 2, "character": 9 }));

    // fixed: no diagnostics
    let good = "import { Counter } from \"./lib.marmot.ts\";\nexport function f(): int {\n  const c = new Counter(1).inc();\n  const n = c.count;\n  return n;\n}\n";
    c.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": uri, "version": 2 }, "contentChanges": [{ "text": good }] }),
    );
    assert_eq!(c.diagnostics(&uri), Vec::<Value>::new());

    // hover: the method call's signature; a variable's type
    let h = c.request(
        "textDocument/hover",
        json!({ "textDocument": { "uri": uri }, "position": { "line": 2, "character": 29 } }),
    );
    let text = h["contents"]["value"].as_str().unwrap_or_default().to_string();
    assert!(text.contains("function Counter.inc(this: Counter): Counter"), "{text}");
    // with its inferred effects
    assert!(text.contains("effects: (pure)"), "{text}");
    let h = c.request(
        "textDocument/hover",
        json!({ "textDocument": { "uri": uri }, "position": { "line": 4, "character": 10 } }),
    );
    assert!(h["contents"]["value"].as_str().unwrap_or_default().contains("int"), "{h}");

    // definition: `new Counter` → the class in lib.marmot.ts; `n` → its const
    let loc = c.request(
        "textDocument/definition",
        json!({ "textDocument": { "uri": uri }, "position": { "line": 2, "character": 16 } }),
    );
    let same = |u: &str| u.to_lowercase().replace("%3a", ":");
    assert_eq!(loc["uri"].as_str().map(same), Some(same(&lib_uri)), "{loc}");
    assert_eq!(loc["range"]["start"]["line"], 0);
    let loc = c.request(
        "textDocument/definition",
        json!({ "textDocument": { "uri": uri }, "position": { "line": 4, "character": 10 } }),
    );
    assert_eq!(loc["range"]["start"]["line"], 3, "{loc}");

    // completion: after `c.` (the text does not parse yet) fields and methods; after `str.`
    let typing = "import { Counter } from \"./lib.marmot.ts\";\nexport function f(): int {\n  const c = new Counter(1).inc();\n  const n = c.\n  return n;\n}\n";
    c.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": uri, "version": 3 }, "contentChanges": [{ "text": typing }] }),
    );
    let _ = c.diagnostics(&uri);
    let items = c.request(
        "textDocument/completion",
        json!({ "textDocument": { "uri": uri }, "position": { "line": 3, "character": 14 } }),
    );
    let labels: Vec<&str> = items.as_array().into_iter().flatten().filter_map(|i| i["label"].as_str()).collect();
    assert!(labels.contains(&"count") && labels.contains(&"inc"), "{labels:?}");
    let ns = "export function g(s: string): int {\n  return str.\n}\n";
    c.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": uri, "version": 4 }, "contentChanges": [{ "text": ns }] }),
    );
    let _ = c.diagnostics(&uri);
    let items = c.request(
        "textDocument/completion",
        json!({ "textDocument": { "uri": uri }, "position": { "line": 1, "character": 13 } }),
    );
    let labels: Vec<&str> = items.as_array().into_iter().flatten().filter_map(|i| i["label"].as_str()).collect();
    assert!(labels.contains(&"charCount"), "{labels:?}");

    // loops: one shown to end (hover on `while` says why), one only warned about
    let loops = "export function g(n: int): int {\n  let i = 0;\n  while (i < n) {\n    i++;\n  }\n  let x = n;\n  while (x !== 1) {\n    x = x - 2;\n  }\n  return i + x;\n}\n";
    c.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": uri, "version": 5 }, "contentChanges": [{ "text": loops }] }),
    );
    let d = c.diagnostics(&uri);
    assert_eq!(d.len(), 1, "{d:?}");
    assert_eq!(d[0]["code"], "MARMOT-E400");
    assert_eq!(d[0]["severity"], 2, "a warning: {d:?}");
    assert_eq!(d[0]["range"]["start"], json!({ "line": 6, "character": 2 }));
    let h = c.request(
        "textDocument/hover",
        json!({ "textDocument": { "uri": uri }, "position": { "line": 2, "character": 4 } }),
    );
    let text = h["contents"]["value"].as_str().unwrap_or_default().to_string();
    assert!(text.contains("ends: `n - i`"), "{h}");

    let _ = c.request("shutdown", Value::Null);
    c.notify("exit", Value::Null);
    let status = child.wait().expect("exit");
    assert!(status.success());
    let _ = std::fs::remove_dir_all(&dir);
}
