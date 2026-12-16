use super::*;

impl<'s> Lower<'s> {
    /// `<T, U>` of a generic function or alias: plain names only (E116 otherwise).
    pub(crate) fn type_params(&mut self, d: Option<&a::TSTypeParameterDeclaration>) -> Vec<String> {
        let Some(d) = d else { return Vec::new() };
        let mut out: Vec<String> = Vec::new();
        for p in &d.params {
            let name = p.name.name.as_str().to_string();
            // `N extends number` (what TS needs for a size in `Tensor<[N, 784]>`) is the one constraint
            let size_name = matches!(&p.constraint, Some(a::TSType::TSNumberKeyword(_)));
            if (p.constraint.is_some() && !size_name) || p.default.is_some() || p.r#in || p.out || p.r#const {
                self.err(
                    Diagnostic::new("MARMOT-E116", sp(p.span), "type parameters cannot have constraints or defaults")
                        .ts("Constraints and defaults such as T extends Shape, T = string.")
                        .hint("Only plain type parameters without constraints. If you need a shape, take a concrete type.")
                        .fix("function first<T>(items: T[]): Option<T>"),
                );
            }
            if out.contains(&name) {
                self.err(Diagnostic::new(
                    "MARMOT-E214",
                    sp(p.span),
                    format!("type parameter `{name}` is declared twice"),
                ));
                continue;
            }
            out.push(name);
        }
        out
    }

    pub(crate) fn generics(&mut self, span: Span) {
        self.err(
            Diagnostic::new("MARMOT-E116", span, "arrow functions cannot have type parameters")
                .ts("Generic arrow functions such as <T>(x: T) => x.")
                .hint("Generics are only for top-level functions and types.")
                .fix("function id<T>(x: T): T { return x; }"),
        );
    }

    pub(crate) fn binding_name(&mut self, p: &a::BindingPattern) -> Option<(String, Span)> {
        match p {
            a::BindingPattern::BindingIdentifier(id) => Some((id.name.as_str().to_string(), sp(id.span))),
            other => {
                self.err(
                    Diagnostic::new("MARMOT-E114", sp(other.span()), "destructuring declarations are not supported")
                        .ts("Unpacks with const { a, b } = obj;.")
                        .hint("Read fields with a dot. Destructuring works only in for (const [k, v] of m) over a Map.")
                        .fix("const a = obj.a;"),
                );
                None
            }
        }
    }

    pub(crate) fn function(&mut self, f: &a::Function, exported: bool) -> Option<FnDef> {
        let span = sp(f.span);
        let Some(id) = &f.id else {
            self.err(Diagnostic::new("MARMOT-E113", span, "a function needs a name"));
            return None;
        };
        let name = id.name.as_str().to_string();
        self.check_binding_name(&name, sp(id.span));
        if f.generator {
            self.err(
                Diagnostic::new("MARMOT-E109", span, "marmot is TS syntax but has no generators")
                    .ts("function* yields values one by one.")
                    .hint("Build and return an array.")
                    .fix(format!("function {name}(...): T[] {{ ... }}")),
            );
        } else if f.r#async {
            let mut d = async_diag(span, &name);
            if self.src.get(span.start as usize..span.start as usize + 6) == Some("async ") {
                d = d.edit(Edit::new(Span::new(span.start, span.start + 6)));
            }
            self.err(d);
        }
        let tparams = self.type_params(f.type_parameters.as_deref());
        let outer = std::mem::replace(&mut self.tparams, tparams.clone());
        if let Some(t) = &f.this_param {
            self.err(Diagnostic::new("MARMOT-E103", sp(t.span), "`this` parameters do not exist"));
        }
        let params = self.params(&f.params, true);
        let defaults = std::mem::take(&mut self.defaults);
        let saved_outer = match &self.outer_fn {
            Some(_) => None,
            None => Some(self.outer_fn.replace(name.clone())),
        };
        let ret = match &f.return_type {
            Some(t) => self.ret_ty(&t.type_annotation),
            None => {
                self.err(
                    Diagnostic::new("MARMOT-E211", sp(id.span), format!("function `{name}` has no return type"))
                        .ts("A missing return type is inferred.")
                        .hint("Always write the types at function boundaries, so errors show up inside the function.")
                        .fix(format!("function {name}(...): Result<Out, Err> {{ ... }}")),
                );
                Ty::Unknown
            }
        };
        let body = match &f.body {
            Some(b) => {
                let mut body = defaults;
                body.extend(self.block(&b.statements));
                body
            }
            // `declare function`: a C function (checked as such by the checker)
            None if f.declare => Vec::new(),
            None => {
                self.err(Diagnostic::new(
                    "MARMOT-E110",
                    span,
                    "function declarations without a body (overloads) are not supported",
                ));
                Vec::new()
            }
        };
        self.tparams = outer;
        let def = FnDef {
            name,
            tparams,
            exported,
            params: params
                .into_iter()
                .map(|p| Param { name: p.name, ty: p.ty.unwrap_or(Ty::Unknown), span: p.span })
                .collect(),
            ret,
            body,
            external: f.declare,
            span,
        };
        match saved_outer {
            Some(saved) => {
                self.outer_fn = saved;
                Some(self.finish_nested(def))
            }
            None => Some(def),
        }
    }

    /// `const name = (x: T): R => body` as a function.
    pub(crate) fn arrow_fn(
        &mut self,
        name: String,
        f: &a::ArrowFunctionExpression,
        exported: bool,
        span: Span,
    ) -> FnDef {
        if f.r#async {
            self.err(async_diag(sp(f.span), &name));
        }
        let tparams = self.type_params(f.type_parameters.as_deref());
        let outer = std::mem::replace(&mut self.tparams, tparams.clone());
        let params = self.params(&f.params, true);
        let defaults = std::mem::take(&mut self.defaults);
        let ret = match &f.return_type {
            Some(t) => self.ret_ty(&t.type_annotation),
            None => {
                let at = Span::new(f.params.span.end, f.params.span.end);
                self.err(
                    Diagnostic::new("MARMOT-E211", span, format!("function `{name}` has no return type"))
                        .ts("A missing return type is inferred.")
                        .hint("Write the return type after the parameters, as for every function.")
                        .edit(Edit::new(at).t(": ReturnType")),
                );
                Ty::Unknown
            }
        };
        let mut body = defaults;
        match &f.body {
            a::ArrowFunctionBody::FunctionBody(b) => body.extend(self.block(&b.statements)),
            other => {
                if let Some(x) = other.as_expression() {
                    let x = self.value_of(x, &mut body);
                    let xspan = x.span;
                    body.push(Stmt { kind: StmtKind::Return(x), span: xspan });
                }
            }
        }
        self.tparams = outer;
        FnDef {
            name,
            tparams,
            exported,
            params: params
                .into_iter()
                .map(|p| Param { name: p.name, ty: p.ty.unwrap_or(Ty::Unknown), span: p.span })
                .collect(),
            ret,
            body,
            external: false,
            span,
        }
    }

    /// A function declared inside the function being lowered: hoisted to module level as
    /// `outer$name` (calls renamed). It may not use the outer function's variables.
    pub(crate) fn hoist(&mut self, def: FnDef) {
        let Some(outer) = self.outer_fn.clone() else { return };
        let local = def.name.clone();
        let name = format!("{outer}${local}");
        self.nested.push((local, name.clone()));
        self.hoisted.push(FnDef { name, exported: false, ..def });
    }

    /// After lowering top-level function `def`: a function declared inside it that uses the
    /// variables around it (or calls one that does) becomes `const name = (…): R => …` where it
    /// is written (a closure); the others stay hoisted to module level as `outer$name`.
    pub(crate) fn finish_nested(&mut self, mut def: FnDef) -> FnDef {
        let nested = std::mem::take(&mut self.nested);
        if nested.is_empty() {
            return def;
        }
        let mine = |h: &FnDef| nested.iter().any(|(_, n)| *n == h.name);
        let local_of = |hoisted: &str| nested.iter().find(|(_, n)| n == hoisted).map(|(l, _)| l.clone());
        // every name bound in this function, its nested functions and their arrow functions
        let mut tree: BTreeSet<String> = def.params.iter().map(|p| p.name.clone()).collect();
        crate::closures::bound_names(&def.body, &mut tree);
        for h in self.hoisted.iter().filter(|h| mine(h)) {
            tree.extend(h.params.iter().map(|p| p.name.clone()));
            crate::closures::bound_names(&h.body, &mut tree);
        }
        let mut capturing: BTreeSet<String> = BTreeSet::new(); // local names
        loop {
            let mut changed = false;
            for h in self.hoisted.iter_mut().filter(|h| mine(h)) {
                let Some(local) = local_of(&h.name) else { continue };
                if capturing.contains(&local) {
                    continue;
                }
                let mut own: BTreeSet<String> = h.params.iter().map(|p| p.name.clone()).collect();
                crate::closures::bound_names(&h.body, &mut own);
                let mut used = BTreeSet::new();
                walk_exprs(&mut h.body, &mut |e| match &e.kind {
                    ExprKind::Var(n) | ExprKind::Call { name: n, .. } => {
                        used.insert(n.clone());
                    }
                    _ => {}
                });
                if used.iter().any(|n| (tree.contains(n) && !own.contains(n)) || (capturing.contains(n) && *n != local))
                {
                    capturing.insert(local);
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        // the hoisted ones are called (and used as values) by their module-level name
        let renames: Vec<(String, String)> = nested.iter().filter(|(l, _)| !capturing.contains(l)).cloned().collect();
        let rename = |b: &mut Block| {
            walk_exprs(b, &mut |e| match &mut e.kind {
                ExprKind::Call { name, .. } | ExprKind::Var(name) => {
                    if let Some((_, h)) = renames.iter().find(|(l, _)| l == name) {
                        *name = h.clone();
                    }
                }
                _ => {}
            })
        };
        rename(&mut def.body);
        // innermost functions were hoisted first, so their closures exist before they are placed
        let mut made: BTreeMap<String, Stmt> = BTreeMap::new();
        let mut kept = Vec::new();
        for mut h in std::mem::take(&mut self.hoisted) {
            if !mine(&h) {
                kept.push(h);
                continue;
            }
            rename(&mut h.body);
            place_nested(&mut h.body, &made);
            let local = local_of(&h.name).unwrap_or_default();
            if !capturing.contains(&local) {
                kept.push(h);
                continue;
            }
            let params = h
                .params
                .iter()
                .map(|p| LambdaParam { name: p.name.clone(), ty: Some(p.ty.clone()), span: p.span })
                .collect();
            let lambda = Expr::new(
                ExprKind::Lambda { params, ret: Some(h.ret.clone()), body: LambdaBody::Block(h.body) },
                h.span,
            );
            if !h.tparams.is_empty() {
                self.generics(h.span);
            }
            made.insert(
                local.clone(),
                Stmt { kind: StmtKind::Let { name: local, rebindable: false, ty: None, value: lambda }, span: h.span },
            );
        }
        self.hoisted = kept;
        place_nested(&mut def.body, &made);
        def
    }

    /// `require_types`: function declarations need annotations; lambdas may infer them.
    pub(crate) fn params(&mut self, ps: &a::FormalParameters, require_types: bool) -> Vec<LambdaParam> {
        let mut out = Vec::new();
        if let Some(r) = &ps.rest {
            self.err(
                Diagnostic::new("MARMOT-E113", sp(r.span), "rest parameters (...args) are not supported")
                    .hint("Take an array parameter.")
                    .fix("function f(items: string[]): ..."),
            );
        }
        for p in &ps.items {
            let span = sp(p.span);
            let prop = p.accessibility.is_some() || p.readonly;
            if !p.decorators.is_empty() || p.r#override || (prop && !self.param_props) {
                self.err(Diagnostic::new(
                    "MARMOT-E110",
                    span,
                    "parameter modifiers (decorators, accessibility) do not exist",
                ));
            } else if prop && !matches!(p.accessibility, None | Some(a::TSAccessibility::Public)) {
                self.err(class_diag(span, "private and protected do not exist"));
            }
            let (name, nspan) = match &p.pattern {
                a::BindingPattern::BindingIdentifier(id) => (id.name.as_str().to_string(), sp(id.span)),
                // `f({ a, b }: P)`: a parameter `#dN`, unpacked at the top of the body
                other => {
                    let tmp = format!("#d{}", self.chain_n);
                    self.chain_n += 1;
                    let at = sp(other.span());
                    let mut prefix = Vec::new();
                    self.destructure(other, Expr::new(ExprKind::Var(tmp.clone()), at), false, None, at, &mut prefix);
                    self.defaults.extend(prefix);
                    (tmp, at)
                }
            };
            self.check_binding_name(&name, nspan);
            let ty = match &p.type_annotation {
                Some(t) => Some(self.ty(&t.type_annotation)),
                // `x = 10`: the default's type
                None if p.initializer.as_ref().is_some_and(|i| default_ty(i).is_some()) => {
                    p.initializer.as_ref().and_then(|i| default_ty(i))
                }
                None => {
                    if require_types {
                        self.err(
                            Diagnostic::new("MARMOT-E211", nspan, format!("parameter `{name}` has no type"))
                                .hint("Always write the types of function parameters.")
                                .fix(format!("{name}: string")),
                        );
                    }
                    None
                }
            };
            // `x?: T` may be left out (undefined); `x: T = v` too, and the body starts with
            // `const x = #x ?? v;`
            let ty = match (&p.initializer, ty) {
                (Some(init), Some(t)) => {
                    let inner = name.clone();
                    let name = format!("#{inner}");
                    let v = self.expr(init);
                    let vspan = v.span;
                    let lam = Expr::new(
                        ExprKind::Lambda { params: Vec::new(), ret: None, body: LambdaBody::Expr(Box::new(v)) },
                        vspan,
                    );
                    let value = nil(span, "#nil.or", vec![Expr::new(ExprKind::Var(name.clone()), nspan), lam]);
                    self.defaults.push(Stmt {
                        kind: StmtKind::Let { name: inner, rebindable: false, ty: Some(t.clone()), value },
                        span,
                    });
                    out.push(LambdaParam { name, ty: Some(Ty::opt(t)), span: nspan });
                    continue;
                }
                (None, Some(t)) if p.optional && !matches!(t, Ty::Option(_)) => Some(Ty::opt(t)),
                (_, t) => t,
            };
            out.push(LambdaParam { name, ty, span: nspan });
        }
        out
    }

    /// `function (x: T): R { … }` as a value: an arrow function (it has no `this` of its own
    /// in marmot, so `this` inside is refused as outside a class).
    pub(crate) fn fn_expr(&mut self, f: &a::Function) -> Expr {
        let span = sp(f.span);
        if f.r#async {
            self.err(Diagnostic::new("MARMOT-E109", span, "async functions do not exist"));
        }
        if f.generator {
            self.err(unsupported(span, "a generator function"));
        }
        if let Some(id) = &f.id {
            let at = sp(id.span);
            self.err(
                Diagnostic::new("MARMOT-E113", at, "a function expression cannot have a name")
                    .ts("The name is visible inside the function, for recursion.")
                    .hint("Declare it with const and a function type to call it from inside.")
                    .edit(Edit::new(Span::new(at.start - 1, at.end)).t("")),
            );
        }
        if f.type_parameters.is_some() {
            self.generics(span);
        }
        let params = self.params(&f.params, false);
        let prefix = std::mem::take(&mut self.defaults);
        let ret = f.return_type.as_ref().map(|t| self.ret_ty(&t.type_annotation));
        let saved = std::mem::replace(&mut self.this, This::Outside);
        let mut body = prefix;
        if let Some(b) = &f.body {
            body.extend(self.block(&b.statements));
        }
        self.this = saved;
        Expr::new(ExprKind::Lambda { params, ret, body: LambdaBody::Block(body) }, span)
    }

    pub(crate) fn args(&mut self, arguments: &[a::Argument]) -> Vec<Expr> {
        let mut args = Vec::new();
        for arg in arguments {
            match arg {
                a::Argument::SpreadElement(s) => self.err(unsupported(sp(s.span), "spreading arguments (...args)")),
                a::Argument::ArrowFunctionExpression(f) => args.push(self.lambda(f)),
                other => {
                    if let Some(x) = other.as_expression() {
                        args.push(self.expr(x));
                    }
                }
            }
        }
        args
    }

    pub(crate) fn lambda(&mut self, f: &a::ArrowFunctionExpression) -> Expr {
        let span = sp(f.span);
        if f.r#async {
            self.err(Diagnostic::new("MARMOT-E109", span, "async arrow functions do not exist"));
        }
        if f.type_parameters.is_some() {
            self.generics(span);
        }
        let params = self.params(&f.params, false);
        // `({ a, b }) => …`: unpacked at the top of the body
        let prefix = std::mem::take(&mut self.defaults);
        let ret = f.return_type.as_ref().map(|t| self.ret_ty(&t.type_annotation));
        let mut body = match &f.body {
            a::ArrowFunctionBody::FunctionBody(b) => LambdaBody::Block(self.block(&b.statements)),
            other => match other.as_expression() {
                Some(x)
                    if matches!(
                        x.without_parentheses(),
                        a::Expression::UpdateExpression(_) | a::Expression::AssignmentExpression(_)
                    ) =>
                {
                    let mut b = Vec::new();
                    let v = self.value_of(x, &mut b);
                    let vspan = v.span;
                    b.push(Stmt { kind: StmtKind::Return(v), span: vspan });
                    LambdaBody::Block(b)
                }
                Some(x) => LambdaBody::Expr(Box::new(self.expr(x))),
                None => LambdaBody::Block(Vec::new()),
            },
        };
        if !prefix.is_empty() {
            let mut block = prefix;
            match body {
                LambdaBody::Block(b) => block.extend(b),
                LambdaBody::Expr(x) => {
                    let xspan = x.span;
                    block.push(Stmt { kind: StmtKind::Return(*x), span: xspan });
                }
            }
            body = LambdaBody::Block(block);
        }
        Expr::new(ExprKind::Lambda { params, ret, body }, span)
    }
}
