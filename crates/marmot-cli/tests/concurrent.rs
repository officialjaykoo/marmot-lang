//! `tests/http/concurrent`: the HTTP server handles several requests at once, and each
//! request's database work is one transaction (no lost updates, a crash rolls back).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// (status, body)
fn call(port: u16, method: &str, path: &str) -> (u16, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    let req = format!("{method} {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Length: 0\r\n\r\n");
    s.write_all(req.as_bytes()).expect("send");
    let mut raw = String::new();
    s.read_to_string(&mut raw).expect("read");
    let (head, body) = raw.split_once("\r\n\r\n").expect("response");
    (head.split(' ').nth(1).and_then(|c| c.parse().ok()).expect("status"), body.to_string())
}

/// The number of threads of process `pid` (Windows, through PowerShell).
#[cfg(windows)]
fn threads(pid: u32) -> usize {
    let out = Command::new("powershell")
        .args(["-NoProfile", "-Command", &format!("(Get-Process -Id {pid}).Threads.Count")])
        .output()
        .expect("powershell");
    String::from_utf8_lossy(&out.stdout).trim().parse().expect("thread count")
}

#[test]
fn requests_run_at_once_and_db_work_is_one_transaction_each() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = std::env::temp_dir().join(format!("marmot-concurrent-{}", std::process::id()));
    let out = Command::new(env!("CARGO_BIN_EXE_marmot"))
        .arg("build")
        .arg(root.join("tests/http/concurrent/main.marmot.ts"))
        .arg("--out")
        .arg(&dir)
        .output()
        .expect("marmot build");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let exe = dir.join(if cfg!(windows) { "main.exe" } else { "main" });
    // each request must free what it made, and use no value after freeing it
    let log = dir.join("stderr.log");
    let mut child = Command::new(&exe)
        .args(["--port", "0", "--threads", "4"])
        .env("MARMOT_LEAK_CHECK", "1")
        .env("MARMOT_RC_CHECK", "1")
        .stdout(Stdio::piped())
        .stderr(std::fs::File::create(&log).expect("log file"))
        .spawn()
        .expect("server starts");
    let mut line = String::new();
    BufReader::new(child.stdout.take().expect("stdout")).read_line(&mut line).expect("first line");
    let server = Server(child);
    let port: u16 = line.trim().rsplit(':').next().and_then(|p| p.parse().ok()).expect("port");

    // a slow request does not hold up a fast one
    let slow = std::thread::spawn(move || {
        let t = Instant::now();
        let r = call(port, "GET", "/slow");
        (r, t.elapsed())
    });
    std::thread::sleep(Duration::from_millis(100));
    let t = Instant::now();
    assert_eq!(call(port, "GET", "/fast"), (200, "fast".to_string()));
    let fast = t.elapsed();
    let ((status, _), slow_time) = slow.join().expect("slow request");
    assert_eq!(status, 200);
    assert!(fast * 4 < slow_time, "fast {fast:?} waited for slow {slow_time:?}");

    // concurrent read-then-write increments: none lost
    let clients: Vec<_> = (0..8)
        .map(|_| std::thread::spawn(move || (0..5).map(|_| call(port, "POST", "/inc").0).collect::<Vec<u16>>()))
        .collect();
    for c in clients {
        assert!(c.join().expect("client").iter().all(|s| *s == 200));
    }
    assert_eq!(call(port, "GET", "/count"), (200, "40".to_string()));

    // a crashed request changes nothing
    assert_eq!(call(port, "POST", "/boom").0, 500);
    assert_eq!(call(port, "GET", "/count"), (200, "40".to_string()));

    // crashes do not pile up threads: a crashed request's thread ends (Windows)
    #[cfg(windows)]
    {
        let before = threads(server.0.id());
        for _ in 0..60 {
            assert_eq!(call(port, "POST", "/boom").0, 500);
        }
        assert_eq!(call(port, "GET", "/count"), (200, "40".to_string()));
        let after = threads(server.0.id());
        assert!(after < before + 10, "threads {before} → {after} after 60 crashes");
    }
    drop(server);
    let err = std::fs::read_to_string(&log).expect("stderr");
    assert!(!err.contains("values alive") && !err.contains("memory error"), "{err}");
    assert!(err.contains("POST /boom crashed"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}
