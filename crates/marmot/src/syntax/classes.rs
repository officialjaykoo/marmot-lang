use super::*;

impl<'s> Lower<'s> {
    /// `class P<T> implements I { fields; constructor; methods }` without inheritance:
    /// the fields become the record type `P`, the constructor the function `P.new` returning
    /// such a record, and each method `m` the function `P.m(this: P, …)`.
    pub(crate) fn class(&mut self, c: &a::Class, exported: bool, items: &mut Vec<Item>) {
        let span = sp(c.span);
        let Some(id) = &c.id else {
            self.err(Diagnostic::new("MARMOT-E113", span, "a class needs a name"));
            return;
        };
        let name = id.name.as_str().to_string();
        self.check_binding_name(&name, sp(id.span));
        // `class X extends Error` / `extends OtherError`: an error class
        let parent = match &c.heritage {
            None => None,
            Some(h) => {
                let hspan = sp(h.expression.span());
                if h.type_arguments.is_some() || c.type_parameters.is_some() {
                    self.err(class_diag(span, "an error class has no type parameters"));
                }
                match &h.expression {
                    a::Expression::Identifier(p) => Some((Ty::Named(p.name.as_str().to_string()), hspan)),
                    _ => {
                        self.err(class_diag(hspan, "a class extends only Error or a class that extends Error"));
                        None
                    }
                }
            }
        };
        if c.r#abstract {
            self.err(class_diag(span, "abstract classes do not exist"));
        }
        if c.declare || !c.decorators.is_empty() {
            self.err(Diagnostic::new("MARMOT-E110", span, "`declare` and decorators cannot be used on a class"));
        }
        let tparams = self.type_params(c.type_parameters.as_deref());
        let outer = std::mem::replace(&mut self.tparams, tparams.clone());
        let self_ty = if tparams.is_empty() {
            Ty::Named(name.clone())
        } else {
            Ty::App(name.clone(), tparams.iter().map(|p| Ty::Param(p.clone())).collect())
        };
        let mut implements = Vec::new();
        for i in &c.implements {
            let targs: Vec<Ty> = match &i.type_arguments {
                Some(ta) => ta.params.iter().map(|t| self.ty(t)).collect(),
                None => Vec::new(),
            };
            let iname = self.text(sp(i.expression.span())).to_string();
            implements.push((self.named_ty(&iname, targs, sp(i.span)), sp(i.span)));
        }
        // fields: (name, type, initializer, span)
        let mut fields: Vec<(String, Ty, Option<Expr>, Span)> = Vec::new();
        let mut ctor: Option<&a::Function> = None;
        let mut methods: Vec<(String, &a::Function, Span)> = Vec::new();
        for el in &c.body.body {
            let espan = sp(el.span());
            match el {
                a::ClassElement::PropertyDefinition(p) => {
                    if p.r#static {
                        self.err(class_diag(espan, "static fields do not exist").fix("Use a top-level const."));
                        continue;
                    }
                    if p.r#type == a::PropertyDefinitionType::TSAbstractPropertyDefinition
                        || p.r#override
                        || p.declare
                        || p.definite
                    {
                        self.err(class_diag(espan, "abstract, override, declare and `!` fields do not exist"));
                        continue;
                    }
                    if !matches!(p.accessibility, None | Some(a::TSAccessibility::Public)) {
                        self.err(class_diag(espan, "private and protected do not exist"));
                    }
                    if p.optional {
                        self.err(
                            Diagnostic::new("MARMOT-E101", espan, "optional fields (x?: T) do not exist")
                                .fix("x: Option<string>"),
                        );
                    }
                    if matches!(p.key, a::PropertyKey::PrivateIdentifier(_)) {
                        self.err(class_diag(espan, "#private fields do not exist"));
                        continue;
                    }
                    let Some(fname) = self.prop_key(&p.key) else { continue };
                    let ty = match &p.type_annotation {
                        Some(t) => self.ty(&t.type_annotation),
                        None => {
                            self.err(
                                Diagnostic::new("MARMOT-E211", espan, format!("field `{fname}` has no type"))
                                    .hint("Always write the type of a class field.")
                                    .fix(format!("{fname}: int = 0;")),
                            );
                            Ty::Unknown
                        }
                    };
                    // initializers see no constructor parameters and no `this`
                    let saved =
                        std::mem::replace(&mut self.this, This::Ctor { fields: Vec::new(), assigned: Vec::new() });
                    let init = p.value.as_ref().map(|v| self.expr(v));
                    self.this = saved;
                    fields.push((fname, ty, init, espan));
                }
                a::ClassElement::MethodDefinition(m) => {
                    if m.r#static {
                        self.err(class_diag(espan, "static methods do not exist").fix("Use a top-level function."));
                        continue;
                    }
                    if m.r#type == a::MethodDefinitionType::TSAbstractMethodDefinition || m.r#override {
                        self.err(class_diag(espan, "abstract and override methods do not exist"));
                        continue;
                    }
                    if !matches!(m.accessibility, None | Some(a::TSAccessibility::Public)) {
                        self.err(class_diag(espan, "private and protected do not exist"));
                    }
                    if !m.decorators.is_empty() || m.optional {
                        self.err(Diagnostic::new("MARMOT-E110", espan, "decorators and optional methods do not exist"));
                    }
                    match m.kind {
                        a::MethodDefinitionKind::Get | a::MethodDefinitionKind::Set => self.err(
                            class_diag(espan, "get and set accessors do not exist")
                                .fix("area(): float { ... }  // a plain method"),
                        ),
                        a::MethodDefinitionKind::Constructor => {
                            if ctor.is_some() {
                                self.err(class_diag(espan, "a class has two constructors"));
                            }
                            ctor = Some(&m.value);
                        }
                        a::MethodDefinitionKind::Method => {
                            if matches!(m.key, a::PropertyKey::PrivateIdentifier(_)) {
                                self.err(class_diag(espan, "#private methods do not exist"));
                                continue;
                            }
                            if let Some(mname) = self.prop_key(&m.key) {
                                methods.push((mname, &m.value, espan));
                            }
                        }
                    }
                }
                _ => self.err(class_diag(
                    espan,
                    "static blocks, accessor fields and index signatures do not exist in classes",
                )),
            }
        }
        // constructor parameters marked `readonly`/`public` are fields too
        let mut ctor_params = Vec::new();
        let mut prop_params: Vec<String> = Vec::new();
        if let Some(f) = ctor {
            self.param_props = true;
            ctor_params = self.params(&f.params, true);
            self.no_defaults();
            self.param_props = false;
            for (p, lp) in f.params.items.iter().zip(ctor_params.iter()) {
                if p.accessibility.is_some() || p.readonly {
                    prop_params.push(lp.name.clone());
                    fields.push((lp.name.clone(), lp.ty.clone().unwrap_or(Ty::Unknown), None, lp.span));
                }
            }
            if f.r#async || f.generator {
                self.err(Diagnostic::new("MARMOT-E109", sp(f.span), "async constructors do not exist"));
            }
        }
        // TS field initializers do not see constructor parameters: reject the name clash
        // instead of reading the parameter.
        for (_, _, init, fspan) in &fields {
            let Some(init) = init else { continue };
            let mut free = std::collections::BTreeSet::new();
            crate::check::free_vars(init, &mut free);
            if let Some(p) = ctor_params.iter().find(|p| free.contains(&p.name)) {
                self.err(class_diag(
                    *fspan,
                    &format!("a field initializer uses `{}`, which is also a constructor parameter name", p.name),
                ));
            }
        }
        let mut seen: Vec<&str> = Vec::new();
        for (f, _, _, fspan) in &fields {
            if seen.contains(&f.as_str()) {
                self.err(Diagnostic::new("MARMOT-E214", *fspan, format!("field `{f}` is declared twice")));
            }
            seen.push(f);
        }
        for (m, _, mspan) in &methods {
            if seen.contains(&m.as_str()) || m == "new" {
                self.err(
                    Diagnostic::new(
                        "MARMOT-E214",
                        *mspan,
                        format!("method name `{m}` clashes with a field or another method"),
                    )
                    .hint("`new` calls the constructor and cannot be a method name."),
                );
            }
            seen.push(m);
        }
        let field_names: Vec<String> = fields.iter().map(|f| f.0.clone()).collect();
        items.push(Item::Type(TypeDef {
            name: name.clone(),
            params: tparams.clone(),
            exported,
            ty: Ty::record(fields.iter().map(|(n, t, _, _)| (n.clone(), t.clone())).collect()),
            class: Some(ClassInfo { implements, parent: parent.clone() }),
            extends: Vec::new(),
            members: Vec::new(),
            span,
        }));

        // constructor: field initializers, parameter properties, then the body
        let mut body: Block = Vec::new();
        let mut assigned: Vec<String> = Vec::new();
        let set = |body: &mut Block, f: &str, ty: &Ty, value: Expr, span: Span| {
            body.push(Stmt {
                kind: StmtKind::Let { name: format!("this.{f}"), rebindable: false, ty: Some(ty.clone()), value },
                span,
            });
        };
        for (f, ty, init, fspan) in &fields {
            if let Some(v) = init {
                set(&mut body, f, ty, v.clone(), *fspan);
                assigned.push(f.clone());
            } else if prop_params.contains(f) {
                set(&mut body, f, ty, Expr::new(ExprKind::Var(f.clone()), *fspan), *fspan);
                assigned.push(f.clone());
            }
        }
        let mut parent_sets: Vec<(String, Span)> = Vec::new();
        let super_call = |name: &str, args: Vec<Expr>, at: Span| Stmt {
            kind: StmtKind::Let {
                name: SUPER.into(),
                rebindable: false,
                ty: None,
                value: Expr::new(ExprKind::Call { name: name.into(), args, targs: Vec::new() }, at),
            },
            span: at,
        };
        if parent.is_some() && ctor.is_none() {
            body.insert(0, super_call(SUPER_DEFAULT, Vec::new(), span));
        }
        if let Some(f) = ctor {
            let saved = std::mem::replace(&mut self.this, This::Ctor { fields: field_names.clone(), assigned });
            let stmts = f.body.as_ref().map(|b| &b.statements[..]).unwrap_or(&[]);
            let mut stmts = stmts.iter().peekable();
            if parent.is_some() {
                // `super(message)` first (TS: before `this` is used)
                let first = stmts.peek().and_then(|st| match st {
                    Statement::ExpressionStatement(es) => match &es.expression {
                        a::Expression::CallExpression(call) if matches!(call.callee, a::Expression::Super(_)) => {
                            Some((call, sp(st.span())))
                        }
                        _ => None,
                    },
                    _ => None,
                });
                match first {
                    Some((call, at)) => {
                        let args = self.args(&call.arguments);
                        body.insert(0, super_call(SUPER, args, at));
                        stmts.next();
                    }
                    None => self.err(
                        class_diag(sp(f.span), "the constructor of an error class starts with super(…)")
                            .fix("constructor(message: string) { super(message); this.name = \"MyError\"; }"),
                    ),
                }
            }
            for st in stmts {
                let sspan = sp(st.span());
                if let Statement::ExpressionStatement(es) = st {
                    if let a::Expression::AssignmentExpression(asg) = &es.expression {
                        if let a::AssignmentTarget::StaticMemberExpression(m) = &asg.left {
                            if matches!(m.object, a::Expression::ThisExpression(_))
                                && asg.operator == AssignmentOperator::Assign
                            {
                                let fname = m.property.name.as_str().to_string();
                                let value = self.expr(&asg.right);
                                let This::Ctor { assigned, .. } = &mut self.this else { unreachable!() };
                                let again = assigned.contains(&fname);
                                assigned.push(fname.clone());
                                match fields.iter().find(|x| x.0 == fname) {
                                    _ if again => self.err(
                                        Diagnostic::new("MARMOT-E106", sspan, format!("field `{fname}` is set twice"))
                                            .hint("Set each field once in the constructor."),
                                    ),
                                    // a field of the parent (`this.name = "MyError"`)
                                    None if parent.is_some() => {
                                        body.push(Stmt {
                                            kind: StmtKind::Let {
                                                name: format!("this.{fname}"),
                                                rebindable: false,
                                                ty: None,
                                                value,
                                            },
                                            span: sspan,
                                        });
                                        parent_sets.push((fname, sspan));
                                    }
                                    None => self.err(
                                        Diagnostic::new(
                                            "MARMOT-E201",
                                            sspan,
                                            format!("field `{fname}` is not declared in this class"),
                                        )
                                        .ts("A constructor adds new fields to this.")
                                        .hint("Declare every field with its type in the class body.")
                                        .fix(format!("{fname}: string;")),
                                    ),
                                    Some((_, ty, _, _)) => set(&mut body, &fname, &ty.clone(), value, sspan),
                                }
                                continue;
                            }
                        }
                    }
                }
                if let Statement::ReturnStatement(_) = st {
                    self.err(class_diag(sspan, "`return` is not allowed in a constructor"));
                    continue;
                }
                self.stmt(st, &mut body);
            }
            if body.iter().any(stmt_returns) {
                self.err(class_diag(sp(f.span), "`return` is not allowed in a constructor"));
            }
            let done = std::mem::replace(&mut self.this, saved);
            if let This::Ctor { assigned: a, .. } = done {
                assigned = a;
            } else {
                assigned = Vec::new();
            }
        }
        for (f, _, _, fspan) in &fields {
            if !assigned.contains(f) {
                self.err(
                    Diagnostic::new("MARMOT-E119", *fspan, format!("field `{f}` is not set in the constructor"))
                        .ts("A field that is never set is undefined.")
                        .hint("Give every field an initializer or set it in the constructor with this.field = value;.")
                        .fix(format!("this.{f} = ...;")),
                );
            }
        }
        let rec = fields
            .iter()
            .map(|(f, _, _, fspan)| (f, fspan))
            .chain(parent_sets.iter().map(|(f, s)| (f, s)))
            .map(|(f, fspan)| RecField::Field(f.clone(), Expr::new(ExprKind::Var(format!("this.{f}")), *fspan)))
            .collect();
        if parent.is_some() {
            for (m, _, mspan) in &methods {
                self.err(
                    class_diag(*mspan, &format!("an error class has no methods (`{m}`)"))
                        .hint("Write a function that takes the error.")
                        .fix(format!("function {m}(e: {name}): … {{ … }}")),
                );
            }
        }
        let end = Span::new(span.end.saturating_sub(1), span.end);
        body.push(Stmt { kind: StmtKind::Return(Expr::new(ExprKind::Record(rec), end)), span: end });
        let ctor_span = ctor.map(|f| sp(f.span)).unwrap_or(span);
        items.push(Item::Fn(FnDef {
            name: member_name(&name, "new"),
            tparams: tparams.clone(),
            exported,
            params: ctor_params
                .into_iter()
                .map(|p| Param { name: p.name, ty: p.ty.unwrap_or(Ty::Unknown), span: p.span })
                .collect(),
            ret: self_ty.clone(),
            body,
            external: false,
            span: ctor_span,
        }));

        // methods
        for (mname, f, mspan) in methods {
            if f.r#async || f.generator {
                self.err(Diagnostic::new("MARMOT-E109", mspan, "async methods and generators do not exist"));
            }
            let own = self.type_params(f.type_parameters.as_deref());
            let mut all = tparams.clone();
            for p in own {
                if all.contains(&p) {
                    self.err(Diagnostic::new(
                        "MARMOT-E214",
                        mspan,
                        format!("type parameter `{p}` is also a type parameter of the class"),
                    ));
                } else {
                    all.push(p);
                }
            }
            let outer_m = std::mem::replace(&mut self.tparams, all.clone());
            let params = self.params(&f.params, true);
            let defaults = std::mem::take(&mut self.defaults);
            let ret = match &f.return_type {
                Some(t) => self.ret_ty(&t.type_annotation),
                None => {
                    self.err(
                        Diagnostic::new("MARMOT-E211", mspan, format!("method `{mname}` has no return type"))
                            .hint("Always write the types at method boundaries.")
                            .fix(format!("{mname}(...): int {{ ... }}")),
                    );
                    Ty::Unknown
                }
            };
            let saved = std::mem::replace(&mut self.this, This::Method);
            let mut body = defaults;
            body.extend(f.body.as_ref().map(|b| self.block(&b.statements)).unwrap_or_default());
            self.this = saved;
            self.tparams = outer_m;
            let mut ps = vec![Param { name: "this".into(), ty: self_ty.clone(), span: mspan }];
            ps.extend(params.into_iter().map(|p| Param {
                name: p.name,
                ty: p.ty.unwrap_or(Ty::Unknown),
                span: p.span,
            }));
            items.push(Item::Fn(FnDef {
                name: member_name(&name, &mname),
                tparams: all,
                exported,
                params: ps,
                ret,
                body,
                external: false,
                span: mspan,
            }));
        }
        self.tparams = outer;
    }
}
