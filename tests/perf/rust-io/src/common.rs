#![allow(dead_code)]
use serde::{Deserialize, Serialize};
use std::io::Write;

#[derive(Serialize, Deserialize)]
pub struct Meta {
    pub rank: f64,
    pub ratio: f64,
}

#[derive(Serialize, Deserialize)]
pub struct Rec {
    pub active: bool,
    pub id: f64,
    pub meta: Meta,
    pub name: String,
    pub score: f64,
    pub tags: Vec<String>,
}

pub fn make(n: usize) -> Vec<Rec> {
    let mut out = Vec::with_capacity(n);
    let mut seed: i64 = 7;
    for i in 0..n {
        seed = (seed * 48271) % 2147483647;
        let q = seed % 100000;
        let name = if i % 97 == 0 { format!("user \"{i}\" é") } else { format!("user-{i}-{q}") };
        out.push(Rec {
            active: q % 3 == 0,
            id: i as f64,
            meta: Meta { rank: (q % 1000) as f64, ratio: (q % 977) as f64 / 1000.0 },
            name,
            score: q as f64 / 100.0,
            tags: vec![format!("t{}", q % 10), format!("g{}", q % 7)],
        });
    }
    out
}

/// serde_json's formatter with numbers written as JS writes them (`3`, not `3.0`).
pub struct Js;

impl serde_json::ser::Formatter for Js {
    fn write_f64<W: ?Sized + Write>(&mut self, w: &mut W, x: f64) -> std::io::Result<()> {
        if x == 0.0 {
            w.write_all(b"0")
        } else {
            w.write_all(ryu_js::Buffer::new().format_finite(x).as_bytes())
        }
    }
}

pub fn to_vec<T: Serialize>(v: &T) -> Vec<u8> {
    let mut out = Vec::new();
    let mut s = serde_json::Serializer::with_formatter(&mut out, Js);
    v.serialize(&mut s).expect("serialize");
    out
}

pub fn utf16(s: &str) -> usize {
    s.encode_utf16().count()
}

pub fn head(text: &str) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    format!("{} {}", units.len(), String::from_utf16_lossy(&units[..100]))
}

pub struct Sums {
    pub sum: f64,
    pub names: usize,
    pub active: usize,
    pub count: usize,
}

impl Sums {
    pub fn new() -> Sums {
        Sums { sum: 0.0, names: 0, active: 0, count: 0 }
    }
    pub fn add(&mut self, x: &Rec) {
        self.sum += (x.score * 100.0).round() + x.meta.rank + x.tags.len() as f64;
        self.names += utf16(&x.name);
        self.active += usize::from(x.active);
        self.count += 1;
    }
    pub fn print(&self, head: &str) {
        println!("{head}\ncount {} sum {} names {} active {}", self.count, self.sum as i64, self.names, self.active);
    }
}
