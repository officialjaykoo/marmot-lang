//! Workers (`check/workers.rs`): a worker is its number in the runtime's list; a worker's `self`
//! is 0 (the runtime knows which worker the thread runs). Every call goes to the runtime
//! (`marmot-rt/src/workers.rs`, `transfer.rs`).

use super::*;

impl FnGen<'_, '_, '_> {
    /// `#worker.*`; `None` for any other name.
    pub(crate) fn worker_std_call(&mut self, e: &Expr, name: &str, args: &[Expr]) -> Option<R<(Value, NTy)>> {
        if !name.starts_with("#worker.") {
            return None;
        }
        Some(self.worker_std_inner(e, name, args))
    }

    fn heap_of(&self, t: &Ty, span: Span) -> R<i64> {
        let n = self.ty(&subst_ty(t, &self.subst)).ok_or_else(|| self.err(span, "this worker message type"))?;
        Ok(i64::from(n.heap()))
    }

    fn worker_std_inner(&mut self, e: &Expr, name: &str, args: &[Expr]) -> R<(Value, NTy)> {
        match (name, args) {
            ("#worker.new", [Expr { kind: ExprKind::Var(q), .. }, ..]) => {
                let Some(&(_, f)) = self.g.fns.get(q.as_str()) else {
                    return Err(self.err(e.span, "this worker's onmessage"));
                };
                let nparams = f.params.len();
                let Ty::Worker(input, _) = subst_ty(&e.ty, &self.subst) else {
                    return Err(self.err(e.span, "this worker type"));
                };
                let handler = self.g.instance(q, &[], self.m, e.span)?;
                let wrapper = self.g.worker_wrapper(handler, nparams)?;
                let r = self.fref(wrapper);
                let addr = self.b.ins().func_addr(I64, r);
                let h = self.heap_of(&input, e.span)?;
                let in_heap = self.b.ins().iconst(I64, h);
                Ok((self.rt("marmot_worker_start", &[addr, in_heap]), NTy::Int))
            }
            ("#worker.post", [target, msg, transfer @ ..]) => {
                let scope = matches!(subst_ty(&target.ty, &self.subst), Ty::WorkerScope(_));
                let h = self.heap_of(&msg.ty, e.span)?;
                let heap = self.b.ins().iconst(I64, h);
                let (wv, _, _) = self.borrow(target)?;
                // the message's reference goes to the runtime (moved when it is the last one)
                let (mv, _) = self.expr(msg)?;
                for t in transfer {
                    let owns = matches!(&t.kind, ExprKind::Var(x) if self.held.contains(x));
                    let (tv, _, _) = self.borrow(t)?;
                    let owns = self.b.ins().iconst(I64, i64::from(owns));
                    self.rt("marmot_transfer_mark", &[tv, owns]);
                }
                let r = if scope {
                    self.rt("marmot_worker_reply", &[mv, heap])
                } else {
                    self.rt("marmot_worker_post", &[wv, mv, heap])
                };
                Ok((r, self.ty_of(e)?))
            }
            ("#worker.receive", [w]) => {
                let Ty::Worker(_, out) = subst_ty(&w.ty, &self.subst) else {
                    return Err(self.err(e.span, "this worker type"));
                };
                let h = self.heap_of(&out, e.span)?;
                let heap = self.b.ins().iconst(I64, h);
                let (wv, _, _) = self.borrow(w)?;
                Ok((self.rt("marmot_worker_receive", &[wv, heap]), self.ty_of(e)?))
            }
            ("#worker.terminate", [w]) => {
                let (wv, _, _) = self.borrow(w)?;
                Ok((self.rt("marmot_worker_terminate", &[wv]), self.ty_of(e)?))
            }
            ("#worker.close", [s]) => {
                self.borrow(s)?;
                Ok((self.rt("marmot_worker_close", &[]), self.ty_of(e)?))
            }
            ("#worker.detach", [t]) => {
                let (tv, t) = self.expr(t)?;
                Ok((self.rt("marmot_ta_detach", &[tv]), t))
            }
            _ => Err(self.err(e.span, &format!("the standard function `{name}`"))),
        }
    }
}
