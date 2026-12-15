//! MarmotLang native runtime: a static library linked into every `marmot build --target native`
//! program, a thin layer over the Rust standard library (and `serde_json` for parsing JSON).
//!
//! Every heap value is an `Rc` (`Rc::into_raw` pointer) whose first word is its tag: 0 record
//! (`Rc<[i64]>`: `[0 | n << 8, heap-field mask, shape, fields...]`, laid out by the compiler;
//! past 64 fields the mask word is 0 and the mask follows the fields, one word per 64 fields),
//! 1 string, 2 array, 3 Map, 4 decimal. String literals are immortal (one reference is never
//! released). Unless a function says it consumes an argument, it borrows its arguments and
//! returns a new reference; consuming functions update in place through `Rc::make_mut` when
//! they hold the only reference.
#![allow(dead_code, clippy::missing_safety_doc)]

use std::collections::HashMap;
use std::io::Write;
use std::mem::ManuallyDrop;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};

type V = i64;

/// mimalloc (MIT, `mimalloc` crate) is the allocator of every program: records, strings and
/// arrays are many small `Rc` blocks, which it serves from thread-local pages much faster than
/// the system allocator (the Windows heap above all). Each thread already has its own values,
/// which is the case mimalloc is built for. Not under `cargo test` / Miri, which cannot run C.
#[cfg(not(any(test, miri)))]
#[global_allocator]
static ALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;

const T_REC: i64 = 0;
const T_STR: i64 = 1;
const T_ARR: i64 = 2;
const T_MAP: i64 = 3;
const T_DEC: i64 = 4;
const REC_HEADER: usize = 3;
/// Tag bit of an immortal value (string literals): `dup` and `drop` leave it alone.
const IMMORTAL: i64 = 1 << 16;
/// `float` values that convert to `int` exactly: [-2^63, 2^63).
const INT_LIMIT: f64 = 9_223_372_036_854_775_808.0;
/// First word of a value freed in check mode (`MARMOT_RC_CHECK=1`); no live value has this tag.
const POISON: i64 = 0xad;
/// A value that is always freed: the heap fields of a freed record point here.
static POISONED: i64 = POISON;

static LIVE: AtomicI64 = AtomicI64::new(0);
static REUSED: AtomicI64 = AtomicI64::new(0);
thread_local! {
    /// Values made minus values freed on this thread (each thread has its own heap): a request
    /// or a worker message must leave it as it found it.
    static HERE_LIVE: std::cell::Cell<i64> = const { std::cell::Cell::new(0) };
}

fn live_add(n: i64) {
    LIVE.fetch_add(n, Ordering::Relaxed);
    HERE_LIVE.with(|c| c.set(c.get() + n));
}

fn here_live() -> i64 {
    HERE_LIVE.with(std::cell::Cell::get)
}

/// With `MARMOT_LEAK_CHECK`, reports on stderr when the values made while doing `what` (a request,
/// a worker message) on this thread were not all freed (`before` from `here_live`).
fn leak_check(before: i64, what: &str) {
    let left = here_live() - before;
    if left != 0 && std::env::var_os("MARMOT_LEAK_CHECK").is_some() {
        eprintln!("marmot: {what} left {left} values alive");
    }
}

/// `MARMOT_RC_CHECK=1`: freed values keep their memory, poisoned, and any later use stops.
static RC_CHECK: AtomicBool = AtomicBool::new(false);

#[cfg(not(test))]
extern "C" {
    fn marmot_main(argc: i64, argv: i64) -> i64;
}

#[repr(C)]
struct StrObj {
    tag: i64,
    s: String,
    /// Index cache for UTF-16 positions: `None` inside means the text is ASCII (positions are
    /// byte offsets); `Some(units)` holds its UTF-16 units. Filled on first use, cleared when
    /// the builder appends.
    view: std::cell::OnceCell<Option<Box<[u16]>>>,
}

#[repr(C)]
struct ArrObj {
    tag: i64,
    /// 1 when elements are heap values.
    heap: i64,
    v: Vec<V>,
}

#[repr(C)]
struct MapObj {
    tag: i64,
    /// 1 when keys are strings, 2 when they are doubles (stored as their bits after `num_key`),
    /// else raw ints.
    skeys: i64,
    /// 1 when values are heap values.
    heap: i64,
    keys: Vec<V>,
    vals: Vec<V>,
    ints: HashMap<i64, usize>,
    strs: HashMap<String, usize>,
}

#[repr(C)]
struct DecObj {
    tag: i64,
    units: i128,
    scale: i64,
}

// Copies made by `Rc::make_mut` own new references to their elements; every object freed
// leaves the live count.
impl Clone for StrObj {
    fn clone(&self) -> Self {
        live_add(1);
        StrObj { tag: T_STR, s: self.s.clone(), view: Default::default() }
    }
}

impl Clone for ArrObj {
    fn clone(&self) -> Self {
        live_add(1);
        let v = self.v.iter().map(|x| dup_if(self.heap == 1, *x)).collect();
        ArrObj { tag: T_ARR, heap: self.heap, v }
    }
}

impl Clone for MapObj {
    fn clone(&self) -> Self {
        live_add(1);
        MapObj {
            tag: T_MAP,
            skeys: self.skeys,
            heap: self.heap,
            keys: self.keys.iter().map(|k| dup_if(self.skeys == 1, *k)).collect(),
            vals: self.vals.iter().map(|v| dup_if(self.heap == 1, *v)).collect(),
            ints: self.ints.clone(),
            strs: self.strs.clone(),
        }
    }
}

impl Drop for StrObj {
    fn drop(&mut self) {
        live_add(-1);
    }
}

impl Drop for DecObj {
    fn drop(&mut self) {
        live_add(-1);
    }
}

impl Drop for ArrObj {
    fn drop(&mut self) {
        live_add(-1);
        if self.heap == 1 {
            self.v.iter().for_each(|x| marmot_drop(*x));
        }
    }
}

impl Drop for MapObj {
    fn drop(&mut self) {
        live_add(-1);
        if self.skeys == 1 {
            self.keys.iter().for_each(|x| marmot_drop(*x));
        }
        if self.heap == 1 {
            self.vals.iter().for_each(|x| marmot_drop(*x));
        }
    }
}

mod capabilities;
mod collections;
mod db;
mod decimal;
mod entry;
mod http;
mod json;
mod memory;
mod number;
mod records;
mod regex;
#[cfg(test)]
mod rt_tests;
mod stringify;
mod strings;
mod workers;

use collections::*;
use db::*;
use decimal::*;
use entry::*;
use http::*;
use json::*;
use memory::*;
use number::*;
use records::*;
use strings::*;
use workers::*;
