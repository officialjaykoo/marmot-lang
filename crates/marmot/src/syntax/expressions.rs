use super::*;

impl<'s> Lower<'s> {
    // ---------- expressions ----------

    pub(crate) fn expr(&mut self, e: &a::Expression) -> Expr {
        let span = sp(e.span());
        let kind = match e {
            a::Expression::BooleanLiteral(b) => ExprKind::Bool(b.value),
            a::Expression::NumericLiteral(n) => {
                return self.number(n.value, n.raw.map(|r| r.as_str()).unwrap_or(""), span, false)
            }
            a::Expression::StringLiteral(s) => match s.value.as_str() {
                Some(v) => ExprKind::Str(v.to_string()),
                None => {
                    self.lone_surrogate_literal(span);
                    ExprKind::Str(String::new())
                }
            },
            a::Expression::TemplateLiteral(t) => {
                let mut quasis = Vec::new();
                for q in &t.quasis {
                    match q.value.cooked.and_then(|c| c.as_str()) {
                        Some(c) => quasis.push(c.to_string()),
                        None => {
                            self.err(Diagnostic::new("MARMOT-E213", sp(q.span), "invalid escape in template string"));
                            quasis.push(String::new());
                        }
                    }
                }
                let exprs = t.expressions.iter().map(|x| self.expr(x)).collect();
                ExprKind::Template { quasis, exprs }
            }
            a::Expression::RegExpLiteral(r) => {
                let flags = r.regex.flags.to_string();
                if flags.chars().any(|c| c != 'g') {
                    let others: String = flags.chars().filter(|c| *c != 'g').collect();
                    let mut d = Diagnostic::new(
                        "MARMOT-E115",
                        span,
                        format!("regular expression flag `{others}` is not supported (only `g`, in replace and replaceAll)"),
                    )
                    .ts("Flags such as /x/i, /x/m, /x/s, /x/u, /x/y change how the pattern matches.")
                    .hint("For case-insensitive matching call toLowerCase() on the text first: /^[a-z]+$/.test(s.toLowerCase()).");
                    if others == "i" || others == "gi" || others == "ig" {
                        d = d.hint("For case-insensitive matching call toLowerCase() on the text first (and write the pattern in lower case).");
                    }
                    self.err(d.fix("/^[a-z]+$/.test(s.toLowerCase())"));
                }
                ExprKind::Regex { pattern: r.regex.pattern.text.as_str().to_string(), flags }
            }
            a::Expression::Identifier(id) => {
                let name = id.name.as_str();
                if name == "undefined" {
                    return nil(span, "#nil.undefined", Vec::new());
                }
                if name == "NaN" || name == "Infinity" {
                    let v = if name == "NaN" { f64::NAN } else { f64::INFINITY };
                    return Expr::new(ExprKind::Float(v), span);
                }
                // `Math.floor(x)`, `Number.isInteger(x)`, `Math.PI`: namespaces (the checker reads them)
                if FORBIDDEN_GLOBALS.contains(&name) && name != "Math" && name != "Number" {
                    self.err(global_diag(name, span));
                }
                ExprKind::Var(name.to_string())
            }
            a::Expression::NullLiteral(_) => return nil(span, "#nil.null", Vec::new()),
            a::Expression::ThisExpression(_) if self.this == This::Method => ExprKind::Var("this".into()),
            a::Expression::ThisExpression(_) if self.this != This::Outside => {
                self.err(
                    Diagnostic::new("MARMOT-E119", span, "`this` cannot be used as a value in a constructor")
                        .ts("A constructor passes this around or calls methods.")
                        .hint("A constructor only sets fields; once set, read them as this.a. Move computations into functions and store their results in fields.")
                        .fix("this.total = sum(items);"),
                );
                ExprKind::Var("this".into())
            }
            a::Expression::ThisExpression(_) | a::Expression::Super(_) => {
                self.err(
                    Diagnostic::new("MARMOT-E103", span, "`this` and `super` do not exist here")
                        .hint("Take values as parameters.")
                        .fix("function rename(note: Note, title: string): Note { ... }"),
                );
                ExprKind::Var("this".into())
            }
            // `new Worker(new URL("./w.marmot.ts", import.meta.url), { type: "module" }, …)`
            a::Expression::NewExpression(n) if matches!(&n.callee, a::Expression::Identifier(id) if id.name.as_str() == "Worker") => {
                self.new_worker(n, span)
            }
            // `new Int32Array(n | xs | t)`: the checker picks by the argument's type
            a::Expression::NewExpression(n)
                if matches!(&n.callee, a::Expression::Identifier(id)
                    if crate::ir::TaKind::from_name(id.name.as_str()).is_some())
                    && !n.arguments.iter().any(|x| matches!(x, a::Argument::SpreadElement(_))) =>
            {
                let a::Expression::Identifier(id) = &n.callee else { unreachable!() };
                let kind = crate::ir::TaKind::from_name(id.name.as_str()).expect("kind");
                let args = self.args(&n.arguments);
                ExprKind::StdCall { name: "#ta.new".into(), args, targs: vec![Ty::Typed(kind)] }
            }
            // `new TextEncoder()`, `new TextDecoder(label?, options?)`: the checker validates them
            a::Expression::NewExpression(n)
                if matches!(&n.callee, a::Expression::Identifier(id) if matches!(id.name.as_str(), "TextEncoder" | "TextDecoder"))
                    && !n.arguments.iter().any(|x| matches!(x, a::Argument::SpreadElement(_))) =>
            {
                let name = match &n.callee {
                    a::Expression::Identifier(id) if id.name.as_str() == "TextEncoder" => "#text.encoder",
                    _ => "#text.decoder",
                };
                let args = self.args(&n.arguments);
                ExprKind::StdCall { name: name.into(), args, targs: Vec::new() }
            }
            // `new VecDeque<T>()`, `new BinaryHeap<T>()`, `new BTreeMap<K, V>()`
            a::Expression::NewExpression(n)
                if matches!(&n.callee, a::Expression::Identifier(id)
                    if matches!(id.name.as_str(), "VecDeque" | "BinaryHeap" | "BTreeMap"))
                    && !n.arguments.iter().any(|x| matches!(x, a::Argument::SpreadElement(_))) =>
            {
                let name = match &n.callee {
                    a::Expression::Identifier(id) if id.name.as_str() == "VecDeque" => "#coll.newDeque",
                    a::Expression::Identifier(id) if id.name.as_str() == "BinaryHeap" => "#coll.newHeap",
                    _ => "#coll.newSorted",
                };
                let targs: Vec<Ty> = match &n.type_arguments {
                    Some(ta) => ta.params.iter().map(|t| self.ty(t)).collect(),
                    None => Vec::new(),
                };
                let args = self.args(&n.arguments);
                ExprKind::StdCall { name: name.into(), args, targs }
            }
            // `new BitSet(n, initial)`
            a::Expression::NewExpression(n)
                if matches!(&n.callee, a::Expression::Identifier(id) if id.name.as_str() == "BitSet")
                    && !n.arguments.iter().any(|x| matches!(x, a::Argument::SpreadElement(_))) =>
            {
                let args = self.args(&n.arguments);
                ExprKind::StdCall { name: "#bits.new".into(), args, targs: Vec::new() }
            }
            a::Expression::NewExpression(n)
                if matches!(&n.callee, a::Expression::Identifier(id)
                    if id.name.as_str() == "Error" || (!matches!(id.name.as_str(), "Map" | "Set" | "Date" | "RegExp")
                        && !FORBIDDEN_GLOBALS.contains(&id.name.as_str()))) =>
            {
                let callee = self.text(sp(n.callee.span())).to_string();
                let targs: Vec<Ty> = match &n.type_arguments {
                    Some(ta) => ta.params.iter().map(|t| self.ty(t)).collect(),
                    None => Vec::new(),
                };
                let args = self.args(&n.arguments);
                ExprKind::Call { name: member_name(&callee, "new"), args, targs }
            }
            // `new Map<K, V>()` is an empty Map, `new Map(m)` a copy (TS copies the entries; a
            // value is copied anyway when one side changes it)
            a::Expression::NewExpression(n)
                if matches!(&n.callee, a::Expression::Identifier(id) if id.name.as_str() == "Map")
                    && n.arguments.len() <= 1
                    && !n.arguments.iter().any(|x| matches!(x, a::Argument::SpreadElement(_))) =>
            {
                let targs: Vec<Ty> = match &n.type_arguments {
                    Some(ta) => ta.params.iter().map(|t| self.ty(t)).collect(),
                    None => Vec::new(),
                };
                let args = self.args(&n.arguments);
                let name = if args.is_empty() { "map.empty" } else { "#map.copy" };
                ExprKind::StdCall { name: name.into(), args, targs }
            }
            // `new Set<T>()`, `new Set(xs)` (an array), `new Set(s)` (a copy): the checker picks
            a::Expression::NewExpression(n)
                if matches!(&n.callee, a::Expression::Identifier(id) if id.name.as_str() == "Set")
                    && n.arguments.len() <= 1
                    && !n.arguments.iter().any(|x| matches!(x, a::Argument::SpreadElement(_))) =>
            {
                let targs: Vec<Ty> = match &n.type_arguments {
                    Some(ta) => ta.params.iter().map(|t| self.ty(t)).collect(),
                    None => Vec::new(),
                };
                let args = self.args(&n.arguments);
                ExprKind::StdCall { name: "#set.new".into(), args, targs }
            }
            a::Expression::NewExpression(n) => {
                let callee = self.text(sp(n.callee.span())).to_string();
                let (hint, fix) = match callee.as_str() {
                    "Map" => (
                        "new Map() is an empty Map and new Map(m) is a copy; building one from an array of pairs is not supported.",
                        "const counts = new Map<string, int>();",
                    ),
                    "Set" => ("new Set() is an empty Set, new Set(xs) holds the values of an array.", "const seen = new Set<string>();"),
                    "Date" => ("Get the time from the clock: Clock capability with clock.nowMs().", "const now = clock.nowMs();"),
                    "RegExp" => ("Write regular expressions as literals.", "/^[a-z]+$/.test(s)"),
                    _ => ("Build values as record literals.", "const p: Point = { x: 1, y: 2 };"),
                };
                self.err(
                    Diagnostic::new("MARMOT-E103", span, format!("`new {callee}(...)` is not supported"))
                        .ts("new creates objects.")
                        .hint(hint)
                        .fix(fix),
                );
                ExprKind::Var("new".into())
            }
            a::Expression::ArrayExpression(arr) => {
                let mut items = Vec::new();
                for el in &arr.elements {
                    match el {
                        a::ArrayExpressionElement::SpreadElement(s) => {
                            items.push(ArrElem::Spread(self.expr(&s.argument)))
                        }
                        a::ArrayExpressionElement::Elision(el) => {
                            self.err(unsupported(sp(el.span), "an array with holes ([1, , 2])"))
                        }
                        other => {
                            if let Some(x) = other.as_expression() {
                                items.push(ArrElem::Item(self.expr(x)));
                            }
                        }
                    }
                }
                ExprKind::Array(items)
            }
            a::Expression::ObjectExpression(o) => {
                let mut fields = Vec::new();
                for p in &o.properties {
                    match p {
                        a::ObjectPropertyKind::ObjectProperty(prop) => {
                            let Some(name) = self.prop_key(&prop.key) else { continue };
                            let value = self.expr(&prop.value);
                            fields.push(RecField::Field(name, value));
                        }
                        a::ObjectPropertyKind::SpreadProperty(s) => {
                            fields.push(RecField::Spread(self.expr(&s.argument)))
                        }
                        a::ObjectPropertyKind::MethodProperty(m) => self.err(
                            Diagnostic::new(
                                "MARMOT-E113",
                                sp(m.span),
                                "records cannot have methods, getters or setters",
                            )
                            .hint("Write behaviour as top-level functions.")
                            .fix("function area(s: Shape): float { ... }"),
                        ),
                    }
                }
                ExprKind::Record(fields)
            }
            a::Expression::StaticMemberExpression(m)
                if matches!(m.object, a::Expression::ThisExpression(_)) && matches!(self.this, This::Ctor { .. }) =>
            {
                let f = m.property.name.as_str().to_string();
                if let This::Ctor { fields, assigned } = &self.this {
                    if !assigned.contains(&f) {
                        let msg = if fields.contains(&f) {
                            format!("field `{f}` is read before it is set")
                        } else {
                            format!("field `{f}` is not declared in this class")
                        };
                        self.err(
                            Diagnostic::new("MARMOT-E119", span, msg)
                                .hint("In a constructor, first set the field with this.field = value; and read it after that.")
                                .fix(format!("this.{f} = ...;")),
                        );
                    }
                }
                ExprKind::Var(format!("this.{f}"))
            }
            a::Expression::StaticMemberExpression(m) => {
                let obj = self.expr(&m.object);
                ExprKind::Field(Box::new(obj), m.property.name.as_str().to_string())
            }
            a::Expression::ComputedMemberExpression(m) => {
                let obj = self.expr(&m.object);
                let idx = self.expr(&m.expression);
                ExprKind::Index(Box::new(obj), Box::new(idx))
            }
            a::Expression::PrivateFieldExpression(_) => {
                self.err(Diagnostic::new("MARMOT-E103", span, "#private fields do not exist"));
                ExprKind::Var("this".into())
            }
            a::Expression::CallExpression(c) => return self.call(c, span),
            a::Expression::ChainExpression(c) => return self.chain(&c.expression, span),
            // `e instanceof MyError`: the class of an error value
            a::Expression::BinaryExpression(b) if b.operator == BinaryOperator::Instanceof => {
                let x = self.expr(&b.left);
                let a::Expression::Identifier(id) = &b.right else {
                    self.err(Diagnostic::new("MARMOT-E114", sp(b.right.span()), "instanceof takes a class name"));
                    return x;
                };
                let class = Ty::Named(id.name.as_str().to_string());
                ExprKind::StdCall { name: INSTANCEOF.into(), args: vec![x], targs: vec![class] }
            }
            a::Expression::BinaryExpression(b) => {
                let op = match b.operator {
                    BinaryOperator::Addition => BinOp::Add,
                    BinaryOperator::Subtraction => BinOp::Sub,
                    BinaryOperator::Multiplication => BinOp::Mul,
                    BinaryOperator::Division => BinOp::Div,
                    BinaryOperator::Remainder => BinOp::Rem,
                    BinaryOperator::LessThan => BinOp::Lt,
                    BinaryOperator::LessEqualThan => BinOp::Le,
                    BinaryOperator::GreaterThan => BinOp::Gt,
                    BinaryOperator::GreaterEqualThan => BinOp::Ge,
                    BinaryOperator::StrictEquality => BinOp::Eq,
                    BinaryOperator::StrictInequality => BinOp::Ne,
                    // `x == null` / `x != undefined`: TS's one loose comparison that has a plain meaning
                    BinaryOperator::Equality | BinaryOperator::Inequality
                        if [&b.left, &b.right].iter().any(|x| is_nil_literal(x)) =>
                    {
                        let (l, r) = if is_nil_literal(&b.right) { (&b.left, &b.right) } else { (&b.right, &b.left) };
                        let l = self.expr(l);
                        let r = nil(sp(r.span()), "#nil.any", Vec::new());
                        let op = if b.operator == BinaryOperator::Equality { BinOp::Eq } else { BinOp::Ne };
                        return Expr::new(ExprKind::Binary(op, Box::new(l), Box::new(r)), span);
                    }
                    BinaryOperator::Equality | BinaryOperator::Inequality => {
                        let strict = if b.operator == BinaryOperator::Equality { "===" } else { "!==" };
                        let mut d = Diagnostic::new(
                            "MARMOT-E104",
                            span,
                            format!("`{}` does not exist in marmot", b.operator.as_str()),
                        )
                        .ts("== converts types while comparing (\"1\" == 1 is true).")
                        .hint(format!("Always use {strict}. Both sides must have the same type."))
                        .fix(format!("a {strict} b"));
                        // the operator itself, between the operands (comments aside)
                        let (from, to) = (b.left.span().end as usize, b.right.span().start as usize);
                        if let Some(at) = self.src.get(from..to).and_then(|t| t.find(b.operator.as_str())) {
                            let at = (from + at) as u32;
                            d = d.edit(Edit::new(Span::new(at, at + 2)).t(strict));
                        }
                        self.err(d);
                        if b.operator == BinaryOperator::Equality {
                            BinOp::Eq
                        } else {
                            BinOp::Ne
                        }
                    }
                    BinaryOperator::In | BinaryOperator::Instanceof => {
                        self.err(
                            Diagnostic::new("MARMOT-E114", span, format!("the `{}` operator does not exist", b.operator.as_str()))
                                .ts("Checks the kind of a value at run time.")
                                .hint("Types are already known. Split cases by the kind of a discriminated union; for map keys use m.has(k).")
                                .fix("if (shape.kind === \"circle\") { ... }"),
                        );
                        BinOp::Eq
                    }
                    BinaryOperator::Exponential
                    | BinaryOperator::BitwiseAnd
                    | BinaryOperator::BitwiseOR
                    | BinaryOperator::BitwiseXOR
                    | BinaryOperator::ShiftLeft
                    | BinaryOperator::ShiftRight
                    | BinaryOperator::ShiftRightZeroFill => {
                        let f = match b.operator {
                            BinaryOperator::Exponential => "Math.pow",
                            BinaryOperator::BitwiseAnd => "#bit.and",
                            BinaryOperator::BitwiseOR => "#bit.or",
                            BinaryOperator::BitwiseXOR => "#bit.xor",
                            BinaryOperator::ShiftLeft => "#bit.shl",
                            BinaryOperator::ShiftRight => "#bit.shr",
                            _ => "#bit.ushr",
                        };
                        let l = self.expr(&b.left);
                        let r = self.expr(&b.right);
                        return nil(span, f, vec![l, r]);
                    }
                };
                let l = self.expr(&b.left);
                let r = self.expr(&b.right);
                // a zero that TS makes negative (`0 * -1`, `-4 % 2`) is a `number`: an `int` has no -0
                if let (ExprKind::Int(x), ExprKind::Int(y)) = (&l.kind, &r.kind) {
                    let neg_zero = match op {
                        BinOp::Mul => (*x == 0 || *y == 0) && (*x < 0 || *y < 0),
                        BinOp::Rem => *y != 0 && *x < 0 && x.checked_rem(*y) == Some(0),
                        _ => false,
                    };
                    if neg_zero {
                        return Expr::new(ExprKind::Float(-0.0), span);
                    }
                }
                ExprKind::Binary(op, Box::new(l), Box::new(r))
            }
            a::Expression::LogicalExpression(lg) => {
                let op = match lg.operator {
                    LogicalOperator::And => BinOp::And,
                    LogicalOperator::Or => BinOp::Or,
                    LogicalOperator::Coalesce => {
                        // `a ?? b`: b is evaluated only when a is missing
                        let l = self.expr(&lg.left);
                        let r = self.expr(&lg.right);
                        let lam = Expr::new(
                            ExprKind::Lambda { params: Vec::new(), ret: None, body: LambdaBody::Expr(Box::new(r)) },
                            sp(lg.right.span()),
                        );
                        return nil(span, "#nil.or", vec![l, lam]);
                    }
                };
                let l = self.expr(&lg.left);
                let r = self.expr(&lg.right);
                ExprKind::Binary(op, Box::new(l), Box::new(r))
            }
            a::Expression::UnaryExpression(u) => match u.operator {
                UnaryOperator::UnaryNegation => {
                    if let a::Expression::NumericLiteral(n) = &u.argument {
                        return self.number(n.value, n.raw.map(|r| r.as_str()).unwrap_or(""), span, true);
                    }
                    let arg = self.expr(&u.argument);
                    // `-(0)` is TS's -0, which only a `number` can hold
                    if matches!(arg.kind, ExprKind::Int(0)) {
                        return Expr::new(ExprKind::Float(-0.0), span);
                    }
                    ExprKind::Unary(UnOp::Neg, Box::new(arg))
                }
                UnaryOperator::LogicalNot => ExprKind::Unary(UnOp::Not, Box::new(self.expr(&u.argument))),
                UnaryOperator::UnaryPlus => {
                    self.err(
                        Diagnostic::new("MARMOT-E204", span, "unary + cannot convert to a number")
                            .ts("+\"42\" becomes 42.")
                            .hint("To turn text into an integer use toInt(s); the result is an Option<int>.")
                            .fix("toInt(text)"),
                    );
                    return self.expr(&u.argument);
                }
                UnaryOperator::Typeof => {
                    self.err(
                        Diagnostic::new("MARMOT-E114", span, "`typeof` does not exist")
                            .ts("typeof x === \"string\" checks the kind of a value.")
                            .hint("Types are already known. Split unchecked JSON by the kind of the Json value.")
                            .fix("if (v.kind === \"string\") { ... }"),
                    );
                    ExprKind::Str(String::new())
                }
                UnaryOperator::Void => {
                    self.err(Diagnostic::new("MARMOT-E101", span, "the `void` operator does not exist"));
                    ExprKind::Var("undefined".into())
                }
                UnaryOperator::Delete => {
                    let d = self.mutation_diag(span);
                    self.err(d);
                    ExprKind::Bool(true)
                }
                UnaryOperator::BitwiseNot => return nil(span, "#bit.not", vec![self.expr(&u.argument)]),
            },
            a::Expression::UpdateExpression(_) => {
                self.err(
                    Diagnostic::new("MARMOT-E106", span, "`++` and `--` inside an expression are not supported")
                        .hint("Write the rebinding as its own statement.")
                        .fix("count = count + 1;"),
                );
                ExprKind::Int(0)
            }
            a::Expression::AssignmentExpression(_) => {
                self.err(
                    Diagnostic::new("MARMOT-E114", span, "assignment inside an expression is not supported")
                        .hint("Write each assignment as its own statement.")
                        .fix("x = 1;"),
                );
                ExprKind::Int(0)
            }
            a::Expression::ConditionalExpression(c) => {
                let t = self.expr(&c.test);
                let a1 = self.expr(&c.consequent);
                let b1 = self.expr(&c.alternate);
                ExprKind::Cond(Box::new(t), Box::new(a1), Box::new(b1))
            }
            a::Expression::ParenthesizedExpression(p) => return self.expr(&p.expression),
            a::Expression::ArrowFunctionExpression(f) => return self.lambda(f),
            a::Expression::FunctionExpression(f) => return self.fn_expr(f),
            a::Expression::ClassExpression(_) => {
                self.err(
                    Diagnostic::new("MARMOT-E119", span, "class expressions do not exist")
                        .fix("Write a class declaration at module top level."),
                );
                ExprKind::Int(0)
            }
            // `await x` is x: I/O is synchronous (one edit removes `await `)
            a::Expression::AwaitExpression(w) => {
                self.err(
                    Diagnostic::new("MARMOT-E109", span, "marmot is TS syntax but has no await")
                        .ts("await waits for a Promise.")
                        .hint("I/O is synchronous: capability methods return their value directly.")
                        .edit(Edit::new(Span::new(span.start, w.argument.span().start))),
                );
                return self.expr(&w.argument);
            }
            a::Expression::YieldExpression(_) => {
                self.err(
                    Diagnostic::new("MARMOT-E109", span, "marmot is TS syntax but has no generators (`yield`)")
                        .hint("Build and return an array.")
                        .fix("const out: T[] = []; ... out.push(x); ... return out;"),
                );
                ExprKind::Int(0)
            }
            // `x as T` only widens (checked); `as const` changes nothing at run time
            a::Expression::TSAsExpression(x) => {
                let inner = self.expr(&x.expression);
                if is_as_const(&x.type_annotation) {
                    return inner;
                }
                let t = self.ty(&x.type_annotation);
                return Expr::new(ExprKind::StdCall { name: "#as".into(), args: vec![inner], targs: vec![t] }, span);
            }
            a::Expression::TSTypeAssertion(x) => {
                let inner = self.expr(&x.expression);
                if is_as_const(&x.type_annotation) {
                    return inner;
                }
                let t = self.ty(&x.type_annotation);
                return Expr::new(ExprKind::StdCall { name: "#as".into(), args: vec![inner], targs: vec![t] }, span);
            }
            a::Expression::TSSatisfiesExpression(x) => {
                let inner = self.expr(&x.expression);
                let t = self.ty(&x.type_annotation);
                return Expr::new(
                    ExprKind::StdCall { name: "#satisfies".into(), args: vec![inner], targs: vec![t] },
                    span,
                );
            }
            a::Expression::TSNonNullExpression(x) => {
                self.err(non_null(span));
                return self.expr(&x.expression);
            }
            a::Expression::TSInstantiationExpression(_) => {
                self.err(unsupported(span, "an instantiation expression f<T>"));
                ExprKind::Int(0)
            }
            a::Expression::SequenceExpression(_) => {
                self.err(unsupported(span, "the comma operator"));
                ExprKind::Int(0)
            }
            a::Expression::TaggedTemplateExpression(_) => {
                self.err(unsupported(span, "a tagged template"));
                ExprKind::Int(0)
            }
            a::Expression::BigIntLiteral(_) => {
                self.err(
                    Diagnostic::new("MARMOT-E114", span, "BigInt literals do not exist")
                        .hint("Integers are int (64-bit); larger exact numbers are decimal.")
                        .fix("dec.lit(\"123456789012345678901\")"),
                );
                ExprKind::Int(0)
            }
            _ => {
                self.err(unsupported(span, "this expression"));
                ExprKind::Int(0)
            }
        };
        Expr::new(kind, span)
    }

