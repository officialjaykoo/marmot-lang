//! Workers: TS's dedicated `Worker` without shared memory or an event loop.
//!
//! - `new Worker(new URL("./w.marmot.ts", import.meta.url), { type: "module" }, …capabilities)`
//!   (lowered to `#worker.new`, its first argument the module's `onmessage`): the module exports
//!   `function onmessage(e: MessageEvent<In>, self: DedicatedWorkerGlobalScope<Out>, …capabilities): void`
//!   (`self` may be left out when the worker sends nothing). Its type is `Worker<In, Out>`.
//! - `w.postMessage(msg)` / `self.postMessage(msg)` (`#worker.post`): a copy of `msg` goes to
//!   the other side (TS's structured clone; a value the sender holds alone moves instead, which
//!   nobody can tell apart). `postMessage(msg, [t.buffer, …])` as a statement transfers typed
//!   arrays: their elements move and `t` is left detached (length 0), as in TS; it is lowered
//!   to the post and a rebinding of each `t` marked as a change of a local variable, so the
//!   value rules (E217) see it like `t.fill(0)`.
//! - `w.receive()` (`#worker.receive`, not in TS: a parent has no event loop to run `onmessage`)
//!   is the worker's next event, `MessageEvent<Out> | ErrorEvent | undefined`: it waits while a
//!   posted message is being handled and is `undefined` once all are handled and read, so it
//!   never waits forever. A worker's error (an uncaught exception or a crash) arrives as an
//!   `ErrorEvent` in its place among the events, and the worker ends (Deno and Node end it too).
//! - `w.terminate()`, `self.close()`.
//!
//! Messages are clonable data: what `json.decode` reads, plus typed arrays, `Set`s and Maps with
//! number keys (structured clone copies them); no functions, capabilities, workers or classes.

use super::*;

impl Checker {
    pub(crate) fn worker_std(&mut self, e: &mut Expr) -> Ty {
        let span = e.span;
        let ExprKind::StdCall { name, args, .. } = &mut e.kind else { return Ty::Unknown };
        let name = name.clone();
        match name.as_str() {
            "#worker.new" => self.worker_new(args, span),
            "#worker.post" => {
                let target = match args.first_mut() {
                    Some(t) => self.infer(t, None),
                    None => return Ty::Unknown,
                };
                let want = match self.resolve(&target) {
                    Ty::Worker(a, _) => *a,
                    Ty::WorkerScope(o) => *o,
                    Ty::Unknown => Ty::Unknown,
                    other => {
                        self.err(Diagnostic::new(
                            "MARMOT-E201",
                            span,
                            format!("postMessage needs a Worker or the worker's self (got {})", other.show()),
                        ));
                        Ty::Unknown
                    }
                };
                if let Some(m) = args.get_mut(1) {
                    if want == Ty::Never {
                        self.infer(m, None);
                        self.err(
                            Diagnostic::new("MARMOT-E201", span, "this worker sends nothing to its parent")
                                .hint("Give onmessage a second parameter self: DedicatedWorkerGlobalScope<Out> for the type it sends."),
                        );
                    } else {
                        self.expect(m, &want);
                    }
                }
                let mut seen: Vec<String> = Vec::new();
                for t in args.iter_mut().skip(2) {
                    let tt = self.infer(t, None);
                    let ExprKind::Var(v) = &t.kind else { continue };
                    if !matches!(self.resolve(&tt), Ty::Typed(_) | Ty::Unknown) {
                        self.err(transfer_shape(Diagnostic::new(
                            "MARMOT-E201",
                            t.span,
                            format!("`{v}.buffer` is not the buffer of a typed array (got {})", tt.show()),
                        )));
                    }
                    if seen.contains(v) {
                        self.err(
                            Diagnostic::new("MARMOT-E205", t.span, format!("`{v}.buffer` is listed twice"))
                                .ts("A transfer list with the same ArrayBuffer twice throws a DataCloneError.")
                                .fix(format!("[{v}.buffer]")),
                        );
                    }
                    seen.push(v.clone());
                }
                Ty::void()
            }
            "#worker.receive" => {
                let t = args.first_mut().map(|w| self.infer(w, None)).unwrap_or(Ty::Unknown);
                match self.resolve(&t) {
                    Ty::Worker(_, out) => Ty::opt(crate::ir::worker_events(&out)),
                    _ => Ty::Unknown,
                }
            }
            "#worker.terminate" | "#worker.close" => {
                if let Some(w) = args.first_mut() {
                    self.infer(w, None);
                }
                Ty::void()
            }
            "#worker.detach" => args.first_mut().map(|t| self.infer(t, None)).unwrap_or(Ty::Unknown),
            other => {
                self.err(Diagnostic::new("MARMOT-E205", span, format!("unknown standard function `{other}`")));
                Ty::Unknown
            }
        }
    }

