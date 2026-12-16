mod common;
use common::*;

fn main() {
    let phase = std::env::args().nth(1).unwrap_or_else(|| "all".into());
    let path = "iofile.out.json";
    let mut h = String::new();
    if phase != "read" {
        let text = to_vec(&make(100000));
        std::fs::write(path, &text).expect("write");
        h = head(std::str::from_utf8(&text).expect("utf8"));
    }
    let mut s = Sums::new();
    if phase != "write" {
        let data = std::fs::read(path).expect("read");
        let d: Vec<Rec> = serde_json::from_slice(&data).expect("decode");
        d.iter().for_each(|x| s.add(x));
    }
    s.print(&h);
}