    /// Default values only on functions and methods.
    pub(crate) fn no_defaults(&mut self) {
        for d in std::mem::take(&mut self.defaults) {
            self.err(
                Diagnostic::new(
                    "MARMOT-E113",
                    d.span,
                    "default values are supported only on function and method parameters",
                )
                .hint("Take a value that may be undefined and use ??.")
                .fix("(x?: int) => (x ?? 10)"),
            );
        }
    }

    pub(crate) fn optional_call(&mut self, span: Span) {
        self.err(
            Diagnostic::new("MARMOT-E113", span, "marmot is TS syntax but has no optional calls `f?.()`")
                .ts("Calls a function value only when it is present.")
                .hint("Function values do not exist; `?.` works on values and method calls (`x?.trim()`).")
                .fix("x?.trim()"),
        );
    }

    /// `a?.b.c(d)?.[i]`: the chain is cut at each `?.`; what follows runs on the present value
    /// (`#nil.chain(a, (#q0) => #q0.b.c(d) ...)`), and a missing value gives `undefined`.
    pub(crate) fn chain(&mut self, e: &a::ChainElement, span: Span) -> Expr {
        let mut ops = Vec::new();
        let base = match e {
            a::ChainElement::CallExpression(c) => self.chain_call(c, &mut ops),
            a::ChainElement::TSNonNullExpression(x) => {
                self.err(non_null(sp(x.span)));
                self.expr(&x.expression)
            }
            other => match other.as_member_expression() {
                Some(m) => self.chain_member(m, &mut ops),
                None => {
                    self.err(unsupported(span, "this `?.` chain"));
                    Expr::new(ExprKind::Int(0), span)
                }
            },
        };
        self.build_chain(base, ops)
    }