    /// `w.postMessage(…)`, `w.receive()`, `w.terminate()`, `self.postMessage(…)`, `self.close()`:
    /// become `#worker.*` calls; anything else on a worker is an error that names what exists.
    pub(crate) fn worker_method(&mut self, e: &mut Expr, r: &Ty, recv: Expr, name: &str, mut args: Vec<Expr>) -> Ty {
        let span = e.span;
        let scope = matches!(r, Ty::WorkerScope(_));
        let op = match (scope, name, args.len()) {
            (_, "postMessage", 1) => "#worker.post",
            (_, "postMessage", 2) => {
                for a in args.iter_mut() {
                    self.infer(a, None);
                }
                self.err(transfer_shape(Diagnostic::new(
                    "MARMOT-E106",
                    span,
                    "postMessage with a transfer list is a statement that lists `t.buffer` of local typed arrays",
                )));
                return Ty::void();
            }
            (false, "receive", 0) => "#worker.receive",
            (false, "terminate", 0) => "#worker.terminate",
            (true, "close", 0) => "#worker.close",
            _ => {
                for a in args.iter_mut() {
                    self.infer(a, None);
                }
                let (what, has) = if scope {
                    ("the worker's self", "self.postMessage(msg), self.postMessage(msg, [t.buffer]) and self.close()")
                } else {
                    ("a Worker", "w.postMessage(msg), w.postMessage(msg, [t.buffer]), w.receive() and w.terminate()")
                };
                let mut d = Diagnostic::new(
                    "MARMOT-E205",
                    span,
                    format!("{what} has no method `{name}` with {} arguments", args.len()),
                )
                .hint(format!("It has {has}."));
                if name == "addEventListener" {
                    d = d
                        .ts("addEventListener runs a callback from the event loop.")
                        .hint("marmot has no event loop: the parent reads events with w.receive(); a worker module exports function onmessage.")
                        .fix("while (true) { const e = w.receive(); if (e === undefined) break; ... }");
                }
                self.err(d);
                return Ty::Unknown;
            }
        };
        args.insert(0, recv);
        e.kind = ExprKind::StdCall { name: op.into(), args, targs: Vec::new() };
        self.worker_std(e)
    }

