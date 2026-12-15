use super::*;

impl Checker {
    pub(crate) fn lambda(&mut self, e: &mut Expr, ps: &[Ty], r: &Ty) -> Ty {
        let span = e.span;
        let ExprKind::Lambda { params, ret, body } = &mut e.kind else { return Ty::Unknown };
        if params.len() > ps.len() {
            self.err(arity(span, "the arrow function", ps.len(), params.len()));
        }
        self.lambda_floors.push(self.scopes.len());
        self.lambda_values.push(std::mem::replace(&mut self.next_lambda_value, false));
        self.push();
        let mut ptys = Vec::new();
        for (p, want) in params.iter_mut().zip(ps.iter()) {
            let t = match &p.ty {
                Some(t) => {
                    let t = t.clone();
                    self.validate_ty(&t, p.span, false);
                    if !self.sub(want, &t) {
                        self.err(Diagnostic::new(
                            "MARMOT-E201",
                            p.span,
                            format!("parameter type mismatch: the argument is {}", want.show()),
                        ));
                    }
                    t
                }
                None => {
                    if contains_var(want) {
                        self.err(cannot_infer(p.span));
                        Ty::Unknown
                    } else {
                        want.clone()
                    }
                }
            };
            p.ty = Some(t.clone());
            ptys.push(t.clone());
            self.declare(&p.name.clone(), t, VarKind::Param, p.span);
        }
        let mut declared_ret = ret.clone().or_else(|| if contains_var(r) { None } else { Some(r.clone()) });
        // a block body that returns no value is a `void` function (TS infers `void`)
        if let (None, LambdaBody::Block(b)) = (&declared_ret, &*body) {
            if !returns_value(b) {
                declared_ret = Some(Ty::void());
            }
        }
        // a function that returns `void` may end with any expression (TS ignores its value)
        if let (Some(rt), LambdaBody::Expr(x)) = (&declared_ret, &*body) {
            if rt.is_void() && !matches!(&x.kind, ExprKind::StdCall { name, .. } if name == "#nil.undefined") {
                let xspan = x.span;
                let LambdaBody::Expr(x) = std::mem::replace(body, LambdaBody::Block(Vec::new())) else {
                    unreachable!()
                };
                *body = LambdaBody::Block(vec![Stmt { kind: StmtKind::Expr(*x), span: xspan }]);
            }
        }
        let out_ret = match body {
            LambdaBody::Expr(x) => match &declared_ret {
                Some(rt) => {
                    self.expect(x, rt);
                    rt.clone()
                }
                None => {
                    let t = self.infer(x, None);
                    widen(&t)
                }
            },
            LambdaBody::Block(b) => {
                self.ret_stack.push(declared_ret.clone());
                self.lambda_returns.push(Vec::new());
                let exits = self.check_block(b);
                let rets = self.lambda_returns.pop().unwrap_or_default();
                self.ret_stack.pop();
                if !exits && declared_ret.as_ref().is_some_and(|t| t.is_void()) {
                    b.push(void_return(Span::new(span.end.saturating_sub(1), span.end)));
                } else if !exits {
                    self.err(missing_return(span, "the arrow function"));
                }
                match &declared_ret {
                    Some(rt) => rt.clone(),
                    None => widen(&Ty::union(rets)),
                }
            }
        };
        self.pop();
        self.lambda_floors.pop();
        self.lambda_values.pop();
        *ret = Some(out_ret.clone());
        Ty::fun(ptys, out_ret)
    }