    pub(crate) fn chain_expr(&mut self, e: &a::Expression, ops: &mut Vec<(bool, ChainOp, Span)>) -> Expr {
        match e {
            a::Expression::CallExpression(c) => self.chain_call(c, ops),
            a::Expression::ParenthesizedExpression(_) => self.expr(e),
            other => match other.as_member_expression() {
                Some(m) => self.chain_member(m, ops),
                None => self.expr(e),
            },
        }
    }

    pub(crate) fn chain_member(&mut self, m: &a::MemberExpression, ops: &mut Vec<(bool, ChainOp, Span)>) -> Expr {
        let span = sp(m.span());
        match m {
            a::MemberExpression::StaticMemberExpression(x) => {
                let base = self.chain_expr(&x.object, ops);
                ops.push((x.optional, ChainOp::Field(x.property.name.as_str().to_string()), span));
                base
            }
            a::MemberExpression::ComputedMemberExpression(x) => {
                let base = self.chain_expr(&x.object, ops);
                let i = self.expr(&x.expression);
                ops.push((x.optional, ChainOp::Index(i), span));
                base
            }
            a::MemberExpression::PrivateFieldExpression(_) => {
                self.err(Diagnostic::new("MARMOT-E103", span, "#private fields do not exist"));
                Expr::new(ExprKind::Int(0), span)
            }
        }
    }

