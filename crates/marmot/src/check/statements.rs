use super::*;

impl Checker {
    // ---------- statements ----------

    /// Returns true when control never reaches the end of the block.
    pub(crate) fn check_block(&mut self, b: &mut Block) -> bool {
        self.push();
        let mut frames = 0;
        let mut exits = false;
        let mut i = 0;
        while i < b.len() {
            if let Some(st) = self.lower_range_loop(&b[i]) {
                b[i] = st;
            }
            if let Some(stmts) = self.lower_for_each(&b[i]) {
                b.splice(i..=i, stmts);
            }
            if let Some(stmts) = self.lower_num_switch(&b[i]) {
                b.splice(i..=i, stmts);
            }
            if !self.lower_transfer(&mut b[i]) {
                self.lower_change(&mut b[i]);
            }
            self.refuse_worker_handler(&mut b[i]);
            self.for_each_stmt = match &b[i].kind {
                StmtKind::Expr(e) if matches!(&e.kind, ExprKind::Method { name, .. } if name == "forEach") => {
                    Some((e.span, b[i].span))
                }
                _ => None,
            };
            let (stmt_exits, after) = self.check_stmt(&mut b[i]);
            for (k, st) in std::mem::take(&mut self.pending).into_iter().enumerate() {
                b.insert(i + 1 + k, st);
            }
            i += 1;
            exits |= stmt_exits;
            let after = self.unassigned(after, &b[i..]);
            let facts = std::mem::take(&mut self.after_facts);
            if !after.is_empty() || !facts.is_empty() {
                self.narrow_frame(&after);
                self.range_facts.extend(facts);
                frames += 1;
            }
        }
        for _ in 0..frames {
            self.pop();
        }
        self.pop();
        exits
    }

    /// `switch` on a number (`case 1:`, `case -2:`, `case Level.High:` of a numeric enum) as TS
    /// runs it: `const #sw = on; if (#sw === 1 || …) { … } else if … else { default }` (cases
    /// never fall through, so the order of the tests is TS's). A `break` that is not the end of
    /// its case is refused (it would mean the loop around).
    pub(crate) fn lower_num_switch(&mut self, s: &Stmt) -> Option<Vec<Stmt>> {
        let span = s.span;
        let StmtKind::Switch { on, cases, default } = &s.kind else { return None };
        let numeric = |l: &str| l.starts_with(crate::syntax::NUM_LABEL);
        let any_num = cases.iter().any(|c| c.labels.iter().any(|(l, _)| numeric(l)));
        let on_t = self.trial_type(on);
        let on_num = matches!(self.resolve(&on_t), Ty::Int | Ty::Float);
        if !any_num && !on_num {
            return None;
        }
        let tmp = format!("#sw{}", span.start);
        let var = |at: Span| Expr::new(ExprKind::Var(tmp.clone()), at);
        let mut out = vec![Stmt {
            kind: StmtKind::Let { name: tmp.clone(), rebindable: false, ty: None, value: on.clone() },
            span,
        }];
        let mut chain: Option<Block> = default.clone();
        if let Some(d) = &chain {
            if inner_break(d) {
                self.err(mid_break(span));
            }
        }
        for c in cases.iter().rev() {
            let mut cond: Option<Expr> = None;
            for (l, lspan) in &c.labels {
                let value = if let Some(x) = l.strip_prefix(crate::syntax::NUM_LABEL) {
                    let v: f64 = x.parse().unwrap_or(f64::NAN);
                    if v.fract() == 0.0 && v.abs() < 9007199254740992.0 {
                        ExprKind::Int(v as i64)
                    } else {
                        ExprKind::Float(v)
                    }
                } else if let Some((ty, m)) = l.strip_prefix(crate::syntax::ENUM_LABEL).and_then(|x| x.rsplit_once('.'))
                {
                    let found =
                        self.enums.get(ty).and_then(|ms| ms.iter().find(|(n, _)| n == m)).map(|(_, v)| v.kind.clone());
                    match found {
                        Some(k @ (ExprKind::Int(_) | ExprKind::Float(_))) => k,
                        _ => {
                            self.err(Diagnostic::new(
                                "MARMOT-E208",
                                *lspan,
                                "a case of a switch on a number takes a number or a member of a numeric enum",
                            ));
                            continue;
                        }
                    }
                } else {
                    self.err(
                        Diagnostic::new("MARMOT-E208", *lspan, "a switch on a number takes number cases")
                            .fix("case 1:"),
                    );
                    continue;
                };
                let test = Expr::new(
                    ExprKind::Binary(BinOp::Eq, Box::new(var(*lspan)), Box::new(Expr::new(value, *lspan))),
                    *lspan,
                );
                cond = Some(match cond {
                    None => test,
                    Some(c) => Expr::new(ExprKind::Binary(BinOp::Or, Box::new(c), Box::new(test)), *lspan),
                });
            }
            if inner_break(&c.body) {
                self.err(mid_break(c.span));
            }
            let Some(cond) = cond else { continue };
            chain =
                Some(vec![Stmt { kind: StmtKind::If { cond, then: c.body.clone(), els: chain.take() }, span: c.span }]);
        }
        if let Some(c) = chain {
            out.extend(c);
        }
        if !on_num {
            let t = on_t.show();
            self.err(
                Diagnostic::new("MARMOT-E208", on.span, format!("number cases on a switch over {t}"))
                    .fix("switch (n) { case 1: … }  with n: number"),
            );
        }
        Some(out)
    }

