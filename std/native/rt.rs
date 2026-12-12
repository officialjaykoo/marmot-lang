//! MarmotLang native runtime, linked into every `mmx build --target native` program.
//! Records are blocks `[rc, field count, record-field mask, fields...]` of 64-bit words.
//! Messages and exit codes follow the TS runtime (`std/ts/rt.ts`), the reference.

use std::alloc::{alloc, dealloc, handle_alloc_error, Layout};
use std::io::Write;
use std::sync::atomic::{AtomicI64, Ordering};

const HEADER: usize = 3;
static LIVE: AtomicI64 = AtomicI64::new(0);

extern "C" {
    fn mmx_main();
}

fn layout(fields: i64) -> Layout {
    match Layout::from_size_align((HEADER + fields as usize) * 8, 8) {
        Ok(l) => l,
        Err(_) => mmx_panic(4),
    }
}

#[no_mangle]
pub extern "C" fn mmx_alloc(fields: i64, mask: i64) -> *mut i64 {
    let l = layout(fields);
    // SAFETY: `l` has a non-zero size (the header).
    let p = unsafe { alloc(l) } as *mut i64;
    if p.is_null() {
        handle_alloc_error(l);
    }
    // SAFETY: `p` points to at least HEADER words.
    unsafe {
        *p = 1;
        *p.add(1) = fields;
        *p.add(2) = mask;
    }
    LIVE.fetch_add(1, Ordering::Relaxed);
    p
}

#[no_mangle]
pub extern "C" fn mmx_dup(p: *mut i64) {
    // SAFETY: compiled code only passes live blocks from `mmx_alloc`.
    unsafe { *p += 1 }
}

#[no_mangle]
pub extern "C" fn mmx_drop(p: *mut i64) {
    // SAFETY: compiled code only passes live blocks from `mmx_alloc`, each reference once.
    unsafe {
        *p -= 1;
        if *p != 0 {
            return;
        }
        let fields = *p.add(1);
        let mask = *p.add(2);
        for i in 0..fields as usize {
            if (mask >> i) & 1 == 1 {
                mmx_drop(*p.add(HEADER + i) as *mut i64);
            }
        }
        dealloc(p as *mut u8, layout(fields));
    }
    LIVE.fetch_sub(1, Ordering::Relaxed);
}

#[no_mangle]
pub extern "C" fn mmx_panic(code: i64) -> ! {
    let msg = match code {
        1 => "int overflow (beyond ±(2^53-1))",
        2 => "division by zero in intDiv",
        3 => "remainder by zero (%)",
        _ => "out of memory",
    };
    let _ = std::io::stdout().flush();
    eprintln!("mmx: {msg}");
    std::process::exit(101);
}

#[no_mangle]
pub extern "C" fn mmx_print_int(v: i64) {
    println!("{v}");
}

#[no_mangle]
pub extern "C" fn mmx_print_bool(v: i64) {
    println!("{}", v != 0);
}

fn main() {
    // SAFETY: `mmx_main` is the compiled program's entry, defined in the linked object.
    unsafe { mmx_main() };
    let _ = std::io::stdout().flush();
    if std::env::var_os("MMX_LEAK_CHECK").is_some() {
        eprintln!("mmx: live records: {}", LIVE.load(Ordering::Relaxed));
    }
}