    /// `#worker.new(onmessage, …capabilities)`: the module's `onmessage` is a top-level function
    /// `(e: MessageEvent<In>, self?: DedicatedWorkerGlobalScope<Out>, …capabilities): void`. The
    /// capabilities are passed here, so the caller must hold them.
    fn worker_new(&mut self, args: &mut [Expr], span: Span) -> Ty {
        let shape = |d: Diagnostic| {
            d.ts("A worker module sets onmessage; self.postMessage sends to the parent.")
                .hint("Export function onmessage(e: MessageEvent<In>, self: DedicatedWorkerGlobalScope<Out>, …capabilities): void from the worker module, and pass those capabilities to new Worker after the options.")
                .fix("export function onmessage(e: MessageEvent<int>, self: DedicatedWorkerGlobalScope<int>): void { self.postMessage(e.data * e.data); }")
        };
        let f = match args.first() {
            Some(Expr { kind: ExprKind::Var(q), .. }) if self.fns.contains_key(q) => q.clone(),
            _ => {
                // the linker already said why (no such module or no onmessage)
                for a in args.iter_mut().skip(1) {
                    self.infer(a, None);
                }
                return Ty::Unknown;
            }
        };
        let sig = self.fns[&f].clone();
        let input = sig.params.first().map(|t| self.resolve(t)).and_then(|t| match t {
            Ty::Record(fs) if fs.len() == 2 && fs.iter().any(|(n, t)| n == "type" && *t == Ty::lit("message")) => {
                fs.into_iter().find(|(n, _)| n == "data").map(|(_, t)| t)
            }
            _ => None,
        });
        let out = sig.params.get(1).and_then(|t| match self.resolve(t) {
            Ty::WorkerScope(o) => Some(*o),
            _ => None,
        });
        let skip = 1 + usize::from(out.is_some());
        let caps: Vec<Ty> = sig.params.iter().skip(skip).cloned().collect();
        let ok_shape = sig.tparams.is_empty()
            && input.is_some()
            && caps.iter().all(|t| matches!(t, Ty::Cap(_)))
            && sig.ret.is_void()
            && args.len() == 1 + caps.len();
        if !ok_shape {
            self.err(shape(Diagnostic::new(
                "MARMOT-E113",
                span,
                format!(
                    "the worker's onmessage must not be generic, must take (e: MessageEvent<In>, self?: DedicatedWorkerGlobalScope<Out>, …capabilities) and return void, and new Worker must get those capabilities (got {} capabilities for {} parameters)",
                    args.len().saturating_sub(1),
                    caps.len()
                ),
            )));
        }
        for (a, want) in args.iter_mut().skip(1).zip(caps.iter()) {
            if let ExprKind::Var(_) = a.kind {
                self.allowed_cap = Some(a.span);
            }
            self.expect(a, want);
            self.allowed_cap = None;
        }
        let msg = input.unwrap_or(Ty::Unknown);
        let out = out.unwrap_or(Ty::Never);
        for (what, t) in [("message", &msg), ("sent", &out)] {
            if !matches!(t, Ty::Unknown | Ty::Never) && !self.clone_data(t, &mut Vec::new()) {
                self.err(
                    Diagnostic::new(
                        "MARMOT-E201",
                        span,
                        format!("the worker {what} type {} cannot be copied between threads", t.show()),
                    )
                    .ts("postMessage copies values by structured cloning (functions and class instance methods are lost).")
                    .hint("Messages are data types (numbers, strings, booleans, decimal, arrays, Map, Set, typed arrays, records, unions).")
                    .fix("type Job = { id: string; n: int };"),
                );
            }
        }
        // the caller depends on the handler (effects, recursion)
        self.facts.calls.entry(self.current_fn.clone()).or_default().push((f, span));
        self.worker_starts.insert(span);
        if self.in_const_init {
            self.err(Diagnostic::new("MARMOT-E114", span, "module-level const cannot start a worker"));
        }
        Ty::Worker(Box::new(msg), Box::new(out))
    }

    /// A type structured clone copies: `plain_data` plus typed arrays, `Set`s and Maps with
    /// number keys.
    pub(crate) fn clone_data(&self, t: &Ty, seen: &mut Vec<String>) -> bool {
        match t {
            Ty::Typed(_) => true,
            Ty::Array(x) | Ty::Option(x) | Ty::Null(x) => self.clone_data(x, seen),
            Ty::Map(a, b) => self.clone_data(a, seen) && (**b == Ty::Never || self.clone_data(b, seen)),
            Ty::Result(a, b) => self.clone_data(a, seen) && self.clone_data(b, seen),
            Ty::Record(fs) => fs.iter().all(|(_, x)| self.clone_data(x, seen)),
            Ty::Union(xs) => xs.iter().all(|x| self.clone_data(x, seen)),
            Ty::Named(n) | Ty::App(n, _) if !self.classes.contains(n) => {
                let key = t.show();
                if seen.contains(&key) {
                    return true;
                }
                seen.push(key);
                match self.resolve(t) {
                    Ty::Unknown => false,
                    body => self.clone_data(&body, seen),
                }
            }
            _ => self.plain_data(t, seen),
        }
    }

