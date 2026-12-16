mod common;
use common::*;

fn main() {
    let phase = std::env::args().nth(1).unwrap_or_else(|| "all".into());
    let path = "iolines.out.jsonl";
    let mut h = String::new();
    if phase != "read" {
        let mut text = Vec::new();
        for r in make(100000) {
            text.extend_from_slice(&to_vec(&r));
            text.push(b'\n');
        }
        std::fs::write(path, &text).expect("write");
        h = head(std::str::from_utf8(&text).expect("utf8"));
    }
    let mut s = Sums::new();
    if phase != "write" {
        let text = std::fs::read_to_string(path).expect("read");
        for line in text.split('\n').filter(|l| !l.is_empty()) {
            let x: Rec = serde_json::from_str(line).expect("decode");
            s.add(&x);
        }
    }
    s.print(&h);
}
