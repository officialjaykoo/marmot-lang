//! The frame table: what the runtime reads to turn a return address into
//! `function (module:line:col)` for a run-time stack trace (`marmot-rt` `frames.rs`).
//!
//! Nothing runs on a normal call: when something fails the runtime scans the stack for return
//! addresses into these functions. Every instruction carries the byte offset of the expression it came from (`set_srcloc`);
//! Cranelift hands back, per function, which code offsets belong to which position.
//!
//! Layout of the data object (little-endian 64-bit words unless said): `[n]`, then `n` records
//! `[function address, code size, name offset, name length, file offset, file length,
//! positions offset, number of positions]`, then the positions (three `u32` each: code offset,
//! line, column; sorted by code offset), then the bytes of the names. Offsets are from the
//! start of the table.

use std::collections::BTreeMap;

use cranelift_codegen::Context;
use cranelift_module::{DataDescription, DataId, FuncId, Linkage, Module as _};

use super::Gen;
use crate::diag::LineIndex;

pub(crate) struct Frame {
    id: FuncId,
    name: String,
    module: usize,
    size: u32,
    /// (code offset, byte offset in the file) in code order.
    pos: Vec<(u32, u32)>,
}

impl Gen<'_> {
    /// Remembers a compiled function (right after `define_function`, before the context is reused).
    pub(crate) fn note_frame(&mut self, id: FuncId, module: usize, q: &str, ctx: &Context) {
        // the built-in `Error` constructor and the tensor prelude are not frames a program wrote
        let file = &self.prog.files[module].id;
        if file == crate::errors::STD_ID || file.starts_with("std/") {
            return;
        }
        let Some(code) = ctx.compiled_code() else { return };
        let name = q.rsplit_once(crate::ir::QUAL).map_or(q, |(_, n)| n).to_string();
        let mut pos: Vec<(u32, u32)> = Vec::new();
        for s in code.buffer.get_srclocs_sorted() {
            if s.loc.is_rel() || s.loc.as_abs().is_default() {
                continue;
            }
            let at = s.loc.as_abs().bits();
            if pos.last().is_none_or(|l| l.1 != at) {
                pos.push((s.start, at));
            }
        }
        self.frames.push(Frame { id, name, module, size: code.buffer.total_size(), pos });
    }

    /// Defines the table and finishes the object file.
    pub(crate) fn finish_object(mut self) -> Result<Vec<u8>, String> {
        self.define_frame_table()?;
        self.module.finish().emit().map_err(|e| e.to_string())
    }

    fn define_frame_table(&mut self) -> Result<(), String> {
        let frames = std::mem::take(&mut self.frames);
        let word = |out: &mut Vec<u8>, w: u64| out.extend_from_slice(&w.to_le_bytes());
        let head = 8 + frames.len() * 64;
        let mut out = vec![0u8; 0];
        word(&mut out, frames.len() as u64);
        out.resize(head, 0);
        // positions first (4-byte aligned after the words), then the names
        let mut pos_at = Vec::new();
        let mut indexes: BTreeMap<usize, LineIndex> = BTreeMap::new();
        for f in &frames {
            pos_at.push(out.len() as u64);
            let ix = indexes.entry(f.module).or_insert_with(|| LineIndex::new(&self.prog.files[f.module].src));
            for (off, loc) in &f.pos {
                let (line, col) = ix.pos(*loc);
                for w in [*off, line as u32, col as u32] {
                    out.extend_from_slice(&w.to_le_bytes());
                }
            }
        }
        let mut names: BTreeMap<String, (u64, u64)> = BTreeMap::new();
        let mut intern = |out: &mut Vec<u8>, s: &str| {
            *names.entry(s.to_string()).or_insert_with(|| {
                let at = out.len() as u64;
                out.extend_from_slice(s.as_bytes());
                (at, s.len() as u64)
            })
        };
        let mut recs = Vec::new();
        for (f, pa) in frames.iter().zip(&pos_at) {
            let name = intern(&mut out, &f.name);
            let file = intern(&mut out, &self.prog.files[f.module].id);
            recs.push((name, file, *pa, f.pos.len() as u64));
        }
        let mut d = DataDescription::new();
        for (i, (f, (name, file, pa, np))) in frames.iter().zip(&recs).enumerate() {
            let at = 8 + i * 64;
            let words = [0, u64::from(f.size), name.0, name.1, file.0, file.1, *pa, *np];
            for (k, w) in words.iter().enumerate() {
                out[at + k * 8..at + k * 8 + 8].copy_from_slice(&w.to_le_bytes());
            }
            let fr = self.module.declare_func_in_data(f.id, &mut d);
            d.write_function_addr(at as u32, fr);
        }
        d.define(out.into_boxed_slice());
        d.set_align(8);
        self.module.define_data(self.frame_table, &d).map_err(|e| e.to_string())
    }

    pub(crate) fn declare_frame_table(module: &mut cranelift_object::ObjectModule) -> DataId {
        module.declare_data("marmot_frame_table", Linkage::Local, false, false).expect("data declaration")
    }
}