    pub(crate) fn chain_call(&mut self, c: &a::CallExpression, ops: &mut Vec<(bool, ChainOp, Span)>) -> Expr {
        let span = sp(c.span);
        match &c.callee {
            a::Expression::StaticMemberExpression(m) => {
                if c.optional {
                    self.optional_call(span);
                }
                let base = self.chain_expr(&m.object, ops);
                let targs: Vec<Ty> = match &c.type_arguments {
                    Some(ta) => ta.params.iter().map(|t| self.ty(t)).collect(),
                    None => Vec::new(),
                };
                let args = self.args(&c.arguments);
                ops.push((m.optional, ChainOp::Method(m.property.name.as_str().to_string(), args, targs), span));
                base
            }
            _ => self.call(c, span),
        }
    }

    pub(crate) fn build_chain(&mut self, base: Expr, mut ops: Vec<(bool, ChainOp, Span)>) -> Expr {
        let k = ops.iter().position(|(opt, _, _)| *opt);
        let rest = match k {
            Some(k) => ops.split_off(k),
            None => Vec::new(),
        };
        let mut cur = base;
        for (_, op, span) in ops {
            cur = apply_chain_op(cur, op, span);
        }
        if rest.is_empty() {
            return cur;
        }
        let q = format!("#q{}", self.chain_n);
        self.chain_n += 1;
        let end = rest.last().map(|r| r.2).unwrap_or(cur.span);
        let mut rest = rest;
        rest[0].0 = false;
        let qspan = cur.span;
        let body = self.build_chain(Expr::new(ExprKind::Var(q.clone()), qspan), rest);
        let span = Span::new(cur.span.start, end.end);
        let lam = Expr::new(
            ExprKind::Lambda {
                params: vec![LambdaParam { name: q, ty: None, span: qspan }],
                ret: None,
                body: LambdaBody::Expr(Box::new(body)),
            },
            span,
        );
        nil(span, "#nil.chain", vec![cur, lam])
    }