    /// A counted `for (let i = a; i < b; i++)` the counted form cannot carry runs as the general
    /// loop `if (true) { let i = a; while (i < b) { …; i++ } }`: `a` is a `number` with a fraction,
    /// or the body changes `i` or something `b` reads (TS reads `b` again on every round).
    pub(crate) fn lower_range_loop(&mut self, s: &Stmt) -> Option<Stmt> {
        let StmtKind::ForRange { var, start, end, body } = &s.kind else { return None };
        let start_ty = self.trial_type(start);
        let general = if self.resolve(&start_ty) == Ty::Float {
            true
        } else {
            let facts = self.range_facts_for(var, start, end);
            let by_method = method_changed(body);
            let mut changed = assigned_names(body);
            changed.extend(by_method.iter().cloned());
            // an array stored into only at positions of the loop keeps its length: the bound
            // `xs.length` stays what it was
            let safe: BTreeSet<String> = changed
                .iter()
                .filter(|a| !by_method.contains(*a) && self.stores_in_range(body, a, &facts, var))
                .cloned()
                .collect();
            let mut bound = end.clone();
            strip_lengths(&mut bound, &safe);
            let mut used = BTreeSet::new();
            free_vars(&bound, &mut used);
            used.insert(var.clone());
            changed.retain(|n| n == var || !safe.contains(n));
            changed.intersection(&used).next().is_some()
        };
        if !general {
            return None;
        }
        let span = s.span;
        let at = |k: ExprKind| Expr::new(k, span);
        let init = vec![Stmt {
            kind: StmtKind::Let { name: var.clone(), rebindable: true, ty: None, value: start.clone() },
            span: start.span,
        }];
        let cond = at(ExprKind::Binary(BinOp::Lt, Box::new(at(ExprKind::Var(var.clone()))), Box::new(end.clone())));
        let next =
            at(ExprKind::Binary(BinOp::Add, Box::new(at(ExprKind::Var(var.clone()))), Box::new(at(ExprKind::Int(1)))));
        let update = vec![Stmt { kind: StmtKind::Assign { name: var.clone(), value: next, mutation: false }, span }];
        match crate::syntax::for_as_while(init, Some(cond), update, body.clone(), span) {
            Ok(st) => Some(st),
            Err(at) => {
                self.err(crate::syntax::continue_in_finally(at));
                None
            }
        }
    }

    /// `xs.forEach((x, i) => { … })` and `m.forEach((v, k) => { … })` as a statement, with an
    /// arrow function written in place, run as the loop TS runs: `for (const x of xs) { … }`
    /// with `return` as `continue` (an index counts up from 0). Changing `xs` in the body is
    /// refused as for any `for…of` (E403), so the values the body sees are the ones TS sees.
    pub(crate) fn lower_for_each(&mut self, s: &Stmt) -> Option<Vec<Stmt>> {
        let span = s.span;
        let StmtKind::Expr(e) = &s.kind else { return None };
        let ExprKind::Method { recv, name, args, .. } = &e.kind else { return None };
        let [f] = &args[..] else { return None };
        let ExprKind::Lambda { params, body, .. } = &f.kind else { return None };
        if name != "forEach" || params.len() > 2 {
            return None;
        }
        let rt = self.trial_type(recv);
        let (is_map, is_set) = match self.resolve(&rt) {
            Ty::Array(_) => (false, false),
            Ty::Map(_, v) => (true, *v == Ty::Never),
            _ => return None,
        };
        let mut body = match body {
            LambdaBody::Expr(x) => vec![Stmt { kind: StmtKind::Expr((**x).clone()), span: x.span }],
            LambdaBody::Block(b) => b.clone(),
        };
        if !returns_to_continue(&mut body, false) {
            return None;
        }
        let n = span.start;
        let var = |v: &str| Expr::new(ExprKind::Var(v.to_string()), span);
        let bind = |p: &LambdaParam, from: &str| Stmt {
            kind: StmtKind::Let { name: p.name.clone(), rebindable: false, ty: p.ty.clone(), value: var(from) },
            span: p.span,
        };
        let mut out = Vec::new();
        let mut head = Vec::new();
        let (el, idx) = (format!("#fe{n}"), format!("#fi{n}"));
        let pat = if is_map {
            let key = format!("#fk{n}");
            // a Set gives the value twice, as TS does
            if let Some(p) = params.first() {
                head.push(bind(p, if is_set { &key } else { &el }));
            }
            if let Some(p) = params.get(1) {
                head.push(bind(p, &key));
            }
            ForPat::Pair(key, el)
        } else {
            if let Some(p) = params.first() {
                head.push(bind(p, &el));
            }
            if let Some(p) = params.get(1) {
                out.push(Stmt {
                    kind: StmtKind::Let {
                        name: idx.clone(),
                        rebindable: true,
                        ty: None,
                        value: Expr::new(ExprKind::Int(0), span),
                    },
                    span,
                });
                head.push(bind(p, &idx));
                let next = Expr::new(
                    ExprKind::Binary(BinOp::Add, Box::new(var(&idx)), Box::new(Expr::new(ExprKind::Int(1), span))),
                    span,
                );
                head.push(Stmt { kind: StmtKind::Assign { name: idx.clone(), value: next, mutation: false }, span });
            }
            ForPat::One(el)
        };
        head.extend(body);
        out.push(Stmt { kind: StmtKind::ForOf { pat, iter: (**recv).clone(), body: head }, span });
        Some(out)
    }