    /// An arrow function used as a value (a closure). Its parameter types come from the
    /// expected function type or are written; they must be those types exactly (a closure is
    /// called with the values as they are). It captures the enclosing locals it reads.
    pub(crate) fn value_lambda(&mut self, e: &mut Expr, want: Option<&Ty>) -> Ty {
        let span = e.span;
        let want = want.map(|w| match self.resolve(w) {
            Ty::Option(x) | Ty::Null(x) => self.resolve(&x),
            other => other,
        });
        let ExprKind::Lambda { params, ret, .. } = &mut e.kind else { return Ty::Unknown };
        let (ps, r, given) = match want {
            Some(Ty::Fn(ps, r)) => {
                // `(x) => …` where `(x, i) => …` is expected: the rest are not read (TS too)
                for (k, p) in ps.iter().enumerate().skip(params.len()) {
                    params.push(LambdaParam { name: format!("#unused{k}"), ty: Some(p.clone()), span });
                }
                (ps, *r, true)
            }
            _ => {
                let mut ps = Vec::new();
                let mut missing = Vec::new();
                for p in params.iter() {
                    match &p.ty {
                        Some(t) => ps.push(t.clone()),
                        None => {
                            missing.push((p.name.clone(), p.span));
                            ps.push(Ty::Unknown);
                        }
                    }
                }
                for (n, at) in missing {
                    self.err(
                        Diagnostic::new("MARMOT-E211", at, format!("parameter `{n}` of this arrow function has no type"))
                            .ts("A missing parameter type is any.")
                            .hint("An arrow function used as a value needs the types of its parameters, unless the place it goes to has a function type.")
                            .fix(format!("({n}: int) => …")),
                    );
                }
                (ps, Ty::Var(0), false)
            }
        };
        let written_ret = ret.clone();
        // the body runs when the function is called, not where it is written
        let const_init = std::mem::replace(&mut self.in_const_init, false);
        self.next_lambda_value = true;
        let t = self.lambda(e, &ps, &r);
        self.in_const_init = const_init;
        let Ty::Fn(got_ps, got_r) = &t else { return Ty::Unknown };
        if given {
            for ((p, want_p), got) in params_of(e).iter().zip(ps.iter()).zip(got_ps.iter()) {
                if !(self.sub(want_p, got) && self.sub(got, want_p)) {
                    self.err(
                        Diagnostic::new(
                            "MARMOT-E201",
                            p.1,
                            format!("parameter `{}` is {} here, written {}", p.0, want_p.show(), got.show()),
                        )
                        .ts("A parameter may have a wider type than the caller passes.")
                        .hint("A function value takes exactly the parameter types of the function type it is used as.")
                        .fix(format!("({}: {}) => …", p.0, want_p.show())),
                    );
                }
            }
            if written_ret.is_some() && !(self.sub(got_r, &r) && self.sub(&r, got_r)) {
                self.err(Diagnostic::new(
                    "MARMOT-E201",
                    span,
                    format!("this arrow function returns {}, where {} is expected", got_r.show(), r.show()),
                ));
            }
        }
        let t = if given { Ty::fun(ps.clone(), r.clone()) } else { t };
        self.wrap_fn_value(e, t)
    }

    /// An arrow function argument of a generic function of the program, checked with the
    /// parameter type `want` (all known): made a function value of exactly that type.
    pub(crate) fn fn_value_of_checked(&mut self, e: &mut Expr, want: &Ty) {
        let Ty::Fn(ps, _) = self.resolve(want) else { return };
        let span = e.span;
        let ExprKind::Lambda { params, .. } = &mut e.kind else { return };
        for (k, p) in ps.iter().enumerate().skip(params.len()) {
            params.push(LambdaParam { name: format!("#unused{k}"), ty: Some(p.clone()), span });
        }
        for (p, want_p) in params.iter().zip(ps.iter()) {
            let got = p.ty.clone().unwrap_or(Ty::Unknown);
            if !(self.sub(want_p, &got) && self.sub(&got, want_p)) {
                self.err(
                    Diagnostic::new(
                        "MARMOT-E201",
                        p.span,
                        format!("parameter `{}` is {} here, written {}", p.name, want_p.show(), got.show()),
                    )
                    .ts("A parameter may have a wider type than the caller passes.")
                    .hint("A function value takes exactly the parameter types of the function type it is used as.")
                    .fix(format!("({}: {}) => …", p.name, want_p.show())),
                );
            }
        }
        self.wrap_fn_value(e, want.clone());
    }

