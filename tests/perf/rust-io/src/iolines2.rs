mod common;
use common::*;
use std::io::{BufRead, Write};

fn main() {
    let phase = std::env::args().nth(1).unwrap_or_else(|| "all".into());
    let path = "iolines2.out.jsonl";
    let mut h = String::new();
    if phase != "read" {
        let mut w = std::io::BufWriter::with_capacity(1 << 20, std::fs::File::create(path).expect("create"));
        let mut total = 0;
        for r in make(100000) {
            let line = to_vec(&r);
            w.write_all(&line).expect("write");
            w.write_all(b"\n").expect("write");
            total += line.len() + 1;
        }
        w.flush().expect("flush");
        h = format!("{total} {total}");
    }
    let mut s = Sums::new();
    if phase != "write" {
        let r = std::io::BufReader::with_capacity(1 << 20, std::fs::File::open(path).expect("open"));
        for line in r.lines() {
            let line = line.expect("line");
            if line.is_empty() {
                continue;
            }
            let x: Rec = serde_json::from_str(&line).expect("decode");
            s.add(&x);
        }
    }
    s.print(&h);
}