    /// A TS change in place on a local array or Map, as a statement, becomes a rebinding of the
    /// variable marked as a mutation: `xs.push(a)` → `xs = [...xs, a]`, `xs.sort(c)` →
    /// `xs = xs.toSorted(c)`, `m.set(k, v)` → `m = map.set(m, k, v)` … The runtime changes the
    /// value in place when the variable holds the only reference. `const x = xs.pop();` reads
    /// the element (`xs.at(-1)`, an `Option`) and then shortens `xs`. Used as a value elsewhere,
    /// these methods stay errors (E106): TS would give the same array back, or its length.
    pub(crate) fn lower_change(&mut self, s: &mut Stmt) {
        let span = s.span;
        let target = |e: &Expr| match &e.kind {
            ExprKind::Method { recv, name, args, .. } => match &recv.kind {
                ExprKind::Var(v) => Some((v.clone(), recv.span, name.clone(), args.clone())),
                _ => None,
            },
            _ => None,
        };
        let var = |v: &str, at: Span| Expr::new(ExprKind::Var(v.to_string()), at);
        let std = |name: &str, args: Vec<Expr>| {
            Expr::new(ExprKind::StdCall { name: name.into(), args, targs: Vec::new() }, span)
        };
        let method = |recv: Expr, name: &str, args: Vec<Expr>| {
            Expr::new(ExprKind::Method { recv: Box::new(recv), name: name.into(), args, targs: Vec::new() }, span)
        };
        match &mut s.kind {
            StmtKind::Expr(e) => {
                let Some((v, at, name, args)) = target(e) else { return };
                let Some(vt) = self.lookup(&v).map(|i| self.resolve(&i.ty)) else { return };
                let value = match (&vt, name.as_str()) {
                    (Ty::Array(_), "push") => Expr::new(
                        ExprKind::Array(
                            std::iter::once(ArrElem::Spread(var(&v, at)))
                                .chain(args.into_iter().map(ArrElem::Item))
                                .collect(),
                        ),
                        span,
                    ),
                    (Ty::Array(_), "unshift") => Expr::new(
                        ExprKind::Array(
                            args.into_iter()
                                .map(ArrElem::Item)
                                .chain(std::iter::once(ArrElem::Spread(var(&v, at))))
                                .collect(),
                        ),
                        span,
                    ),
                    (Ty::Array(_), "pop" | "shift") if args.is_empty() => {
                        std(&format!("#arr.{name}"), vec![var(&v, at)])
                    }
                    (Ty::Array(_), "splice") => method(var(&v, at), "toSpliced", args),
                    (Ty::Array(_), "sort") => method(var(&v, at), "toSorted", args),
                    (Ty::Array(_), "reverse") => method(var(&v, at), "toReversed", args),
                    (Ty::BitSet, "set") => std("#bits.set", [var(&v, at)].into_iter().chain(args).collect()),
                    (Ty::Typed(_), "fill" | "set" | "sort" | "reverse") => {
                        std(&format!("#ta.{name}"), [var(&v, at)].into_iter().chain(args).collect())
                    }
                    (Ty::Map(_, vt), "set") if **vt != Ty::Never => {
                        std("map.set", [var(&v, at)].into_iter().chain(args).collect())
                    }
                    (Ty::Map(_, vt), "add") if **vt == Ty::Never && args.len() == 1 => {
                        std("#set.add", [var(&v, at)].into_iter().chain(args).collect())
                    }
                    (Ty::Map(..), "delete") => std("#map.delete", [var(&v, at)].into_iter().chain(args).collect()),
                    (Ty::Map(..), "clear") if args.is_empty() => std("map.empty", Vec::new()),
                    (Ty::Coll(k, ..), "clear") if args.is_empty() && *k != CollKind::Lines => std(
                        match k {
                            CollKind::Deque => "#coll.newDeque",
                            CollKind::Heap => "#coll.newHeap",
                            _ => "#coll.newSorted",
                        },
                        Vec::new(),
                    ),
                    (Ty::Coll(k, ..), n) if coll_changes(*k, n) => {
                        std(&format!("#coll.{n}"), [var(&v, at)].into_iter().chain(args).collect())
                    }
                    _ => return,
                };
                s.kind = StmtKind::Assign { name: v, value, mutation: true };
            }
            StmtKind::Let { value, .. } => {
                let Some((v, at, name, args)) = target(value) else { return };
                if !args.is_empty() {
                    return;
                }
                if let Some(Ty::Coll(k, ..)) = self.lookup(&v).map(|i| self.resolve(&i.ty)) {
                    // `const x = d.popFront();` reads the element, then removes it
                    let read = match (k, name.as_str()) {
                        (CollKind::Deque, "popFront") => "front",
                        (CollKind::Deque, "popBack") => "back",
                        (CollKind::Heap, "pop") => "peek",
                        (CollKind::Sorted, "popFirst") => "firstEntry",
                        (CollKind::Sorted, "popLast") => "lastEntry",
                        _ => return,
                    };
                    *value = method(var(&v, at), read, Vec::new());
                    let value = std(&format!("#coll.{name}"), vec![var(&v, at)]);
                    self.pending.push(Stmt { kind: StmtKind::Assign { name: v, value, mutation: true }, span });
                    return;
                }
                if !matches!(name.as_str(), "pop" | "shift") {
                    return;
                }
                if !matches!(self.lookup(&v).map(|i| self.resolve(&i.ty)), Some(Ty::Array(_))) {
                    return;
                }
                let at_pos = Expr::new(ExprKind::Int(if name == "pop" { -1 } else { 0 }), span);
                *value = method(var(&v, at), "at", vec![at_pos]);
                let value = std(&format!("#arr.{name}"), vec![var(&v, at)]);
                self.pending.push(Stmt { kind: StmtKind::Assign { name: v, value, mutation: true }, span });
            }
            _ => {}
        }
    }