    /// A function argument of a standard function that is not written as an arrow function
    /// (`xs.map(f)`, `xs.map(o.f)`): `(a0, a1) => f(a0)`, so it runs in place like one.
    pub(crate) fn eta_expand(&mut self, a: &mut Expr, n: usize, name: &str) {
        let span = a.span;
        let (call, k) = match &a.kind {
            ExprKind::Var(f) if self.lookup(f).is_none() && self.fns.contains_key(f) => {
                let Some(sig) = self.fns.get(f) else { return };
                if !sig.tparams.is_empty() || self.is_method(f) || f.ends_with(".new") {
                    return; // refused as a value (E116)
                }
                (ExprKind::Call { name: f.clone(), args: Vec::new(), targs: Vec::new() }, sig.params.len())
            }
            _ => {
                let tt = self.trial_type(a);
                let Ty::Fn(ps, _) = self.resolve(&tt) else { return };
                if !is_path(a) {
                    self.err(
                        Diagnostic::new("MARMOT-E113", span, format!("store this function value in a const before passing it to {name}"))
                            .ts("The expression is evaluated once, before the call.")
                            .hint("Here a function argument runs in place, so the expression would be evaluated for each element.")
                            .fix("const f = ...;  xs.map(f)"),
                    );
                    return;
                }
                (ExprKind::Apply { callee: Box::new(a.clone()), args: Vec::new() }, ps.len())
            }
        };
        if k > n {
            self.err(arity(span, &format!("the function given to {name}"), n, k));
            return;
        }
        let params: Vec<LambdaParam> = (0..n).map(|i| LambdaParam { name: format!("#e{i}"), ty: None, span }).collect();
        let fwd: Vec<Expr> = params.iter().take(k).map(|p| Expr::new(ExprKind::Var(p.name.clone()), span)).collect();
        let call = match call {
            ExprKind::Call { name, targs, .. } => ExprKind::Call { name, args: fwd, targs },
            ExprKind::Apply { callee, .. } => ExprKind::Apply { callee, args: fwd },
            other => other,
        };
        a.kind = ExprKind::Lambda { params, ret: None, body: LambdaBody::Expr(Box::new(Expr::new(call, span))) };
    }

    /// Makes the checked arrow function `e` (of type `t`) a function value: it captures the
    /// enclosing locals it reads, by value.
    pub(crate) fn wrap_fn_value(&mut self, e: &mut Expr, t: Ty) -> Ty {
        let span = e.span;
        // the enclosing locals it reads
        let mut captures = Vec::new();
        for n in crate::closures::free_vars(e) {
            let Some(v) = self.lookup(&n) else { continue };
            if v.kind == VarKind::Global {
                continue;
            }
            if matches!(v.ty, Ty::Cap(_)) {
                self.err(
                    Diagnostic::new("MARMOT-E301", span, format!("a function value cannot capture the capability `{n}`"))
                        .ts("A closure may use any variable around it.")
                        .hint("Capabilities are passed as parameters, so the signature shows the side effects: take it as a parameter of the function type.")
                        .fix(format!("({n}: {}, …) => …", v.ty.show())),
                );
                continue;
            }
            captures.push((n, v.ty.clone()));
        }
        e.ty = t.clone();
        let lambda = std::mem::replace(e, Expr::new(ExprKind::Bool(false), span));
        *e = Expr {
            kind: ExprKind::FnValue { lambda: Box::new(lambda), captures, self_name: None },
            span,
            ty: t.clone(),
        };
        t
    }

