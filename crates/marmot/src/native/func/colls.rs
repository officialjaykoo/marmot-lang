//! `VecDeque`, `BinaryHeap` and `BTreeMap` in native code (`check/colls.rs`-style rules live in
//! `std.rs` and `check/statements.rs`; the runtime's `colls.rs` has the object). Every operation
//! is a runtime call: the object is one `Rc` around a Rust standard collection. Methods that
//! change it take the variable's reference (the runtime copies first when it is shared).

use super::*;
use crate::ir::CollKind;

impl FnGen<'_, '_, '_> {
    /// `d.get(i)`, `h.peek()`, `m.get(k)` … : the methods that only read.
    pub(crate) fn coll_method(&mut self, e: &Expr, recv: &Expr, name: &str, args: &[Expr]) -> R<(Value, NTy)> {
        let t = self.ty_of(e)?;
        let all: Vec<&Expr> = args.iter().collect();
        let mut with = vec![recv];
        with.extend(all);
        let r = match name {
            "clone" => self.rt_borrowed("marmot_coll_clone", &with)?,
            "get" => {
                let f = if matches!(self.res(&self.ty_of(recv)?), NTy::Coll(CollKind::Deque, ..)) {
                    "marmot_deque_get"
                } else {
                    "marmot_sorted_get"
                };
                self.rt_borrowed(f, &with)?
            }
            "front" | "back" => {
                let last = self.b.ins().iconst(I64, i64::from(name == "back"));
                self.rt_borrowed_with("marmot_deque_end", &with, &[last])?
            }
            "firstEntry" | "lastEntry" => {
                let last = self.b.ins().iconst(I64, i64::from(name == "lastEntry"));
                self.rt_borrowed_with("marmot_sorted_end", &with, &[last])?
            }
            "toVec" => self.rt_borrowed("marmot_deque_to_vec", &with)?,
            "peek" => self.rt_borrowed("marmot_heap_peek", &with)?,
            "has" => self.rt_borrowed("marmot_sorted_has", &with)?,
            "keys" => self.rt_borrowed("marmot_sorted_keys", &with)?,
            "values" => self.rt_borrowed("marmot_sorted_values", &with)?,
            "entries" => self.rt_borrowed("marmot_sorted_entries", &with)?,
            "range" => self.rt_borrowed("marmot_sorted_range", &with)?,
            _ => return Err(self.err(e.span, &format!("the collection method `.{name}`"))),
        };
        Ok((r, t))
    }

    /// `#coll.*`: constructors and the changes lowered from statements.
    pub(crate) fn coll_std_call(&mut self, e: &Expr, name: &str, args: &[Expr]) -> Option<R<(Value, NTy)>> {
        let op = name.strip_prefix("#coll.")?;
        Some(self.coll_std_inner(e, op, args))
    }

    fn coll_std_inner(&mut self, e: &Expr, op: &str, args: &[Expr]) -> R<(Value, NTy)> {
        let t = self.ty_of(e)?;
        let r = match (op, args) {
            ("newDeque" | "newHeap" | "newSorted", []) => {
                let NTy::Coll(kind, a, b) = self.res(&t) else {
                    return Err(self.err(e.span, "this collection"));
                };
                let (k, key, hv) = match kind {
                    CollKind::Deque => (0, 0, a.heap()),
                    CollKind::Heap => (1, 0, a.heap()),
                    _ => (2, key_kind(&a), b.heap()),
                };
                let vals = [
                    self.b.ins().iconst(I64, k),
                    self.b.ins().iconst(I64, key),
                    self.b.ins().iconst(I64, i64::from(hv)),
                ];
                self.rt("marmot_coll_new", &vals)
            }
            // what `for...of` goes over: an array made when the loop starts
            ("items", [d]) => self.rt_borrowed("marmot_deque_to_vec", &[d])?,
            ("entries", [m]) => self.rt_borrowed("marmot_sorted_entries", &[m])?,
            ("sortedItems", [h]) => self.rt_borrowed("marmot_heap_items", &[h])?,
            ("pushBack" | "pushFront", [d, x]) => {
                let mut vals = self.owned_args(&[d, x])?;
                vals.push(self.b.ins().iconst(I64, i64::from(op == "pushFront")));
                self.rt("marmot_deque_push", &vals)
            }
            ("popBack" | "popFront", [d]) => {
                let mut vals = self.owned_args(&[d])?;
                vals.push(self.b.ins().iconst(I64, i64::from(op == "popFront")));
                self.rt("marmot_deque_pop", &vals)
            }
            ("push", [h, key, item]) => {
                let vals = self.owned_args(&[h, key, item])?;
                self.rt("marmot_heap_push", &vals)
            }
            ("pop", [h]) => {
                let vals = self.owned_args(&[h])?;
                self.rt("marmot_heap_pop", &vals)
            }
            ("set", [m, k, v]) => {
                let vals = self.owned_args(&[m, k, v])?;
                self.rt("marmot_sorted_set", &vals)
            }
            ("delete", [m, k]) => {
                let mv = self.owned_args(&[m])?[0];
                let (kv, _, owned) = self.borrow(k)?;
                let r = self.rt("marmot_sorted_delete", &[mv, kv]);
                self.release(kv, owned);
                r
            }
            ("popFirst" | "popLast", [m]) => {
                let mut vals = self.owned_args(&[m])?;
                vals.push(self.b.ins().iconst(I64, i64::from(op == "popLast")));
                self.rt("marmot_sorted_pop", &vals)
            }
            _ => return Err(self.err(e.span, &format!("the standard function `#coll.{op}`"))),
        };
        Ok((r, t))
    }
}