    /// E213 for a string literal with an unpaired \uD800-\uDFFF escape: TS holds such a string,
    /// a marmot string (UTF-8) cannot, and it never becomes U+FFFD silently.
    pub(crate) fn lone_surrogate_literal(&mut self, span: Span) {
        self.err(
            Diagnostic::new("MARMOT-E213", span, "a string literal with an unpaired UTF-16 surrogate (\\uD800 to \\uDFFF)")
                .ts("A TS string is a list of UTF-16 units, so it can hold half of a character past U+FFFF.")
                .hint("A marmot string holds whole characters only. Write the character (\"\\u{1F600}\" or \"😀\"), both halves together (\"\\ud83d\\ude00\"), or \"\\uFFFD\" if the replacement character is meant. For the number of a code unit use s.codePointAt(i)."),
        );
    }

    pub(crate) fn number(&mut self, value: f64, raw: &str, span: Span, neg: bool) -> Expr {
        let is_float = !raw.starts_with("0x")
            && !raw.starts_with("0X")
            && (raw.contains('.') || raw.contains('e') || raw.contains('E'));
        let v = if neg { -value } else { value };
        // `-0` is a `number`: an `int` has no negative zero, and TS keeps it (`1 / -0`,
        // `Object.is`, `console.log`), so the literal must not become the `int` 0
        if is_float || (neg && v == 0.0) {
            return Expr::new(ExprKind::Float(v), span);
        }
        // exact from the source text (an f64 loses digits past 2^53)
        let text: String = raw.chars().filter(|c| *c != '_').collect();
        let lower = text.to_ascii_lowercase();
        let parsed = if let Some(h) = lower.strip_prefix("0x") {
            i128::from_str_radix(h, 16).ok()
        } else if let Some(o) = lower.strip_prefix("0o") {
            i128::from_str_radix(o, 8).ok()
        } else if let Some(b) = lower.strip_prefix("0b") {
            i128::from_str_radix(b, 2).ok()
        } else {
            lower.parse::<i128>().ok()
        };
        match parsed.map(|n| if neg { -n } else { n }).and_then(|n| i64::try_from(n).ok()) {
            // TS reads the literal as a double: beyond 2^53 it may round
            Some(n) if v.fract() == 0.0 && (n as f64) as i128 != i128::from(n) => {
                let rounded = n as f64;
                let mut d = Diagnostic::new(
                    "MARMOT-E213",
                    span,
                    format!(
                        "in TS {}{raw} becomes {rounded} (a double cannot hold integers beyond 2^53 exactly)",
                        if neg { "-" } else { "" }
                    ),
                )
                .ts("Numbers are doubles, so large integers are rounded silently.")
                .hint("An int holds only values a TS number holds exactly. Use decimal for larger exact numbers.");
                d = match i64::try_from(rounded as i128) {
                    // the value TS reads: same meaning, now written exactly
                    Ok(_) => d.edit(Edit::new(span).t(format!("{rounded}"))),
                    Err(_) => d.fix(format!("dec.lit(\"{n}\")")),
                };
                self.err(d);
                Expr::new(ExprKind::Int(0), span)
            }
            Some(n) if v.fract() == 0.0 => Expr::new(ExprKind::Int(n), span),
            _ => {
                self.err(
                    Diagnostic::new("MARMOT-E213", span, "int is a 64-bit integer (-2^63 to 2^63-1)")
                        .hint("Use decimal for larger exact numbers.")
                        .fix("dec.lit(\"123456789012345678901234567890\")"),
                );
                Expr::new(ExprKind::Int(0), span)
            }
        }
    }