    /// Returns (control leaves, narrowings that hold for the rest of the block).
    pub(crate) fn check_stmt(&mut self, s: &mut Stmt) -> (bool, Vec<(String, Ty)>) {
        let span = s.span;
        match &mut s.kind {
            StmtKind::Let { name, rebindable, ty, value } => {
                let name = name.clone();
                // `const f = (n: int): int => … f(n - 1) …`: f is known inside (fully typed)
                let self_ty = match (&value.kind, &ty, *rebindable) {
                    (_, Some(t @ Ty::Fn(..)), false) => Some(t.clone()),
                    (ExprKind::Lambda { params, ret: Some(r), .. }, None, false)
                        if params.iter().all(|p| p.ty.is_some()) =>
                    {
                        Some(Ty::fun(params.iter().filter_map(|p| p.ty.clone()).collect(), r.clone()))
                    }
                    _ => None,
                };
                if let Some(t) = &self_ty {
                    self.declare(&name, t.clone(), VarKind::Const, span);
                }
                let final_ty = match ty.clone() {
                    Some(t) => {
                        self.validate_ty(&t, span, false);
                        self.expect(value, &t);
                        t
                    }
                    None => {
                        let t = self.infer(value, None);
                        self.final_let_ty(&t, *rebindable, value.span)
                    }
                };
                if contains_cap(&final_ty) {
                    self.err(cap_leak(span, "stored in a variable"));
                }
                if final_ty == Ty::Regex {
                    self.err(regex_pos(value.span));
                }
                let written = ty.is_some();
                *ty = Some(final_ty.clone());
                if self_ty.is_some() {
                    self.self_closure(&name, value);
                }
                let kind = if *rebindable { VarKind::Let } else { VarKind::Const };
                if self_ty.is_some() {
                    if let Some(sc) = self.scopes.last_mut() {
                        sc.remove(&name);
                    }
                }
                self.declare(&name, final_ty, kind, span);
                if !written {
                    if let Some(v) = self.scopes.last_mut().and_then(|sc| sc.get_mut(&name)) {
                        v.origin = Some(span);
                    }
                }
                if kind == VarKind::Const && matches!(value.kind, ExprKind::Record(_) | ExprKind::Array(_)) {
                    let lit = Box::new(value.clone());
                    if let Some(v) = self.scopes.last_mut().and_then(|sc| sc.get_mut(&name)) {
                        v.lit = Some(lit);
                    }
                }
                (false, vec![])
            }
            StmtKind::Assign { name, value, mutation: true } => {
                let name = name.clone();
                let Some(v) = self.lookup(&name).cloned() else {
                    self.infer(value, None);
                    self.err(unknown_name(span, &name));
                    return (false, vec![]);
                };
                let depth = self.scopes.iter().rposition(|s| s.contains_key(&name)).unwrap_or(0);
                let outer = self.lambda_floors.last().is_some_and(|f| depth < *f);
                let declared = self.declared_ty(&name).unwrap_or(v.ty.clone());
                let copy = match self.resolve(&declared) {
                    Ty::Map(..) => format!("const {name}2 = new Map({name});"),
                    Ty::Array(_) => format!("const {name}2 = [...{name}];"),
                    Ty::Typed(_) => format!("const {name}2 = {name}.slice();"),
                    Ty::BitSet | Ty::Coll(..) => format!("const {name}2 = {name}.clone();"),
                    _ => format!("const {name}2 = {{ ...{name} }};"),
                };
                let is_class = matches!(&declared, Ty::Named(x) | Ty::App(x, _) if self.classes.contains(x));
                match v.kind {
                    VarKind::Const | VarKind::Let if outer => self.err(
                        Diagnostic::new("MARMOT-E210", span, format!("cannot change the outer variable `{name}` in place inside an arrow function"))
                            .ts("A callback changes an outer array or Map in place.")
                            .hint("Another name may hold the same array in TS. Rebind the outer `let` to a new value (a function value may do that), use forEach or for...of, or build the result with map and filter.")
                            .fix(format!("{name} = [...{name}, x];  (with `let {name}`)")),
                    ),
                    VarKind::Const | VarKind::Let if is_class => self.err(
                        Diagnostic::new("MARMOT-E106", span, format!("the fields of the class value `{name}` cannot be changed"))
                            .ts("Changes a field of the instance in place.")
                            .hint("Class fields are read-only. Make the changed value as a new instance with new.")
                            .fix(format!("{name} = new …({name}.a, newValue);")),
                    ),
                    VarKind::Const | VarKind::Let => {}
                    VarKind::Param => self.err(
                        Diagnostic::new("MARMOT-E106", span, format!("the parameter `{name}` cannot be changed"))
                            .ts("Changing it inside the function also changes the caller's value (same object).")
                            .hint("Leave the caller's value alone and change a local copy (value semantics: copying happens only on change). Return the changed value if the caller needs it.")
                            .fix(copy),
                    ),
                    VarKind::Loop => self.err(
                        Diagnostic::new("MARMOT-E106", span, format!("the loop variable `{name}` cannot be changed"))
                            .ts("A for...of variable is the element itself, so changing it changes the array.")
                            .hint("Change a local copy, or build a new array of changed elements (map).")
                            .fix(copy),
                    ),
                    VarKind::Global => self.err(
                        Diagnostic::new("MARMOT-E106", span, format!("the module-level value `{name}` cannot be changed"))
                            .ts("Changing a module-level object changes it for everyone.")
                            .hint("Module-level values never change. Copy the value inside a function and change the copy.")
                            .fix(copy),
                    ),
                }
                self.note_widening(&v, &declared, value);
                self.expect(value, &declared);
                (false, vec![])
            }
            StmtKind::Assign { name, value, .. } => {
                let name = name.clone();
                match self.lookup(&name).cloned() {
                    None => {
                        self.infer(value, None);
                        if !FORBIDDEN_GLOBALS.contains(&name.as_str()) {
                            self.err(unknown_name(span, &name));
                        }
                    }
                    Some(v) => {
                        let depth = self.scopes.iter().rposition(|s| s.contains_key(&name)).unwrap_or(0);
                        let outer = self.lambda_floors.last().is_some_and(|f| depth < *f);
                        // a function value may rebind a `let` around it (kept in a cell, as
                        // TS shares the variable); one a standard function runs in place may
                        // not (a sort comparison runs as often as the engine decides)
                        let crossed = self.lambda_floors.iter().zip(&self.lambda_values).filter(|(f, _)| depth < **f);
                        let in_values = crossed.clone().all(|(_, value)| *value);
                        let declared = self.declared_ty(&name).unwrap_or(v.ty.clone());
                        let holds_fn = crate::cells::has_fn(&declared, &|n| self.alias_body(n));
                        match v.kind {
                            VarKind::Let if outer && in_values && holds_fn => self.err(
                                Diagnostic::new(
                                    "MARMOT-E218",
                                    span,
                                    format!("a function value cannot rebind `{name}`, which holds a function value"),
                                )
                                .ts("A closure may rebind any variable around it.")
                                .hint("A variable shared with a closure cannot hold a function (the two would keep each other alive). Return the new function instead.")
                                .fix(format!("const {name}2 = ...;")),
                            ),
                            VarKind::Let if outer && in_values => {}
                            VarKind::Let if outer => self.err(
                                Diagnostic::new(
                                    "MARMOT-E210",
                                    span,
                                    format!("cannot rebind the outer variable `{name}` inside an arrow function"),
                                )
                                .ts("A callback updates an outer variable to count or sum.")
                                .hint("Arrow functions only return values (how often and in what order they run, as in toSorted comparisons, may differ from JS). Collect with reduce or for...of.")
                                .fix(format!("const {name}2 = xs.reduce((acc, x) => acc + x, {name});")),
                            ),
                            VarKind::Let => {}
                            VarKind::Loop => self.err(
                                Diagnostic::new(
                                    "MARMOT-E403",
                                    span,
                                    format!("the loop variable `{name}` cannot be changed in the loop body"),
                                )
                                .ts("Changing i inside a for loop skips iterations.")
                                .hint("The number of iterations is fixed when the loop starts. Skip with continue.")
                                .fix("if (skip) { continue; }"),
                            ),
                            k => self.err(
                                Diagnostic::new(
                                    "MARMOT-E210",
                                    span,
                                    format!("`{name}` cannot be rebound ({})", kind_name(k)),
                                )
                                .ts("Any variable that is not const can be reassigned.")
                                .hint("Declare a local variable you rebind with let. Parameters and const never change.")
                                .fix(format!("let {name} = ...;")),
                            ),
                        }
                        let declared = self.declared_ty(&name).unwrap_or(v.ty.clone());
                        self.note_widening(&v, &declared, value);
                        self.expect(value, &declared);
                        // `x = v` with v present: x is present until it is assigned again (TS)
                        if v.kind == VarKind::Let {
                            return (false, self.assigned_present(&name, &declared, value));
                        }
                    }
                }
                (false, vec![])
            }
            StmtKind::If { cond, then, els } => {
                self.expect_cond(cond);
                let (t_n, e_n) = self.cond_narrow(cond);
                let t_in = self.unassigned(t_n.clone(), then);
                self.narrow_frame_cond(&t_in, cond, true);
                let then_exits = self.check_block(then);
                self.pop();
                let else_exits = match els {
                    Some(e) => {
                        let e_in = self.unassigned(e_n.clone(), e);
                        self.narrow_frame_cond(&e_in, cond, false);
                        let x = self.check_block(e);
                        self.pop();
                        x
                    }
                    None => false,
                };
                let after = if then_exits && !else_exits {
                    self.after_facts = self.cond_facts(cond, false);
                    e_n
                } else if else_exits && !then_exits && els.is_some() {
                    self.after_facts = self.cond_facts(cond, true);
                    t_n
                } else {
                    vec![]
                };
                (then_exits && else_exits && els.is_some(), after)
            }
            StmtKind::Switch { on, cases, default } => (self.check_switch(span, on, cases, default), vec![]),
            StmtKind::ForOf { pat, iter, body } => {
                let it = match self.lower_map_iter(iter, true) {
                    Some(t) => t,
                    None => self.infer(iter, None),
                };
                let mut rt = self.resolve(&it);
                // a VecDeque (front to back), a BTreeMap (`[key, value]` in key order) or a
                // BinaryHeap (`[key, item]` in the order `pop` gives them): the loop goes over an
                // array of them made when it starts (Rust's `iter()`, but a heap in pop order)
                if let Ty::Coll(kind, a, b) = &rt {
                    let (f, el) = match kind {
                        CollKind::Deque => ("#coll.items", (**a).clone()),
                        CollKind::Sorted => ("#coll.entries", Ty::tuple(vec![(**a).clone(), (**b).clone()])),
                        CollKind::Heap => ("#coll.sortedItems", Ty::tuple(vec![Ty::Float, (**a).clone()])),
                        CollKind::Lines => ("", Ty::Unknown),
                    };
                    if !f.is_empty() {
                        wrap(iter, Ty::arr(el.clone()), |v| std_call(f, vec![v]));
                        rt = Ty::arr(el);
                    }
                }
                // `for (const [a, b] of pairs)` over an array of 2-tuples: one element, unpacked
                // at the top of the body
                if let (ForPat::Pair(k, v), Ty::Array(t)) = (pat.clone(), &rt) {
                    if self.resolve(t).tuple_items().is_some_and(|ts| ts.len() == 2) {
                        let tmp = format!("#fp{}", span.start);
                        let at = |i: i64| {
                            Expr::new(
                                ExprKind::Index(
                                    Box::new(Expr::new(ExprKind::Var(tmp.clone()), span)),
                                    Box::new(Expr::new(ExprKind::Int(i), span)),
                                ),
                                span,
                            )
                        };
                        let unpack = [(k, 0), (v, 1)].map(|(n, i)| Stmt {
                            kind: StmtKind::Let { name: n, rebindable: false, ty: None, value: at(i) },
                            span,
                        });
                        body.splice(0..0, unpack);
                        *pat = ForPat::One(tmp);
                    }
                }
                self.push();
                match (pat.clone(), rt) {
                    (ForPat::One(n), Ty::Array(t)) => self.declare(&n, *t, VarKind::Loop, span),
                    (ForPat::One(n), Ty::Typed(k)) => self.declare(&n, k.elem(), VarKind::Loop, span),
                    (ForPat::Pair(k, v), Ty::Map(kt, vt)) => {
                        self.declare(&k, *kt, VarKind::Loop, span);
                        self.declare(&v, *vt, VarKind::Loop, span);
                    }
                    // a Set: its values, in insertion order
                    (ForPat::One(n), Ty::Map(kt, vt)) if *vt == Ty::Never => {
                        self.declare(&n, *kt, VarKind::Loop, span);
                        let rest = format!("#sv{}", span.start);
                        self.declare(&rest, Ty::Never, VarKind::Loop, span);
                        *pat = ForPat::Pair(n, rest);
                    }
                    (ForPat::One(n), Ty::Map(..)) => {
                        self.err(
                            Diagnostic::new("MARMOT-E201", iter.span, "a Map is iterated as [key, value]")
                                .fix(format!("for (const [key, {n}] of m) {{ ... }}")),
                        );
                    }
                    // TS iterates a string by code points: `str.chars(s)` does the same
                    (ForPat::One(n), Ty::Str | Ty::StrLit(_)) => {
                        wrap(iter, Ty::Array(Box::new(Ty::Str)), |v| std_call("str.chars", vec![v]));
                        self.declare(&n, Ty::Str, VarKind::Loop, span);
                    }
                    (_, Ty::Unknown) => {
                        if let ForPat::One(n) = pat {
                            self.declare(n, Ty::Unknown, VarKind::Loop, span);
                        }
                    }
                    (_, other) => {
                        let hint = if other == Ty::Str {
                            "Iterate over the characters of a string with `for (const c of s)`; destructuring a character is not supported."
                        } else {
                            "for...of iterates only over arrays, typed arrays, Sets, Maps, strings, VecDeque, BTreeMap and BinaryHeap."
                        };
                        // the loop names exist (with no type), so the body adds no E200 noise
                        match pat {
                            ForPat::One(n) => self.declare(n, Ty::Unknown, VarKind::Loop, span),
                            ForPat::Pair(k, v) => {
                                self.declare(k, Ty::Unknown, VarKind::Loop, span);
                                self.declare(v, Ty::Unknown, VarKind::Loop, span);
                            }
                        }
                        self.err(
                            Diagnostic::new(
                                "MARMOT-E402",
                                iter.span,
                                format!("cannot iterate over {} with for...of", other.show()),
                            )
                            .hint(hint),
                        );
                    }
                }
                self.check_block(body);
                self.pop();
                (false, vec![])
            }
            StmtKind::ForRange { var, start, end, body } => {
                self.expect(start, &Ty::Int);
                // `i < x` with a number x: the integers below ceil(x)
                self.expect_integer(end, "#num.ceil");
                // inside the body `start <= var < end`: positions of arrays that follow are known
                let saved = self.range_facts.clone();
                self.push();
                self.declare(&var.clone(), Ty::Int, VarKind::Loop, span);
                let facts = self.range_facts_for(var, start, end);
                self.range_facts.extend(facts);
                self.check_block(body);
                self.pop();
                self.range_facts = saved;
                (false, vec![])
            }
            StmtKind::While { cond, body, do_while } => {
                let do_while = *do_while;
                if do_while {
                    // the body runs first; the condition sees only names from before the loop (TS too)
                    self.check_block(body);
                    self.expect_cond(cond);
                } else {
                    self.expect_cond(cond);
                    let (t_n, _) = self.cond_narrow(cond);
                    let t_n = self.unassigned(t_n, body);
                    self.narrow_frame_cond(&t_n, cond, true);
                    self.check_block(body);
                    self.pop();
                }
                match crate::loops::check(cond, body, do_while, span) {
                    crate::loops::Verdict::Ends(note) => self.loop_notes.push((self.cur, span, note)),
                    crate::loops::Verdict::NotShown(d) => self.err(d),
                }
                // `while (true)` without a `break` of its own never runs on to what follows
                let endless = matches!(cond.kind, ExprKind::Bool(true)) && !crate::flow::has_top_break(body);
                (endless, vec![])
            }
            StmtKind::Return(e) => {
                match self.ret_stack.last().cloned() {
                    Some(Some(rt)) => {
                        self.allowed_cap = None;
                        self.expect(e, &rt);
                    }
                    Some(None) => {
                        let t = self.infer(e, None);
                        if let Some(r) = self.lambda_returns.last_mut() {
                            r.push(t);
                        }
                    }
                    None => {
                        self.infer(e, None);
                    }
                }
                if contains_cap(&e.ty) {
                    self.err(cap_leak(span, "returned"));
                }
                if e.ty == Ty::Regex {
                    self.err(regex_pos(e.span));
                }
                (true, vec![])
            }
            StmtKind::Break | StmtKind::Continue => (true, vec![]),
            StmtKind::Throw(e) => {
                let t = self.infer(e, None);
                let err = crate::errors::error_ty();
                if t != Ty::Unknown && (!self.sub(&t, &err)) {
                    let mut d = Diagnostic::new(
                        "MARMOT-E201",
                        e.span,
                        format!("only errors can be thrown (got {})", t.show()),
                    )
                    .ts("Any value can be thrown.")
                    .hint("Throw an Error or an instance of a class that extends Error, so catch always gets an Error.")
                    .fix("throw new Error(\"message\");");
                    // a text (or a number, or a boolean) becomes the message of an Error
                    let why = "catch gets an Error whose message is the text, not the value itself";
                    match self.resolve(&t) {
                        Ty::Str | Ty::StrLit(_) => {
                            d = d.edit(Edit::new(e.span).t("new Error(").s(e.span).t(")").changing_ts(why));
                        }
                        Ty::Int | Ty::Float | Ty::Bool => {
                            d = d.edit(Edit::new(e.span).t("new Error(String(").s(e.span).t("))").changing_ts(why));
                        }
                        _ => {}
                    }
                    self.err(d);
                }
                (true, vec![])
            }
            StmtKind::Try { body, catch, finally } => {
                self.push();
                let body_exits = self.check_block(body);
                self.pop();
                let catch_exits = match catch {
                    Some(c) => {
                        self.push();
                        self.declare(&c.name.clone(), crate::errors::error_ty(), VarKind::Const, c.span);
                        let x = self.check_block(&mut c.body);
                        self.pop();
                        x
                    }
                    None => true,
                };
                let fin_exits = match finally {
                    Some(f) => {
                        self.push();
                        let x = self.check_block(f);
                        self.pop();
                        x
                    }
                    None => false,
                };
                ((body_exits && catch_exits) || fin_exits, vec![])
            }
            StmtKind::Expr(e) => {
                let t = self.infer(e, None);
                if !matches!(
                    e.kind,
                    ExprKind::Call { .. } | ExprKind::Method { .. } | ExprKind::StdCall { .. } | ExprKind::Apply { .. }
                ) {
                    self.err(
                        Diagnostic::new("MARMOT-E114", span, "expression value is unused")
                            .hint("Statements are declarations, assignments, calls and control flow.")
                            .fix("const x = ...;"),
                    );
                } else if matches!(self.resolve(&t), Ty::Result(..)) {
                    self.err(
                        Diagnostic::new("MARMOT-E207", span, "Result is discarded (the failure is not checked)")
                            .ts("Failures throw, so return values are ignored.")
                            .hint("Store the Result of the call and check its kind.")
                            .fix("const r = ...;  if (r.kind === \"err\") { return r; }"),
                    );
                }
                (false, vec![])
            }
        }
    }

