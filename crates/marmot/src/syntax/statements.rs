use super::*;

impl<'s> Lower<'s> {
    // ---------- statements ----------

    pub(crate) fn block(&mut self, stmts: &[Statement]) -> Block {
        let mut out = Vec::new();
        for s in stmts {
            self.stmt(s, &mut out);
        }
        out
    }

    pub(crate) fn body(&mut self, s: &Statement) -> Block {
        match s {
            Statement::BlockStatement(b) => self.block(&b.body),
            other => {
                let mut out = Vec::new();
                self.stmt(other, &mut out);
                out
            }
        }
    }

    pub(crate) fn stmt(&mut self, s: &Statement, out: &mut Block) {
        let span = sp(s.span());
        let push = |out: &mut Block, kind: StmtKind| out.push(Stmt { kind, span });
        match s {
            Statement::VariableDeclaration(v) => self.var_decl(v, out),
            Statement::ExpressionStatement(es) => self.expr_stmt(&es.expression, span, out),
            Statement::IfStatement(i) => {
                let cond = self.expr(&i.test);
                let then = self.body(&i.consequent);
                let els = i.alternate.as_ref().map(|e| self.body(e));
                push(out, StmtKind::If { cond, then, els });
            }
            Statement::SwitchStatement(sw) => {
                let kind = self.switch(sw);
                push(out, kind);
            }
            Statement::ForOfStatement(f) => {
                if f.r#await {
                    self.err(Diagnostic::new("MARMOT-E109", span, "`for await` does not exist"));
                }
                let pat = self.for_of_pat(&f.left);
                let prefix = std::mem::take(&mut self.loop_prefix);
                let iter = self.expr(&f.right);
                let mut body = prefix;
                body.extend(self.body(&f.body));
                if let Some(pat) = pat {
                    push(out, StmtKind::ForOf { pat, iter, body });
                }
            }
            Statement::ForStatement(f) => {
                if let Some(kind) = self.for_range(f, span) {
                    push(out, kind);
                }
            }
            Statement::ForInStatement(_) => self.err(
                Diagnostic::new("MARMOT-E402", span, "`for...in` does not exist")
                    .ts("for (const key in obj) loops over object keys.")
                    .hint("Loop over a Map with for (const [k, v] of m) and over an array with for (const x of items).")
                    .fix("for (const key of map.keys(m)) { ... }"),
            ),
            Statement::WhileStatement(w) => {
                let cond = self.expr(&w.test);
                let body = self.body(&w.body);
                push(out, StmtKind::While { cond, body, do_while: false });
            }
            Statement::DoWhileStatement(w) => {
                let body = self.body(&w.body);
                let cond = self.expr(&w.test);
                push(out, StmtKind::While { cond, body, do_while: true });
            }
            Statement::ReturnStatement(r) => match &r.argument {
                Some(e) => {
                    let e = self.value_of(e, out);
                    push(out, StmtKind::Return(e));
                }
                // `return;` returns undefined (a `void` function)
                None => push(out, StmtKind::Return(nil(span, "#nil.undefined", Vec::new()))),
            },
            Statement::BreakStatement(b) => {
                if b.label.is_some() {
                    self.err(Diagnostic::new("MARMOT-E114", span, "labeled `break` is not supported"));
                }
                push(out, StmtKind::Break);
            }
            Statement::ContinueStatement(c) => {
                if c.label.is_some() {
                    self.err(Diagnostic::new("MARMOT-E114", span, "labeled `continue` is not supported"));
                }
                push(out, StmtKind::Continue);
            }
            Statement::ThrowStatement(t) => {
                let v = self.expr(&t.argument);
                push(out, StmtKind::Throw(v));
            }
            Statement::TryStatement(t) => self.try_stmt(t, span, out),
            Statement::BlockStatement(b) => self.err(
                Diagnostic::new("MARMOT-E114", sp(b.span), "standalone blocks { } are not supported")
                    .hint("Blocks belong only to if, for, switch and function bodies.")
                    .fix("Remove the braces or split the code into a function."),
            ),
            Statement::EmptyStatement(_) => {}
            Statement::LabeledStatement(_) => self.err(unsupported(span, "a label (label:)")),
            Statement::WithStatement(_) => self.err(unsupported(span, "with")),
            Statement::DebuggerStatement(_) => self.err(unsupported(span, "debugger")),
            Statement::FunctionDeclaration(f) if self.outer_fn.is_some() && self.this == This::Outside => {
                if let Some(def) = self.function(f, false) {
                    let local = def.name.clone();
                    self.hoist(def);
                    push(out, StmtKind::Expr(nil(span, FN_DECL, vec![Expr::new(ExprKind::Str(local), span)])));
                }
            }
            Statement::FunctionDeclaration(_) => self.err(
                Diagnostic::new("MARMOT-E113", span, "functions cannot be declared here")
                    .hint("Functions go at module top level or directly inside a top-level function.")
                    .fix("Move this function to module top level."),
            ),
            Statement::ClassDeclaration(_) => self.err(
                Diagnostic::new("MARMOT-E119", span, "classes go only at module top level")
                    .fix("Move this class to module top level."),
            ),
            Statement::TSInterfaceDeclaration(_) => self.err(
                Diagnostic::new("MARMOT-E114", span, "interfaces go only at module top level")
                    .fix("Write a type alias at module top level."),
            ),
            Statement::TSTypeAliasDeclaration(_) => self.err(
                Diagnostic::new("MARMOT-E114", span, "type declarations go only at module top level")
                    .fix("Move this type to module top level."),
            ),
            _ => self.err(unsupported(span, "this statement")),
        }
    }

    pub(crate) fn var_decl(&mut self, v: &a::VariableDeclaration, out: &mut Block) {
        let rebindable = match v.kind {
            a::VariableDeclarationKind::Const => false,
            a::VariableDeclarationKind::Let => true,
            a::VariableDeclarationKind::Var => {
                self.err(
                    Diagnostic::new("MARMOT-E112", sp(v.span), "`var` does not exist in marmot")
                        .ts("var is visible in the whole function.")
                        .hint("Use const for a value that never changes, let for one that is reassigned.")
                        .edit(Edit::new(Span::new(v.span.start, v.span.start + 3)).t("let")),
                );
                true
            }
            _ => {
                self.err(unsupported(sp(v.span), "using"));
                return;
            }
        };
        for d in &v.declarations {
            // `const f = (x: T): R => …` inside a function: a hoisted function
            if let (
                Some(a::Expression::ArrowFunctionExpression(f)),
                a::BindingPattern::BindingIdentifier(id),
                false,
                true,
            ) = (&d.init, &d.id, rebindable, self.outer_fn.is_some() && self.this == This::Outside)
            {
                if f.type_parameters.is_none() {
                    let name = id.name.as_str().to_string();
                    self.check_binding_name(&name, sp(id.span));
                    let ty = d.type_annotation.as_ref().map(|t| self.ty(&t.type_annotation));
                    let value = self.lambda(f);
                    out.push(Stmt { kind: StmtKind::Let { name, rebindable, ty, value }, span: sp(d.span) });
                    continue;
                }
                let name = id.name.as_str().to_string();
                self.check_binding_name(&name, sp(id.span));
                let def = self.arrow_fn(name, f, false, sp(d.span));
                self.hoist(def);
                continue;
            }
            // `const { a, b } = e;` / `const [x, y] = e;`
            if !matches!(d.id, a::BindingPattern::BindingIdentifier(_)) {
                let ty = d.type_annotation.as_ref().map(|t| self.ty(&t.type_annotation));
                match &d.init {
                    Some(init) => {
                        let value = self.expr(init);
                        self.destructure(&d.id, value, rebindable, ty, sp(d.span), out);
                    }
                    None => self.err(Diagnostic::new("MARMOT-E101", sp(d.span), "destructuring without a value")),
                }
                continue;
            }
            let Some((name, nspan)) = self.binding_name(&d.id) else { continue };
            self.check_binding_name(&name, nspan);
            let ty = d.type_annotation.as_ref().map(|t| self.ty(&t.type_annotation));
            let Some(init) = &d.init else {
                self.err(
                    Diagnostic::new("MARMOT-E101", sp(d.span), format!("`{name}` has no initial value"))
                        .ts("let x; starts as undefined.")
                        .hint("Give every variable a value when it is declared.")
                        .fix(format!("let {name} = 0;")),
                );
                continue;
            };
            let value = self.value_of(init, out);
            out.push(Stmt { kind: StmtKind::Let { name, rebindable, ty, value }, span: sp(d.span) });
        }
    }

    /// The value of `e` where statements may go before it (a `return`, an initializer, an
    /// arrow function's body): `x++` is `const #old = x; x = x + 1;` and then `#old`, `++x`
    /// is `x = x + 1;` and then `x`, and `x += v` is `x = x + v;` and then `x`, as TS
    /// evaluates them.
    pub(crate) fn value_of(&mut self, e: &a::Expression, out: &mut Block) -> Expr {
        match e.without_parentheses() {
            a::Expression::UpdateExpression(u) => {
                let a::SimpleAssignmentTarget::AssignmentTargetIdentifier(id) = &u.argument else {
                    return self.expr(e);
                };
                let span = sp(u.span);
                let name = id.name.as_str().to_string();
                let var = |n: &str| Expr::new(ExprKind::Var(n.to_string()), span);
                let mut result = var(&name);
                if !u.prefix {
                    let old = format!("#old{}", span.start);
                    out.push(Stmt {
                        kind: StmtKind::Let { name: old.clone(), rebindable: false, ty: None, value: var(&name) },
                        span,
                    });
                    result = var(&old);
                }
                let op = if u.operator == UpdateOperator::Increment { BinOp::Add } else { BinOp::Sub };
                let target = Target::Var(name, sp(id.span));
                if let Some(st) = self.assign_to(target, Some(CompOp::Bin(op)), Expr::new(ExprKind::Int(1), span), span)
                {
                    out.push(st);
                }
                result
            }
            a::Expression::AssignmentExpression(asg)
                if matches!(&asg.left, a::AssignmentTarget::AssignmentTargetIdentifier(_)) =>
            {
                let a::AssignmentTarget::AssignmentTargetIdentifier(id) = &asg.left else { return self.expr(e) };
                let span = sp(asg.span);
                let name = id.name.as_str().to_string();
                self.expr_stmt(e.without_parentheses(), span, out);
                Expr::new(ExprKind::Var(name), sp(id.span))
            }
            _ => self.expr(e),
        }
    }

    pub(crate) fn expr_stmt(&mut self, e: &a::Expression, span: Span, out: &mut Block) {
        match e {
            // `[a, b] = [b, a]`: every value is read first, then assigned
            a::Expression::AssignmentExpression(asg)
                if asg.operator == AssignmentOperator::Assign
                    && matches!(&asg.left, a::AssignmentTarget::ArrayAssignmentTarget(t)
                        if t.rest.is_none()
                            && matches!(&asg.right, a::Expression::ArrayExpression(r) if r.elements.len() == t.elements.len())) =>
            {
                let (a::AssignmentTarget::ArrayAssignmentTarget(t), a::Expression::ArrayExpression(r)) =
                    (&asg.left, &asg.right)
                else {
                    return;
                };
                let mut temps = Vec::new();
                for el in &r.elements {
                    let Some(x) = el.as_expression() else {
                        self.err(unsupported(sp(el.span()), "this element"));
                        return;
                    };
                    let tmp = format!("#d{}", self.chain_n);
                    self.chain_n += 1;
                    let value = self.expr(x);
                    out.push(Stmt {
                        kind: StmtKind::Let { name: tmp.clone(), rebindable: false, ty: None, value },
                        span,
                    });
                    temps.push(tmp);
                }
                for (el, tmp) in t.elements.iter().zip(temps) {
                    let Some(target) = el.as_assignment_target() else {
                        self.err(unsupported(sp(el.span()), "this assignment target"));
                        continue;
                    };
                    let Some(target) = self.assign_target(target) else { continue };
                    if let Some(st) = self.assign_to(target, None, Expr::new(ExprKind::Var(tmp), span), span) {
                        out.push(st);
                    }
                }
            }
            a::Expression::AssignmentExpression(asg) => {
                let Some(target) = self.assign_target(&asg.left) else {
                    // `q.p.x = v`: one level up, `q.p = { ...q.p, x: v }` (repeat for deeper paths)
                    if let (AssignmentOperator::Assign, a::AssignmentTarget::StaticMemberExpression(m)) =
                        (asg.operator, &asg.left)
                    {
                        if let a::Expression::StaticMemberExpression(inner) = &m.object {
                            let left = sp(asg.left.span());
                            let outer = sp(inner.span);
                            if let Some(d) = self.diags.last_mut().filter(|d| d.code == "MARMOT-E106" && d.span == left)
                            {
                                let e = Edit::new(sp(asg.span))
                                    .s(outer)
                                    .t(" = { ...")
                                    .s(outer)
                                    .t(format!(", {}: ", m.property.name))
                                    .s(sp(asg.right.span()))
                                    .t(" }")
                                    .changing_ts("it builds a new inner record, so other places holding the old one no longer change (as always in marmot)");
                                d.edit = Some(e);
                            }
                        }
                    }
                    return;
                };
                let rhs = self.expr(&asg.right);
                let op = match asg.operator {
                    AssignmentOperator::Assign => None,
                    AssignmentOperator::Addition => Some(CompOp::Bin(BinOp::Add)),
                    AssignmentOperator::Subtraction => Some(CompOp::Bin(BinOp::Sub)),
                    AssignmentOperator::Multiplication => Some(CompOp::Bin(BinOp::Mul)),
                    AssignmentOperator::Remainder => Some(CompOp::Bin(BinOp::Rem)),
                    AssignmentOperator::Division => Some(CompOp::Bin(BinOp::Div)),
                    AssignmentOperator::LogicalAnd => Some(CompOp::Bin(BinOp::And)),
                    AssignmentOperator::LogicalOr => Some(CompOp::Bin(BinOp::Or)),
                    AssignmentOperator::LogicalNullish => Some(CompOp::Nullish),
                    AssignmentOperator::Exponential => Some(CompOp::Std("Math.pow")),
                    AssignmentOperator::BitwiseAnd => Some(CompOp::Std("#bit.and")),
                    AssignmentOperator::BitwiseOR => Some(CompOp::Std("#bit.or")),
                    AssignmentOperator::BitwiseXOR => Some(CompOp::Std("#bit.xor")),
                    AssignmentOperator::ShiftLeft => Some(CompOp::Std("#bit.shl")),
                    AssignmentOperator::ShiftRight => Some(CompOp::Std("#bit.shr")),
                    AssignmentOperator::ShiftRightZeroFill => Some(CompOp::Std("#bit.ushr")),
                };
                if let Some(st) = self.assign_to(target, op, rhs, span) {
                    out.push(st);
                }
            }
            a::Expression::UpdateExpression(u) => {
                let Some(target) = self.simple_target(&u.argument) else { return };
                let op = if u.operator == UpdateOperator::Increment { BinOp::Add } else { BinOp::Sub };
                if let Some(st) = self.assign_to(target, Some(CompOp::Bin(op)), Expr::new(ExprKind::Int(1), span), span)
                {
                    out.push(st);
                }
            }
            other => {
                let e = self.expr(other);
                out.push(Stmt { kind: StmtKind::Expr(e), span });
            }
        }
    }

    pub(crate) fn mutation_diag(&self, span: Span) -> Diagnostic {
        Diagnostic::new("MARMOT-E106", span, "this value cannot be changed here")
            .ts("obj.field = x; and arr[i] = x; change the value in place.")
            .hint("Build a new, changed value. A local variable can be rebound with let.")
            .fix("const updated = { ...note, title: \"new title\" };")
    }

    /// `name = v` / `name op= v`, or a change in place of a local: `p.f = v` becomes
    /// `p = { ...p, f: v }` and `xs[i] = v` becomes `xs = #arr.assign(xs, i, v)`, marked as
    /// mutations (the checker allows them on locals only; `mutation.rs` keeps them TS-equal).
    pub(crate) fn assign_to(&mut self, target: Target, op: Option<CompOp>, rhs: Expr, span: Span) -> Option<Stmt> {
        let var = |n: &str, at: Span| Expr::new(ExprKind::Var(n.to_string()), at);
        let with_op = |old: Expr, rhs: Expr| {
            // the old value is not written out (`x += v`): its span covers the statement, so
            // the checker does not offer edits built from the operands' source
            let old = Expr { span, ..old };
            match op {
                None => rhs,
                Some(CompOp::Bin(op)) => Expr::new(ExprKind::Binary(op, Box::new(old), Box::new(rhs)), span),
                Some(CompOp::Std(f)) => nil(span, f, vec![old, rhs]),
                // `x ??= v` is `x = x ?? v`
                Some(CompOp::Nullish) => {
                    let rspan = rhs.span;
                    let lam = Expr::new(
                        ExprKind::Lambda { params: Vec::new(), ret: None, body: LambdaBody::Expr(Box::new(rhs)) },
                        rspan,
                    );
                    nil(span, "#nil.or", vec![old, lam])
                }
            }
        };
        let (name, value, mutation) = match target {
            Target::Var(name, at) => {
                let value = with_op(var(&name, at), rhs);
                (name, value, false)
            }
            Target::Field(root, at, field) => {
                let old = Expr::new(ExprKind::Field(Box::new(var(&root, at)), field.clone()), span);
                let value = with_op(old, rhs);
                let rec = ExprKind::Record(vec![RecField::Spread(var(&root, at)), RecField::Field(field, value)]);
                (root, Expr::new(rec, span), true)
            }
            Target::Index(root, at, index) => {
                if op.is_some() {
                    self.err(
                        Diagnostic::new("MARMOT-E106", span, "`xs[i] += …` and `xs[i]++` are not supported")
                            .ts("If xs[i] is undefined, NaN is stored.")
                            .hint("Reading xs[i] gives an Option. Unwrap the value you read and store it with xs[i] = newValue;.")
                            .fix("xs[i] = unwrapOr(xs[i], 0) + 1;"),
                    );
                    return None;
                }
                let call = ExprKind::StdCall {
                    name: "#arr.assign".into(),
                    args: vec![var(&root, at), index, rhs],
                    targs: Vec::new(),
                };
                (root, Expr::new(call, span), true)
            }
        };
        Some(Stmt { kind: StmtKind::Assign { name, value, mutation }, span })
    }

    /// `p.f` / `xs[i]` on a plain name; deeper paths are refused with the one-level rewrite.
    pub(crate) fn member_target(
        &mut self,
        object: &a::Expression,
        field: Option<&str>,
        index: Option<&a::Expression>,
        span: Span,
    ) -> Option<Target> {
        match object {
            a::Expression::Identifier(id) => {
                let (root, at) = (id.name.as_str().to_string(), sp(id.span));
                match (field, index) {
                    (Some(f), _) => Some(Target::Field(root, at, f.to_string())),
                    (_, Some(i)) => Some(Target::Index(root, at, self.expr(i))),
                    _ => None,
                }
            }
            a::Expression::StaticMemberExpression(inner) if field.is_some() => {
                let outer = self.text(sp(inner.span)).to_string();
                let f = field.unwrap_or_default();
                self.err(
                    Diagnostic::new(
                        "MARMOT-E106",
                        span,
                        format!("cannot change a value two levels down (`{outer}.{f} = …`)"),
                    )
                    .ts("Changes the inner object in place (everything else holding that object changes too).")
                    .hint("Change one level at a time: set the outer field to a changed copy of the inner record.")
                    .fix(format!("{outer} = {{ ...{outer}, {f}: … }};")),
                );
                None
            }
            _ => {
                let d = self.mutation_diag(span);
                self.err(d);
                None
            }
        }
    }

    pub(crate) fn assign_target(&mut self, t: &a::AssignmentTarget) -> Option<Target> {
        match t {
            a::AssignmentTarget::AssignmentTargetIdentifier(id) => {
                Some(Target::Var(id.name.as_str().to_string(), sp(id.span)))
            }
            a::AssignmentTarget::StaticMemberExpression(m)
                if matches!(m.object, a::Expression::ThisExpression(_)) && self.this != This::Outside =>
            {
                let d = if self.this == This::Method {
                    Diagnostic::new("MARMOT-E106", sp(t.span()), "class fields are read-only")
                        .ts("A method changes a field in place with this.a = x;.")
                        .hint("Return the changed value as a new instance.")
                        .fix("return new Counter(this.count + 1);")
                } else {
                    Diagnostic::new(
                        "MARMOT-E119",
                        sp(t.span()),
                        "`this.field = value;` may appear only at the top level of the constructor body, once per field",
                    )
                    .hint("If the value depends on a condition, set it once with a conditional expression.")
                    .fix("this.label = ok ? \"yes\" : \"no\";")
                };
                self.err(d);
                None
            }
            a::AssignmentTarget::StaticMemberExpression(m) => {
                self.member_target(&m.object, Some(m.property.name.as_str()), None, sp(t.span()))
            }
            a::AssignmentTarget::ComputedMemberExpression(m) => {
                self.member_target(&m.object, None, Some(&m.expression), sp(t.span()))
            }
            a::AssignmentTarget::PrivateFieldExpression(_) => {
                let d = self.mutation_diag(sp(t.span()));
                self.err(d);
                None
            }
            other => {
                self.err(unsupported(sp(other.span()), "this assignment target"));
                None
            }
        }
    }

    pub(crate) fn simple_target(&mut self, t: &a::SimpleAssignmentTarget) -> Option<Target> {
        match t {
            a::SimpleAssignmentTarget::AssignmentTargetIdentifier(id) => {
                Some(Target::Var(id.name.as_str().to_string(), sp(id.span)))
            }
            a::SimpleAssignmentTarget::StaticMemberExpression(m)
                if !matches!(m.object, a::Expression::ThisExpression(_)) =>
            {
                self.member_target(&m.object, Some(m.property.name.as_str()), None, sp(t.span()))
            }
            a::SimpleAssignmentTarget::ComputedMemberExpression(m) => {
                self.member_target(&m.object, None, Some(&m.expression), sp(t.span()))
            }
            other => {
                let d = self.mutation_diag(sp(other.span()));
                self.err(d);
                None
            }
        }
    }

    /// `pat = value` as `const` statements: `const #d0 = value; const a = #d0.a; …` (array
    /// patterns read `#d0[i]`; `{ a = 1 }` reads `#d0.a ?? 1`).
    pub(crate) fn destructure(
        &mut self,
        pat: &a::BindingPattern,
        value: Expr,
        rebindable: bool,
        ty: Option<Ty>,
        span: Span,
        out: &mut Block,
    ) {
        let let_ = |name: String, ty: Option<Ty>, value: Expr, rebindable: bool| Stmt {
            kind: StmtKind::Let { name, rebindable, ty, value },
            span,
        };
        match pat {
            a::BindingPattern::BindingIdentifier(id) => {
                let name = id.name.as_str().to_string();
                self.check_binding_name(&name, sp(id.span));
                out.push(let_(name, ty, value, rebindable));
            }
            a::BindingPattern::AssignmentPattern(ap) => {
                let d = self.expr(&ap.right);
                let dspan = d.span;
                let lam = Expr::new(
                    ExprKind::Lambda { params: Vec::new(), ret: None, body: LambdaBody::Expr(Box::new(d)) },
                    dspan,
                );
                let v = nil(value.span, "#nil.or", vec![value, lam]);
                self.destructure(&ap.left, v, rebindable, ty, span, out);
            }
            a::BindingPattern::ObjectPattern(op) => {
                if let Some(r) = &op.rest {
                    self.err(unsupported(sp(r.span), "a rest element in destructuring"));
                }
                let tmp = format!("#d{}", self.chain_n);
                self.chain_n += 1;
                let vspan = value.span;
                out.push(let_(tmp.clone(), ty, value, false));
                for p in &op.properties {
                    let Some(key) = self.prop_key(&p.key) else { continue };
                    let field = Expr::new(
                        ExprKind::Field(Box::new(Expr::new(ExprKind::Var(tmp.clone()), vspan)), key),
                        sp(p.span),
                    );
                    self.destructure(&p.value, field, rebindable, None, span, out);
                }
            }
            a::BindingPattern::ArrayPattern(ap) => {
                if let Some(r) = &ap.rest {
                    self.err(unsupported(sp(r.span), "a rest element in destructuring"));
                }
                let tmp = format!("#d{}", self.chain_n);
                self.chain_n += 1;
                let vspan = value.span;
                out.push(let_(tmp.clone(), ty, value, false));
                for (i, el) in ap.elements.iter().enumerate() {
                    let Some(p) = el.as_binding_pattern() else { continue };
                    let at = sp(p.span());
                    let item = Expr::new(
                        ExprKind::Index(
                            Box::new(Expr::new(ExprKind::Var(tmp.clone()), vspan)),
                            Box::new(Expr::new(ExprKind::Int(i as i64), at)),
                        ),
                        at,
                    );
                    self.destructure(p, item, rebindable, None, span, out);
                }
            }
        }
    }

    pub(crate) fn for_of_pat(&mut self, left: &a::ForStatementLeft) -> Option<ForPat> {
        let a::ForStatementLeft::VariableDeclaration(v) = left else {
            self.err(unsupported(sp(left.span()), "a for...of variable without a declaration"));
            return None;
        };
        if v.kind != a::VariableDeclarationKind::Const {
            self.err(
                Diagnostic::new("MARMOT-E403", sp(v.span), "a for...of variable must be const")
                    .hint("Loop variables are not rebound.")
                    .fix("for (const item of items) { ... }"),
            );
        }
        let d = v.declarations.first()?;
        match &d.id {
            a::BindingPattern::BindingIdentifier(id) => {
                let name = id.name.as_str().to_string();
                self.check_binding_name(&name, sp(id.span));
                Some(ForPat::One(name))
            }
            a::BindingPattern::ArrayPattern(ap) if ap.rest.is_none() && ap.elements.len() == 2 => {
                let mut names = Vec::new();
                for el in ap.elements.iter() {
                    match el {
                        a::ArrayPatternElement::BindingIdentifier(id) => names.push(id.name.as_str().to_string()),
                        _ => {
                            self.err(unsupported(sp(ap.span), "this destructuring"));
                            return None;
                        }
                    }
                }
                Some(ForPat::Pair(names[0].clone(), names[1].clone()))
            }
            other => {
                // `for (const { a, b } of xs)`: one value, unpacked at the top of the body
                let tmp = format!("#d{}", self.chain_n);
                self.chain_n += 1;
                let at = sp(other.span());
                let mut prefix = Vec::new();
                self.destructure(other, Expr::new(ExprKind::Var(tmp.clone()), at), false, None, at, &mut prefix);
                self.loop_prefix = prefix;
                Some(ForPat::One(tmp))
            }
        }
    }

    pub(crate) fn for_range(&mut self, f: &a::ForStatement, span: Span) -> Option<StmtKind> {
        let bad = |l: &mut Self| {
            l.err(
                Diagnostic::new("MARMOT-E402", span, "this for loop form is not supported (every loop must end)")
                    .ts("for (init; condition; update) takes any expressions.")
                    .hint("Only for (let i = start; i < end; i++) and for...of.")
                    .fix("for (let i = 0; i < n; i++) { ... }  or  for (const i of range(0, n)) { ... }"),
            );
            None
        };
        let Some(a::ForStatementInit::VariableDeclaration(init)) = &f.init else { return bad(self) };
        if init.kind != a::VariableDeclarationKind::Let || init.declarations.len() != 1 {
            return bad(self);
        }
        let d = &init.declarations[0];
        let a::BindingPattern::BindingIdentifier(id) = &d.id else { return bad(self) };
        let var = id.name.as_str().to_string();
        let Some(start) = &d.init else { return bad(self) };
        let Some(a::Expression::BinaryExpression(test)) = &f.test else { return bad(self) };
        if test.operator != BinaryOperator::LessThan {
            return bad(self);
        }
        let a::Expression::Identifier(tl) = &test.left else { return bad(self) };
        if tl.name.as_str() != var {
            return bad(self);
        }
        let upd_ok = match &f.update {
            Some(a::Expression::UpdateExpression(u)) => {
                u.operator == UpdateOperator::Increment
                    && matches!(&u.argument, a::SimpleAssignmentTarget::AssignmentTargetIdentifier(i) if i.name.as_str() == var)
            }
            Some(a::Expression::AssignmentExpression(asg)) => {
                asg.operator == AssignmentOperator::Addition
                    && matches!(&asg.left, a::AssignmentTarget::AssignmentTargetIdentifier(i) if i.name.as_str() == var)
                    && matches!(&asg.right, a::Expression::NumericLiteral(n) if n.value == 1.0)
            }
            _ => false,
        };
        if !upd_ok {
            return bad(self);
        }
        if let Some(t) = &d.type_annotation {
            let ty = self.ty(&t.type_annotation);
            if ty != Ty::Int && ty != Ty::Unknown {
                self.err(
                    Diagnostic::new("MARMOT-E201", sp(t.span), "the loop variable is an int")
                        .fix(format!("let {var} = 0")),
                );
            }
        }
        self.check_binding_name(&var, sp(id.span));
        let start = self.expr(start);
        let end = self.expr(&test.right);
        let body = self.body(&f.body);
        Some(StmtKind::ForRange { var, start, end, body })
    }

    pub(crate) fn switch(&mut self, sw: &a::SwitchStatement) -> StmtKind {
        let on = self.expr(&sw.discriminant);
        let mut cases: Vec<Case> = Vec::new();
        let mut default: Option<Block> = None;
        let mut pending: Vec<(String, Span)> = Vec::new();
        let mut pending_default = false;
        let n = sw.cases.len();
        for (i, c) in sw.cases.iter().enumerate() {
            let cspan = sp(c.span);
            match &c.test {
                Some(a::Expression::StringLiteral(s)) => match s.value.as_str() {
                    Some(v) => pending.push((v.to_string(), sp(s.span))),
                    None => self.err(Diagnostic::new("MARMOT-E213", sp(s.span), "string with an unpaired surrogate")),
                },
                Some(a::Expression::NumericLiteral(x)) => pending.push((format!("{NUM_LABEL}{}", x.value), sp(x.span))),
                Some(a::Expression::UnaryExpression(u))
                    if u.operator == UnaryOperator::UnaryNegation
                        && matches!(&u.argument, a::Expression::NumericLiteral(_)) =>
                {
                    if let a::Expression::NumericLiteral(x) = &u.argument {
                        pending.push((format!("{NUM_LABEL}{}", -x.value), sp(u.span)));
                    }
                }
                // `case Dir.Up:`: an enum member (the checker puts in its string)
                Some(a::Expression::StaticMemberExpression(m)) if matches!(m.object, a::Expression::Identifier(_)) => {
                    let obj = self.text(sp(m.object.span())).to_string();
                    pending.push((format!("{ENUM_LABEL}{obj}.{}", m.property.name), sp(m.span)));
                }
                Some(other) => self.err(
                    Diagnostic::new("MARMOT-E208", sp(other.span()), "a case takes only a string literal")
                        .ts("A case takes any expression.")
                        .hint(
                            "switch splits a union of string literals or the kind of a discriminated union. Write other conditions with if.",
                        )
                        .fix("case \"paid\":"),
                ),
                None => pending_default = true,
            }
            if c.consequent.is_empty() {
                if i + 1 == n {
                    self.err(
                        Diagnostic::new("MARMOT-E208", cspan, "the last case has no body")
                            .fix("case \"x\": return ...;"),
                    );
                }
                continue;
            }
            let mut body =
                if c.consequent.len() == 1 || matches!(c.consequent.get(1), Some(Statement::BreakStatement(_))) {
                    match &c.consequent[0] {
                        Statement::BlockStatement(b) => {
                            let mut out = self.block(&b.body);
                            if c.consequent.len() == 2 {
                                out.push(Stmt { kind: StmtKind::Break, span: sp(c.consequent[1].span()) });
                            }
                            out
                        }
                        _ => self.block(&c.consequent),
                    }
                } else {
                    self.block(&c.consequent)
                };
            if matches!(body.last(), Some(Stmt { kind: StmtKind::Break, .. })) {
                body.pop();
            } else if !block_exits(&body) && i + 1 != n {
                self.err(
                    Diagnostic::new("MARMOT-E208", cspan, "this case falls through to the next one")
                        .ts("Without break, execution continues into the next case.")
                        .hint("End every case with return or break. Cases that do the same thing are stacked: case \"a\": case \"b\":.")
                        .fix("break;"),
                );
            }
            if pending_default {
                if !pending.is_empty() {
                    self.err(Diagnostic::new("MARMOT-E208", cspan, "default and a case cannot share one body"));
                }
                if default.is_some() {
                    self.err(Diagnostic::new("MARMOT-E208", cspan, "default appears twice"));
                }
                default = Some(body);
                pending.clear();
                pending_default = false;
            } else {
                cases.push(Case { labels: std::mem::take(&mut pending), body, span: cspan });
            }
        }
        StmtKind::Switch { on, cases, default }
    }

    /// `try { … } catch (e) { … } finally { … }`. The catch variable is the thrown `Error`
    /// (marmot throws only errors). `return`, `break` and `continue` cannot leave a `try`
    /// that has `finally`.
    pub(crate) fn try_stmt(&mut self, t: &a::TryStatement, span: Span, out: &mut Block) {
        let body = self.block(&t.block.body);
        let catch = t.handler.as_ref().map(|h| {
            let hspan = sp(h.span);
            let name = match &h.param {
                None => format!("#caught{}", hspan.start),
                Some(p) => {
                    if let Some(ta) = &p.type_annotation {
                        self.err(
                            Diagnostic::new("MARMOT-E110", sp(ta.span), "a catch variable has no type annotation")
                                .ts("catch (e: unknown) declares what TS knows of the thrown value.")
                                .hint("Only errors are thrown in marmot, so the catch variable is an Error.")
                                .edit(Edit::new(sp(ta.span)).t("")),
                        );
                    }
                    match &p.pattern {
                        a::BindingPattern::BindingIdentifier(id) => {
                            let n = id.name.as_str().to_string();
                            self.check_binding_name(&n, sp(id.span));
                            n
                        }
                        other => {
                            self.err(
                                Diagnostic::new(
                                    "MARMOT-E114",
                                    sp(other.span()),
                                    "a catch variable cannot be destructured",
                                )
                                .fix("catch (e) { const m = e.message; }"),
                            );
                            format!("#caught{}", hspan.start)
                        }
                    }
                }
            };
            CatchClause { name, body: self.block(&h.body.body), span: hspan }
        });
        let finally = t.finalizer.as_ref().map(|f| self.block(&f.body));
        if let Some(f) = &finally {
            let parts = [Some(&body), catch.as_ref().map(|c| &c.body), Some(f)];
            for at in parts.into_iter().flatten().filter_map(|b| leaving_jump(b, false, false)) {
                self.err(
                    Diagnostic::new(
                        "MARMOT-E102",
                        at,
                        "return, break and continue cannot leave a try that has finally",
                    )
                    .ts("finally runs on the way out, then the jump continues.")
                    .hint("Set a variable and act on it after the try statement.")
                    .fix("let result = 0;  try { result = f(); } finally { … }  return result;"),
                );
            }
        }
        out.push(Stmt { kind: StmtKind::Try { body, catch, finally }, span });
    }
}