    pub(crate) fn call(&mut self, c: &a::CallExpression, span: Span) -> Expr {
        if c.optional {
            self.optional_call(span);
        }
        let targs: Vec<Ty> = match &c.type_arguments {
            Some(ta) => ta.params.iter().map(|t| self.ty(t)).collect(),
            None => Vec::new(),
        };
        let args = self.args(&c.arguments);
        let kind = match &c.callee {
            a::Expression::Identifier(id) => {
                let name = id.name.as_str();
                // `String(x)` is the template `${x}` (both use ToString)
                if let (true, [arg], true) = (name == "String", args.as_slice(), targs.is_empty()) {
                    if !matches!(c.arguments[0], a::Argument::SpreadElement(_)) {
                        let kind =
                            ExprKind::Template { quasis: vec![String::new(), String::new()], exprs: vec![arg.clone()] };
                        return Expr::new(kind, span);
                    }
                }
                // `Number(s)`, `parseInt(s, radix?)`, `parseFloat(s)`: exact ECMAScript text-to-number
                let conv = match name {
                    "Number" => Some("str.parseNumber"),
                    "parseInt" => Some("str.parseInt"),
                    "parseFloat" => Some("str.parseFloat"),
                    _ => None,
                };
                if let (Some(f), true) = (conv, targs.is_empty()) {
                    if !c.arguments.iter().any(|a| matches!(a, a::Argument::SpreadElement(_))) {
                        return Expr::new(ExprKind::StdCall { name: f.into(), args, targs }, span);
                    }
                }
                // `isNaN(x)` / `isFinite(x)` on a number are `Number.isNaN` / `Number.isFinite`
                // (the globals convert their argument first; a non-number argument is E201)
                if let (true, [_], true, false) = (
                    matches!(name, "isNaN" | "isFinite"),
                    args.as_slice(),
                    targs.is_empty(),
                    c.arguments.first().is_some_and(|a| matches!(a, a::Argument::SpreadElement(_))),
                ) {
                    let recv = Expr::new(ExprKind::Var("Number".into()), sp(id.span));
                    return Expr::new(
                        ExprKind::Method { recv: Box::new(recv), name: name.to_string(), args, targs },
                        span,
                    );
                }
                if FORBIDDEN_GLOBALS.contains(&name) {
                    self.err(global_diag(name, sp(id.span)));
                }
                ExprKind::Call { name: name.to_string(), args, targs }
            }
            a::Expression::StaticMemberExpression(m) if matches!((&m.object, m.property.name.as_str()), (a::Expression::Identifier(o), "stringify") if o.name == "JSON") =>
            {
                return self.json_stringify(c, args, span);
            }
            a::Expression::StaticMemberExpression(m) => {
                // `Number.parseInt` and `Number.parseFloat` are the globals
                if let (a::Expression::Identifier(o), "parseInt" | "parseFloat") = (&m.object, m.property.name.as_str())
                {
                    if o.name == "Number" && targs.is_empty() {
                        let f = format!("str.{}", m.property.name);
                        return Expr::new(ExprKind::StdCall { name: f, args, targs }, span);
                    }
                }
                if let a::Expression::Identifier(o) = &m.object {
                    if let Some(d) = member_global_diag(o.name.as_str(), m.property.name.as_str(), &args, span) {
                        self.err(d);
                        let recv = Expr::new(ExprKind::Var(o.name.to_string()), sp(o.span));
                        return Expr::new(
                            ExprKind::Method {
                                recv: Box::new(recv),
                                name: m.property.name.as_str().to_string(),
                                // the arguments are dropped: the program is refused here, and an arrow function
                                // among them would only add an error about its parameter types
                                args: Vec::new(),
                                targs,
                            },
                            span,
                        );
                    }
                }
                let mut recv = self.expr(&m.object);
                // `xs.flat(2)` with a literal depth: `flat()` that many times (`flat(0)` is a copy)
                if let ("flat", [Expr { kind: ExprKind::Int(depth @ 0..=8), .. }]) =
                    (m.property.name.as_str(), args.as_slice())
                {
                    let call = |recv: Expr, name: &str, args: Vec<Expr>| {
                        Expr::new(
                            ExprKind::Method { recv: Box::new(recv), name: name.into(), args, targs: Vec::new() },
                            span,
                        )
                    };
                    if *depth == 0 {
                        return call(recv, "slice", vec![Expr::new(ExprKind::Int(0), span)]);
                    }
                    for _ in 0..*depth {
                        recv = call(recv, "flat", Vec::new());
                    }
                    return recv;
                }
                ExprKind::Method { recv: Box::new(recv), name: m.property.name.as_str().to_string(), args, targs }
            }
            a::Expression::Super(_) => {
                self.err(Diagnostic::new("MARMOT-E103", span, "`super` does not exist"));
                ExprKind::Int(0)
            }
            // `make()(x)`, `fs[0](x)`, `(f)(x)`: a function value
            other => {
                if !targs.is_empty() {
                    self.generics(span);
                }
                let callee = self.expr(other);
                ExprKind::Apply { callee: Box::new(callee), args }
            }
        };
        Expr::new(kind, span)
    }
}