    /// A local declared without a type whose `int`s receive `number`s (`let s = 0; s += 0.5;`):
    /// in TS it was a number all along, so the function is checked again with `number` there.
    pub(crate) fn note_widening(&mut self, v: &VarInfo, declared: &Ty, value: &Expr) {
        let Some(origin) = v.origin else { return };
        if !contains_int(&self.expand(declared)) && !contains_int(declared) {
            return;
        }
        let got = self.trial_type(value);
        if let Some(w) = self.widen_num(declared, &got) {
            self.widen_requests.push((origin, w));
        }
    }

    pub(crate) fn declared_ty(&self, name: &str) -> Option<Ty> {
        // the outermost (declared) entry, not a narrowed shadow
        self.scopes.iter().rev().filter_map(|s| s.get(name)).next_back().map(|v| v.ty.clone())
    }

    pub(crate) fn final_let_ty(&mut self, t: &Ty, rebindable: bool, span: Span) -> Ty {
        if contains_var(t) {
            self.err(cannot_infer(span));
            return Ty::Unknown;
        }
        if rebindable {
            widen(t)
        } else {
            t.clone()
        }
    }
}

/// `end` without the `.length` of the arrays in `safe` (their length is fixed in the loop).
fn strip_lengths(e: &mut Expr, safe: &BTreeSet<String>) {
    if let ExprKind::Field(r, f) = &e.kind {
        if f == "length" && matches!(&r.kind, ExprKind::Var(v) if safe.contains(v)) {
            e.kind = ExprKind::Int(0);
            return;
        }
    }
    crate::check::for_each_child(e, &mut |c| strip_lengths(c, safe));
}

/// Names that `xs.push(x)` and the like change in `b`: they only become assignments when the
/// statement is checked.
pub(crate) fn method_changed(b: &Block) -> BTreeSet<String> {
    let mut copy = b.clone();
    let mut out = BTreeSet::new();
    crate::syntax::walk_exprs(&mut copy, &mut |e| {
        if let ExprKind::Method { recv, name, .. } = &e.kind {
            let mutator =
                ["push", "unshift", "pop", "shift", "splice", "sort", "reverse", "set", "add", "delete", "clear"];
            if let (ExprKind::Var(v), true) = (&recv.kind, mutator.contains(&name.as_str())) {
                out.insert(v.clone());
            }
        }
    });
    out
}

/// Whether `name` is a method that changes a collection of this kind (a statement on a local variable).
fn coll_changes(k: CollKind, name: &str) -> bool {
    match k {
        CollKind::Deque => matches!(name, "pushBack" | "pushFront" | "popBack" | "popFront"),
        CollKind::Heap => matches!(name, "push" | "pop"),
        CollKind::Sorted => matches!(name, "set" | "delete" | "popFirst" | "popLast"),
        CollKind::Lines => false,
    }
}