    /// A top-level function used as a value: `(a0, …) => f(a0, …)`.
    pub(crate) fn fn_as_value(&mut self, e: &mut Expr, want: Option<&Ty>) -> Ty {
        let span = e.span;
        let ExprKind::Var(name) = &e.kind else { return Ty::Unknown };
        let name = name.clone();
        let Some(sig) = self.fns.get(&name).cloned() else { return Ty::Unknown };
        if !sig.tparams.is_empty() || self.is_method(&name) || name.ends_with(".new") {
            let shown = local_name(&name);
            self.err(
                Diagnostic::new(
                    "MARMOT-E116",
                    span,
                    format!("the generic function `{shown}` cannot be used as a value"),
                )
                .ts("A generic function value keeps its type parameters.")
                .hint("Wrap it in an arrow function with the types it is used with.")
                .fix(format!("(x: int) => {shown}(x)")),
            );
            return Ty::Unknown;
        }
        let params: Vec<LambdaParam> = sig
            .params
            .iter()
            .enumerate()
            .map(|(i, t)| LambdaParam { name: format!("#a{i}"), ty: Some(t.clone()), span })
            .collect();
        let args = params.iter().map(|p| Expr::new(ExprKind::Var(p.name.clone()), span)).collect();
        let call = Expr::new(ExprKind::Call { name, args, targs: Vec::new() }, span);
        e.kind = ExprKind::Lambda { params, ret: Some(sig.ret.clone()), body: LambdaBody::Expr(Box::new(call)) };
        self.value_lambda(e, want)
    }

    /// `f(args)` on a function value.
    pub(crate) fn apply_fn(&mut self, e: &mut Expr) -> Ty {
        let span = e.span;
        let ExprKind::Apply { callee, args } = &mut e.kind else { return Ty::Unknown };
        let ct = self.infer(callee, None);
        match self.resolve(&ct) {
            Ty::Fn(ps, r) => {
                if ps.len() != args.len() {
                    self.err(arity(span, "the function value", ps.len(), args.len()));
                }
                for (a, p) in args.iter_mut().zip(ps.iter()) {
                    if matches!(p, Ty::Cap(_)) {
                        if let ExprKind::Var(_) = a.kind {
                            self.allowed_cap = Some(a.span);
                        }
                    }
                    self.expect(a, p);
                    self.allowed_cap = None;
                }
                for a in args.iter_mut().skip(ps.len()) {
                    self.infer(a, None);
                }
                *r
            }
            Ty::Option(_) | Ty::Null(_) => {
                for a in args.iter_mut() {
                    self.infer(a, None);
                }
                self.err(
                    Diagnostic::new("MARMOT-E206", callee.span, "this function may be undefined")
                        .ts("Calling undefined throws a TypeError.")
                        .hint("Check it first; f?.() does not exist in marmot.")
                        .fix("if (f !== undefined) { f(x); }"),
                );
                Ty::Unknown
            }
            Ty::Unknown => {
                for a in args.iter_mut() {
                    self.infer(a, None);
                }
                Ty::Unknown
            }
            other => {
                for a in args.iter_mut() {
                    self.infer(a, None);
                }
                self.err(Diagnostic::new("MARMOT-E113", callee.span, format!("{} is not a function", other.show())));
                Ty::Unknown
            }
        }
    }

    /// After `const name = (…) => …` whose body names itself: the closure calls itself
    /// directly (not a capture), and that recursion must end like a function's (E405).
    pub(crate) fn self_closure(&mut self, name: &str, value: &mut Expr) {
        let ExprKind::FnValue { lambda, captures, self_name } = &mut value.kind else { return };
        let before = captures.len();
        captures.retain(|(n, _)| n != name);
        if captures.len() == before {
            return;
        }
        *self_name = Some(name.to_string());
        let ExprKind::Lambda { params, ret, body } = &lambda.kind else { return };
        let mut fbody = match body {
            LambdaBody::Block(b) => b.clone(),
            LambdaBody::Expr(x) => vec![Stmt { kind: StmtKind::Return((**x).clone()), span: x.span }],
        };
        crate::closures::calls_to_self(&mut fbody, name, name);
        let def = FnDef {
            name: name.to_string(),
            tparams: Vec::new(),
            exported: false,
            params: params
                .iter()
                .map(|p| Param { name: p.name.clone(), ty: p.ty.clone().unwrap_or(Ty::Unknown), span: p.span })
                .collect(),
            ret: ret.clone().unwrap_or(Ty::Unknown),
            body: fbody,
            external: false,
            span: lambda.span,
        };
        for d in crate::decreases::check(&def, name) {
            self.err(d);
        }
    }
}