impl<'s> Lower<'s> {
    /// `JSON.stringify(value)`, `JSON.stringify(value, null, space)` with a literal `space`:
    /// `#js.stringify(value, gap)` (the checker adds the description of `value`).
    fn json_stringify(&mut self, c: &a::CallExpression, mut args: Vec<Expr>, span: Span) -> Expr {
        let nil_like = |e: &Expr| matches!(&e.kind, ExprKind::StdCall { name, .. } if name == "#nil.null" || name == "#nil.undefined");
        let bad = |l: &mut Self, at: Span, msg: &str, fix: &str| {
            l.err(
                Diagnostic::new("MARMOT-E108", at, msg.to_string())
                    .ts("JSON.stringify(value, replacer, space) takes a replacer and any space.")
                    .hint("The replacer is always null here, and space is a number or string written in the call.")
                    .fix(fix.to_string()),
            );
        };
        if args.is_empty() || args.len() > 3 || c.arguments.iter().any(|x| matches!(x, a::Argument::SpreadElement(_))) {
            bad(self, span, "JSON.stringify takes a value, then null and a space", "JSON.stringify(value, null, 2)");
            return Expr::new(ExprKind::Str(String::new()), span);
        }
        if args.len() > 1 && !nil_like(&args[1]) {
            bad(self, args[1].span, "a replacer for JSON.stringify is not supported", "JSON.stringify(value, null, 2)");
        }
        let gap = match args.get(2).map(|g| (&g.kind, g.span)) {
            None => String::new(),
            Some((ExprKind::Int(n), _)) => " ".repeat((*n).clamp(0, 10) as usize),
            Some((ExprKind::Float(x), _)) if x.is_finite() => " ".repeat(x.trunc().clamp(0.0, 10.0) as usize),
            Some((ExprKind::Str(s), at)) => {
                // JSON.stringify uses the first 10 UTF-16 units of the space; a cut inside a
                // character past U+FFFF would leave a lone surrogate, which a marmot string cannot hold
                let units: Vec<u16> = s.encode_utf16().take(10).collect();
                String::from_utf16(&units).unwrap_or_else(|_| {
                    bad(
                        self,
                        at,
                        "the space of JSON.stringify is cut inside a character past U+FFFF (a lone UTF-16 surrogate)",
                        "JSON.stringify(value, null, 2)",
                    );
                    String::new()
                })
            }
            Some((_, at)) if nil_like(&args[2]) => {
                let _ = at;
                String::new()
            }
            Some((_, at)) => {
                bad(
                    self,
                    at,
                    "the space of JSON.stringify must be a number or string written in the call",
                    "JSON.stringify(value, null, 2)",
                );
                String::new()
            }
        };
        let value = args.swap_remove(0);
        Expr::new(
            ExprKind::StdCall {
                name: "#js.stringify".into(),
                args: vec![value, Expr::new(ExprKind::Str(gap), span)],
                targs: Vec::new(),
            },
            span,
        )
    }
}