    /// `w.postMessage(msg, [a.buffer, b.buffer])` (or `{ transfer: [...] }`) as a statement:
    /// the post, then each `a` rebound to its detached self (a change of that local variable).
    pub(crate) fn lower_transfer(&mut self, s: &mut Stmt) -> bool {
        let span = s.span;
        let StmtKind::Expr(e) = &mut s.kind else { return false };
        let ExprKind::Method { recv, name, args, .. } = &mut e.kind else { return false };
        if name != "postMessage" || args.len() != 2 {
            return false;
        }
        let rt = self.trial_type(recv);
        if !matches!(self.resolve(&rt), Ty::Worker(..) | Ty::WorkerScope(_)) {
            return false;
        }
        let list = match &args[1].kind {
            ExprKind::Array(xs) => Some(xs),
            ExprKind::Record(fs) => match &fs[..] {
                [RecField::Field(n, Expr { kind: ExprKind::Array(xs), .. })] if n == "transfer" => Some(xs),
                _ => None,
            },
            _ => None,
        };
        let Some(list) = list else { return false };
        let mut vars = Vec::new();
        for x in list {
            match x {
                ArrElem::Item(Expr { kind: ExprKind::Field(t, f), .. }) if f == "buffer" => match &t.kind {
                    ExprKind::Var(v) if self.lookup(v).is_some() => vars.push((v.clone(), t.span)),
                    _ => return false,
                },
                _ => return false,
            }
        }
        let recv = std::mem::replace(&mut **recv, Expr::new(ExprKind::Int(0), span));
        let msg = args.swap_remove(0);
        let mut all = vec![recv, msg];
        all.extend(vars.iter().map(|(v, at)| Expr::new(ExprKind::Var(v.clone()), *at)));
        e.kind = ExprKind::StdCall { name: "#worker.post".into(), args: all, targs: Vec::new() };
        for (v, at) in vars {
            let value = Expr::new(
                ExprKind::StdCall {
                    name: "#worker.detach".into(),
                    args: vec![Expr::new(ExprKind::Var(v.clone()), at)],
                    targs: Vec::new(),
                },
                span,
            );
            self.pending.push(Stmt { kind: StmtKind::Assign { name: v, value, mutation: true }, span });
        }
        true
    }

    /// `w.onmessage = …`, `w.onerror = …`: a parent has no event loop to call them.
    pub(crate) fn refuse_worker_handler(&mut self, s: &mut Stmt) {
        let span = s.span;
        let StmtKind::Assign { name, value, mutation: true } = &s.kind else { return };
        let ExprKind::Record(fs) = &value.kind else { return };
        let field = match &fs[..] {
            [RecField::Spread(Expr { kind: ExprKind::Var(v), .. }), RecField::Field(f, _)] if v == name => f.clone(),
            _ => return,
        };
        let Some(t) = self.lookup(name).map(|i| self.resolve(&i.ty)) else { return };
        if !matches!(t, Ty::Worker(..) | Ty::WorkerScope(_)) {
            return;
        }
        let d = match field.as_str() {
            "onmessage" | "onerror" | "onmessageerror" => Diagnostic::new(
                "MARMOT-E109",
                span,
                format!("`{name}.{field} = …` needs an event loop, which marmot does not have"),
            )
            .ts(format!("{field} is called later, from the event loop, for every event."))
            .hint("Read the events where you need them: w.receive() waits for the next one (a MessageEvent with .data, or an ErrorEvent with .message) and is undefined when no more can come. In a worker module, export function onmessage instead.")
            .fix("while (true) { const e = w.receive(); if (e === undefined) break; if (e.type === \"error\") { ... } else { use(e.data); } }"),
            _ => Diagnostic::new("MARMOT-E205", span, format!("a worker has no property `{field}` to set")),
        };
        self.err(d);
        s.kind = StmtKind::Expr(Expr::new(ExprKind::Int(0), span));
    }
}

fn transfer_shape(d: Diagnostic) -> Diagnostic {
    d.ts("postMessage(msg, [t.buffer]) transfers the typed array's buffer: t is left with length 0.")
        .hint("Name local typed array variables in the list (const t = new Float64Array(n); …), as a statement.")
        .fix("w.postMessage(t, [t.buffer]);")
}
