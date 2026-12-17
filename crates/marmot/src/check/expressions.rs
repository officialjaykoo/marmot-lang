use super::*;

impl Checker {
    // ---------- expressions ----------

    /// Checks `e` against `want`; converts it where TS has the same value (`coerce`), else
    /// reports a mismatch.
    pub fn expect(&mut self, e: &mut Expr, want: &Ty) -> Ty {
        let t = self.infer(e, Some(want));
        if !self.sub(&t, want) && self.coerce(e, &t, want) {
            return want.clone();
        }
        self.mismatch(e, &t, want);
        t
    }

    pub(crate) fn mismatch(&mut self, e: &Expr, t: &Ty, want: &Ty) {
        if !self.sub(t, want) {
            if let Some(d) = self.shape_mismatch(e, t, want) {
                self.err(d);
                return;
            }
            let mut d = Diagnostic::new(
                "MARMOT-E201",
                e.span,
                format!("type mismatch: expected {}, got {}", want.show(), t.show()),
            );
            if matches!(e.kind, ExprKind::Index(..))
                && matches!(self.resolve(t), Ty::Option(_))
                && !matches!(self.resolve(want), Ty::Option(_))
            {
                d = d
                    .hint("`xs[i]` is undefined outside the array, as in TS. Give a default, or loop with `i < xs.length` so the position is known to exist.")
                    .fix("xs[i] ?? 0");
            } else if matches!(want, Ty::Named(n) if n == "Json") && e.span.start < e.span.end {
                d = d
                    .hint("`Json` is the type of a JSON value. Turn data (a record, an array, a Map, a number or text) into one with json.encode(value).")
                    .fix("json.encode(value)")
                    .edit(Edit::new(e.span).t("json.encode(").s(e.span).t(")"));
            } else if matches!(self.resolve(want), Ty::Option(_)) && !matches!(self.resolve(t), Ty::Option(_)) {
                d = d.hint("Where an Option<T> is expected, put some(value) or none().").fix("some(value)");
            } else if matches!(self.resolve(want), Ty::Result(..)) && !matches!(self.resolve(t), Ty::Result(..)) {
                d = d.hint("Where a Result<T, E> is expected, put ok(value) or err(error).").fix("return ok(value);");
            } else if self.resolve(want) == Ty::Int && self.resolve(t) == Ty::Float {
                d = d.hint("An int holds only integers; a number (float) may have a fraction. Declare the place as number, or round explicitly.").fix("Math.trunc(x)  or  x: number");
            } else if want == &Ty::Decimal && *t == Ty::Int {
                d = d.code_hint("MARMOT-E203", "Convert an int to decimal with dec.fromInt(n).", "dec.fromInt(n)");
            }
            if d.edit.is_none() && e.span.start < e.span.end {
                d = self.mismatch_edit(d, e, t, want);
            }
            self.err(d);
        }
    }

    /// An exact replacement for a plain type mismatch, where one exists (text for a number,
    /// `ok(..)` / `err(..)` for a Result, a default for a value that may be missing, the allowed
    /// words for a literal union).
    fn mismatch_edit(&mut self, d: Diagnostic, e: &Expr, t: &Ty, want: &Ty) -> Diagnostic {
        let (rt, rw) = (self.resolve(t), self.resolve(want));
        let strish = |t: &Ty| matches!(t, Ty::Str | Ty::StrLit(_));
        if strish(&rw) && matches!(rt, Ty::Int | Ty::Float | Ty::Bool) {
            return d
                .hint("A number or boolean becomes text only through a template.")
                .edit(Edit::new(e.span).t("`${").s(e.span).t("}`"));
        }
        if let Ty::Result(ok, er) = &rw {
            let (ok, er) = (ok.clone(), er.clone());
            if !matches!(rt, Ty::Result(..)) {
                if self.sub(t, &ok) {
                    return d.edit(Edit::new(e.span).t("ok(").s(e.span).t(")"));
                }
                if self.sub(t, &er) {
                    return d.edit(Edit::new(e.span).t("err(").s(e.span).t(")"));
                }
            }
        }
        if let (Ty::Option(i) | Ty::Null(i), false) = (&rt, matches!(rw, Ty::Option(_) | Ty::Null(_))) {
            let inner = self.resolve(i);
            let dflt = match inner {
                Ty::Int | Ty::Float if self.sub(&inner, &rw) => Some("0"),
                Ty::Bool if self.sub(&inner, &rw) => Some("false"),
                Ty::Str | Ty::StrLit(_) if self.sub(&inner, &rw) && strish(&rw) => Some("\"\""),
                _ => None,
            };
            if let Some(dflt) = dflt {
                return d
                    .hint("This value may be missing (undefined/null). Give a fallback with ??, or check it first.")
                    .edit(Edit::new(e.span).s(e.span).t(format!(" ?? {dflt}")).changing_ts(
                        "the fallback is a guess: check it is the value you want when the value is missing",
                    ));
            }
        }
        if let (Ty::StrLit(got), Ty::StrLit(_) | Ty::Union(_)) = (&rt, &rw) {
            let words: Vec<String> = match &rw {
                Ty::StrLit(w) => vec![w.clone()],
                Ty::Union(i) => {
                    i.iter().filter_map(|x| if let Ty::StrLit(w) = x { Some(w.clone()) } else { None }).collect()
                }
                _ => Vec::new(),
            };
            if !words.is_empty() {
                let list = words.iter().map(|w| format!("\"{w}\"")).collect::<Vec<_>>().join(" | ");
                let near = words.iter().find(|w| w.starts_with(got.as_str()) || got.starts_with(w.as_str()));
                let d = d.hint(format!(
                    "The type allows only: {list}. For a Result test the kind (`r.kind === \"ok\"`), not the value."
                ));
                return match near {
                    Some(w) => d.edit(Edit::new(e.span).t(format!("\"{w}\""))),
                    None => d.fix(format!("one of {list}")),
                };
            }
        }
        d
    }

    pub fn infer(&mut self, e: &mut Expr, want: Option<&Ty>) -> Ty {
        let raw = std::mem::take(&mut self.raw);
        let t = self.infer_inner(e, want);
        e.ty = t.clone();
        if !raw && matches!(e.kind, ExprKind::Var(_) | ExprKind::Field(..)) {
            if let Some(vt) = self.present_value(e, &t) {
                wrap(e, vt.clone(), |x| std_call("#nil.value", vec![x]));
                return vt;
            }
        }
        t
    }

    /// The value inside `e` when `e` was checked not to be null/undefined (`x !== null`): its
    /// type is then the `some` variant and the path is marked (`narrow_nil`).
    pub(crate) fn present_value(&self, e: &Expr, t: &Ty) -> Option<Ty> {
        let (root, path) = ref_path(e)?;
        if !self.lookup(&root)?.some.contains(&path) {
            return None;
        }
        some_value(&self.resolve(t))
    }

    /// `a?.b` where b may be null (`T | null | undefined`) as `T | null` (`a?.b ?? null`), for
    /// `??` and `== null`, which treat both as missing.
    pub(crate) fn flatten_nil(&self, e: &mut Expr, t: &Ty) -> Ty {
        let Ty::Option(x) = self.resolve(t) else { return t.clone() };
        if !matches!(self.resolve(&x), Ty::Null(_)) {
            return t.clone();
        }
        let span = e.span;
        let null = Expr { kind: std_call("#nil.null", Vec::new()), span, ty: (*x).clone() };
        let lam = Expr {
            kind: ExprKind::Lambda {
                params: Vec::new(),
                ret: Some((*x).clone()),
                body: LambdaBody::Expr(Box::new(null)),
            },
            span,
            ty: Ty::fun(Vec::new(), (*x).clone()),
        };
        wrap(e, (*x).clone(), |a| std_call("#nil.or", vec![a, lam]));
        *x
    }

    /// (null?, inner type) of a type that may be missing: `T | null` or `T | undefined`.
    pub(crate) fn nullable(&self, t: &Ty) -> Option<(bool, Ty)> {
        match self.resolve(t) {
            Ty::Null(x) => Some((true, *x)),
            Ty::Option(x) => Some((false, *x)),
            _ => None,
        }
    }

    /// `null`, `undefined`, `x === null`, `a ?? b`, `a?.b` (lowered to `#nil.*`).
    pub(crate) fn nil_call(&mut self, e: &mut Expr, want: Option<&Ty>) -> Ty {
        let t = self.nil_call_inner(e, want);
        // `a ?? b` where `a` cannot be missing (an `xs[i]` known to exist): TS gives `a`
        if self.or_is_left {
            self.or_is_left = false;
            if let ExprKind::StdCall { name, args, .. } = &mut e.kind {
                if name == "#nil.or" && args.len() == 2 {
                    let left = args.swap_remove(0);
                    *e = left;
                }
            }
        }
        t
    }

    fn nil_call_inner(&mut self, e: &mut Expr, want: Option<&Ty>) -> Ty {
        let span = e.span;
        let ExprKind::StdCall { name, args, .. } = &mut e.kind else { return Ty::Unknown };
        let name = name.clone();
        match (name.as_str(), &mut args[..]) {
            // already checked (a template part)
            ("#nil.text", [_, _]) => Ty::Str,
            ("#nil.null" | "#nil.undefined", []) => {
                let null = name == "#nil.null";
                let word = if null { "null" } else { "undefined" };
                let other = if null { "undefined" } else { "null" };
                match want.map(|w| self.resolve(w)) {
                    Some(Ty::Null(x)) if null => Ty::Null(x),
                    Some(Ty::Option(x)) if !null => Ty::Option(x),
                    Some(Ty::Unknown) => Ty::Unknown,
                    Some(w @ (Ty::Null(_) | Ty::Option(_))) => {
                        self.err(
                            Diagnostic::new(
                                "MARMOT-E201",
                                span,
                                format!("type mismatch: expected {}, got {word}", w.show()),
                            )
                            .ts("null and undefined are different values; TS keeps them apart too.")
                            .hint(format!("This place holds {other} when the value is missing."))
                            .edit(Edit::new(span).t(other)),
                        );
                        Ty::Unknown
                    }
                    Some(w) => {
                        self.err(
                            Diagnostic::new(
                                "MARMOT-E201",
                                span,
                                format!("type mismatch: expected {}, got {word}", w.show()),
                            )
                            .hint(format!("Only a type written with `| {word}` holds {word}."))
                            .fix(format!("let x: {} | {word} = {word};", w.show())),
                        );
                        Ty::Unknown
                    }
                    None => {
                        self.err(
                            Diagnostic::new("MARMOT-E211", span, format!("`{word}` here has no type"))
                                .ts(format!("let x = {word}; gives x the type any (or {word})."))
                                .hint("Write the type of the variable.")
                                .fix(format!("let best: string | {word} = {word};")),
                        );
                        Ty::Unknown
                    }
                }
            }
            ("#nil.is" | "#nil.isNull" | "#nil.isUndefined", [x]) => {
                self.raw = true;
                let t = self.infer(x, None);
                let t = if name == "#nil.is" { self.flatten_nil(x, &t) } else { t };
                let r = self.resolve(&t);
                let word = if name == "#nil.isNull" { "null" } else { "undefined" };
                let ok = match (&r, name.as_str()) {
                    (Ty::Null(_), "#nil.isNull" | "#nil.is") | (Ty::Option(_), "#nil.isUndefined" | "#nil.is") => true,
                    (Ty::Unknown, _) => true,
                    // already checked: the narrowed `some`/`none` variant
                    (Ty::Record(fs), _) => {
                        fs.first().is_some_and(|(k, _)| k == "kind")
                            && matches!(fs.first().map(|f| &f.1), Some(Ty::StrLit(l)) if l == "some" || l == "none")
                            && x.ty != Ty::Unknown
                    }
                    _ => false,
                };
                if !ok {
                    let d = match &r {
                        Ty::Null(_) | Ty::Option(_) => {
                            let other = if word == "null" { "undefined" } else { "null" };
                            Diagnostic::new(
                                "MARMOT-E201",
                                span,
                                format!("{} is never {word}: its type is {}", "this value", t.show()),
                            )
                            .ts(format!("Comparing with {word} is always false here; TS does not catch it."))
                            .hint(format!("A missing value of this type is {other}. Compare with {other}, or use `== null` for both."))
                            .fix(format!("x !== {other}"))
                        }
                        _ => Diagnostic::new(
                            "MARMOT-E201",
                            span,
                            format!("this value is never null or undefined: its type is {}", t.show()),
                        )
                        .hint("Only a type written with `| null` or `| undefined` may be missing. Remove the check.")
                        .fix("if (x !== undefined) { ... }  where  x: T | undefined"),
                    };
                    self.err(d);
                }
                Ty::Bool
            }
            ("#nil.any", []) => {
                self.err(
                    Diagnostic::new("MARMOT-E104", span, "`== null` compares only a value with null or undefined")
                        .fix("x == null"),
                );
                Ty::Unknown
            }
            ("#nil.value", [x]) => {
                self.raw = true;
                let t = self.infer(x, None);
                match self.resolve(&t) {
                    Ty::Null(v) | Ty::Option(v) => *v,
                    r => some_value(&r).unwrap_or(Ty::Unknown),
                }
            }
            ("#nil.or", [a, b]) => {
                let t = self.infer(a, None);
                let t = self.flatten_nil(a, &t);
                let Some((_, inner)) = self.nullable(&t) else {
                    // TS accepts it and gives the left side: so does marmot
                    self.lambda(b, &[], &Ty::Unknown);
                    self.or_is_left = t != Ty::Unknown;
                    return t;
                };
                // the right side: of the same type (`a ?? 0`), or again missing (`a ?? b ?? 0`)
                let bt = match &b.kind {
                    ExprKind::Lambda { body: LambdaBody::Expr(x), .. } if nil_lit(x).is_some() => t.clone(),
                    ExprKind::Lambda { body: LambdaBody::Expr(x), .. } => {
                        let x = (**x).clone();
                        self.trial_type(&x)
                    }
                    _ => Ty::Unknown,
                };
                let rt = if self.nullable(&bt).is_some() { t.clone() } else { inner };
                self.lambda(b, &[], &rt);
                rt
            }
            ("#nil.chain", [a, lam]) => {
                let t = self.infer(a, None);
                let Some((_, inner)) = self.nullable(&t) else {
                    if t != Ty::Unknown {
                        let q = a.span;
                        self.err(
                            Diagnostic::new(
                                "MARMOT-E201",
                                span,
                                format!("`?.` on a value that is never null or undefined: its type is {}", t.show()),
                            )
                            .ts("?. would always go on.")
                            .hint("Write `.` instead of `?.`.")
                            .edit(Edit::new(Span::new(q.end, q.end + 2)).t(".")),
                        );
                    }
                    return Ty::Unknown;
                };
                let ft = self.lambda(lam, &[inner], &Ty::Var(u32::MAX));
                let Ty::Fn(_, body) = ft else { return Ty::Unknown };
                match self.resolve(&body) {
                    // `a?.b` where b may be undefined: one undefined either way
                    Ty::Option(x) => Ty::Option(x),
                    // `a?.b` where b may be null: undefined, null or a value
                    Ty::Null(x) => Ty::opt(Ty::Null(x)),
                    Ty::Unknown => Ty::Unknown,
                    other => Ty::opt(other),
                }
            }
            _ => {
                for a in args.iter_mut() {
                    self.infer(a, None);
                }
                self.err(Diagnostic::new("MARMOT-E205", span, format!("unknown standard function `{name}`")));
                Ty::Unknown
            }
        }
    }

    pub(crate) fn infer_inner(&mut self, e: &mut Expr, want: Option<&Ty>) -> Ty {
        let span = e.span;
        let want_r = want.map(|w| self.resolve(w));
        match &mut e.kind {
            ExprKind::Int(_) => {
                if want_r == Some(Ty::Float) {
                    Ty::Float
                } else {
                    Ty::Int
                }
            }
            ExprKind::Float(_) => Ty::Float,
            ExprKind::Bool(_) => Ty::Bool,
            ExprKind::Str(s) => Ty::StrLit(s.clone()),
            ExprKind::Regex { .. } => Ty::Regex,
            ExprKind::Template { exprs, .. } => {
                for x in exprs.iter_mut() {
                    let t = self.infer(x, None);
                    let r = self.resolve(&t);
                    let prim = |c: &Self, t: &Ty| {
                        let r = c.resolve(t);
                        matches!(r, Ty::Int | Ty::Float | Ty::Bool | Ty::Str | Ty::StrLit(_) | Ty::Unknown)
                            || matches!(&r, Ty::Union(items) if items.iter().all(|i| matches!(i, Ty::StrLit(_) | Ty::Str)))
                    };
                    // a value that may be missing is written as TS writes it: `undefined` or `null`
                    if let Ty::Option(inner) | Ty::Null(inner) = &r {
                        if prim(self, inner) && **inner != Ty::Never {
                            let null = matches!(r, Ty::Null(_));
                            let xspan = x.span;
                            let v = std::mem::replace(x, Expr::new(ExprKind::Bool(false), xspan));
                            let flag = Expr { kind: ExprKind::Bool(null), span: xspan, ty: Ty::Bool };
                            *x = Expr { kind: std_call("#nil.text", vec![v, flag]), span: xspan, ty: Ty::Str };
                            continue;
                        }
                    }
                    let ok = prim(self, &r);
                    if !ok {
                        let fix = if r == Ty::Decimal {
                            "`${dec.toString(price)}`"
                        } else if matches!(r, Ty::Typed(_)) {
                            // TS writes a typed array as its join(",")
                            "`${t.join()}`"
                        } else {
                            "`${json.toString(value)}`"
                        };
                        self.err(
                            Diagnostic::new("MARMOT-E204", x.span, format!("a template cannot contain {}", t.show()))
                                .ts("A template turns any value into text with toString().")
                                .hint("Templates take only string, int, float and boolean.")
                                .fix(fix),
                        );
                    }
                }
                Ty::Str
            }
            ExprKind::Var(name) => {
                let name = name.clone();
                match self.lookup(&name).cloned() {
                    Some(v) => {
                        if matches!(v.ty, Ty::Cap(_)) && self.allowed_cap != Some(span) {
                            self.err(cap_leak(span, "used as a value"));
                        }
                        v.ty
                    }
                    None => {
                        if FORBIDDEN_GLOBALS.contains(&name.as_str())
                            || matches!(name.as_str(), "null" | "this" | "new")
                        {
                            Ty::Unknown
                        } else if self.fns.contains_key(&name) {
                            self.fn_as_value(e, want_r.as_ref())
                        } else if self.local_fns.contains(&name) || stdlib::global_fn(&name).is_some() {
                            self.err(
                                Diagnostic::new(
                                    "MARMOT-E113",
                                    span,
                                    format!("the function `{name}` cannot be used as a value"),
                                )
                                .hint("Functions are only called. To pass one, wrap it in an arrow function.")
                                .fix(format!("items.map((x) => {name}(x))")),
                            );
                            Ty::Unknown
                        } else {
                            self.err(unknown_name(span, &name));
                            Ty::Unknown
                        }
                    }
                }
            }
            ExprKind::Field(recv, _)
                if matches!(&recv.kind, ExprKind::Var(ns)
                    if stdlib::NAMESPACES.contains(&ns.as_str()) && self.lookup(ns).is_none()) =>
            {
                self.call(e, want)
            }
            ExprKind::Field(recv, f) => {
                let f = f.clone();
                let mut rt = self.infer(recv, None);
                if self.is_row_read(recv) {
                    self.row_of(recv);
                    rt = recv.ty.clone();
                }
                self.field_ty(&rt, &f, span, recv)
            }
            ExprKind::Index(recv, idx) => {
                let mut rt = self.infer(recv, None);
                if self.is_row_read(recv) {
                    self.row_of(recv);
                    rt = recv.ty.clone();
                }
                let r = self.resolve(&rt);
                // `pair[0]` on a tuple: its field `0`
                if let (Some(items), ExprKind::Int(i)) = (r.tuple_items(), &idx.kind) {
                    let i = *i;
                    if i < 0 || i as usize >= items.len() {
                        self.err(Diagnostic::new("MARMOT-E205", idx.span, format!("{} has no element {i}", r.show())));
                        return Ty::Unknown;
                    }
                    let t = items[i as usize].clone();
                    let recv = std::mem::replace(&mut **recv, Expr::new(ExprKind::Int(0), span));
                    e.kind = ExprKind::Field(Box::new(recv), i.to_string());
                    return t;
                }
                match r {
                    Ty::Array(t) => {
                        // `xs[1.5]` is undefined in TS (not an index)
                        self.expect_integer(idx, "#num.index");
                        if self.in_range(&self.range_facts.clone(), recv, idx, None) {
                            let (xs, i) = (
                                std::mem::replace(&mut **recv, Expr::new(ExprKind::Int(0), span)),
                                std::mem::replace(&mut **idx, Expr::new(ExprKind::Int(0), span)),
                            );
                            e.kind =
                                ExprKind::StdCall { name: "#arr.get".into(), args: vec![xs, i], targs: Vec::new() };
                            return *t;
                        }
                        Ty::opt(*t)
                    }
                    Ty::Typed(k) => {
                        // `t[1.5]` and positions outside are undefined, as for arrays
                        self.expect_integer(idx, "#num.index");
                        if self.in_range(&self.range_facts.clone(), recv, idx, None) {
                            let (xs, i) = (
                                std::mem::replace(&mut **recv, Expr::new(ExprKind::Int(0), span)),
                                std::mem::replace(&mut **idx, Expr::new(ExprKind::Int(0), span)),
                            );
                            e.kind =
                                ExprKind::StdCall { name: "#arr.get".into(), args: vec![xs, i], targs: Vec::new() };
                            return k.elem();
                        }
                        Ty::opt(k.elem())
                    }
                    Ty::Str | Ty::StrLit(_) => {
                        self.infer(idx, None);
                        self.err(str_index(span).edit(
                            Edit::new(span).s(recv.span).t(".at(").s(idx.span).t(")").changing_ts(
                                "it gives an Option: a missing position is none (undefined in TS) and a negative index counts from the end",
                            ),
                        ));
                        Ty::Unknown
                    }
                    Ty::Map(..) => {
                        self.infer(idx, None);
                        self.err(
                            Diagnostic::new("MARMOT-E205", span, "a Map is not read with [ ]")
                                .hint("m.get(k) returns an Option<V>.")
                                .fix("const n = counts.get(word);"),
                        );
                        Ty::Unknown
                    }
                    Ty::Unknown => {
                        self.infer(idx, None);
                        Ty::Unknown
                    }
                    other => {
                        self.infer(idx, None);
                        self.err(
                            Diagnostic::new("MARMOT-E205", span, format!("{} cannot be read with [ ]", other.show()))
                                .hint("Read record fields with a dot. A collection with open-ended keys is a Map.")
                                .fix("record.field"),
                        );
                        Ty::Unknown
                    }
                }
            }
            ExprKind::Record(fields) => {
                let t = self.record_lit(fields, want, span);
                let filled = std::mem::take(&mut self.filled);
                for (at, n, x) in filled {
                    if at == span {
                        fields.push(RecField::Field(n, x));
                    } else {
                        self.filled.push((at, n, x));
                    }
                }
                t
            }
            // `[a, b]` where a tuple is expected: its record
            ExprKind::Array(items)
                if want_r.as_ref().and_then(|w| w.tuple_items()).is_some_and(|t| t.len() == items.len())
                    && items.iter().all(|i| matches!(i, ArrElem::Item(_))) =>
            {
                let fields = std::mem::take(items)
                    .into_iter()
                    .enumerate()
                    .filter_map(|(i, x)| match x {
                        ArrElem::Item(x) => Some(RecField::Field(i.to_string(), x)),
                        ArrElem::Spread(_) => None,
                    })
                    .collect();
                e.kind = ExprKind::Record(fields);
                self.infer_inner(e, want)
            }
            ExprKind::Array(items) => {
                let elem_want = match &want_r {
                    Some(Ty::Array(t)) => Some((**t).clone()),
                    _ => None,
                };
                let mut elems: Vec<Ty> = Vec::new();
                for it in items.iter_mut() {
                    match it {
                        ArrElem::Item(x) => {
                            let t = match &elem_want {
                                Some(w) => self.expect(x, w),
                                None => self.infer(x, None),
                            };
                            if contains_cap(&t) {
                                self.err(cap_leak(x.span, "put in an array"));
                            }
                            if t == Ty::Regex {
                                self.err(regex_pos(x.span));
                            }
                            elems.push(t);
                        }
                        ArrElem::Spread(x) => {
                            let t = match self.lower_map_iter(x, false) {
                                Some(t) => t,
                                None => self.infer(x, want),
                            };
                            // `[...s]` of a string: its characters, by code point as in TS
                            if matches!(self.resolve(&t), Ty::Str | Ty::StrLit(_)) {
                                wrap(x, Ty::arr(Ty::Str), |v| std_call("str.chars", vec![v]));
                                elems.push(Ty::Str);
                                continue;
                            }
                            // `[...t]` of a typed array: its elements as an array
                            if let Ty::Typed(k) = self.resolve(&t) {
                                wrap(x, Ty::arr(k.elem()), |v| std_call("#ta.toArray", vec![v]));
                                elems.push(k.elem());
                                continue;
                            }
                            // `[...s]` of a Set: its values in insertion order
                            if let Ty::Map(k, v) = self.resolve(&t) {
                                if *v == Ty::Never {
                                    wrap(x, Ty::arr((*k).clone()), |v| std_call("map.keys", vec![v]));
                                    elems.push(*k);
                                    continue;
                                }
                            }
                            match self.resolve(&t) {
                                Ty::Array(inner) => {
                                    if let Some(w) = &elem_want {
                                        if !self.sub(&inner, w) {
                                            self.err(Diagnostic::new(
                                                "MARMOT-E201",
                                                x.span,
                                                format!("expected {}[], got {}", w.show(), t.show()),
                                            ));
                                        }
                                    }
                                    elems.push(*inner)
                                }
                                Ty::Unknown => {}
                                other => self.err(Diagnostic::new(
                                    "MARMOT-E201",
                                    x.span,
                                    format!("only arrays can be spread into an array (got {})", other.show()),
                                )),
                            }
                        }
                    }
                }
                match elem_want {
                    Some(w) => Ty::arr(w),
                    None => {
                        if elems.is_empty() {
                            self.err(cannot_infer(span));
                            return Ty::Unknown;
                        }
                        if self.num_join(&elems) {
                            // `[1, 2.5]` is a number[] (TS): the ints become doubles
                            for it in items.iter_mut() {
                                match it {
                                    ArrElem::Item(x) => {
                                        let t = x.ty.clone();
                                        self.coerce(x, &t, &Ty::Float);
                                    }
                                    ArrElem::Spread(x) => {
                                        let t = x.ty.clone();
                                        self.coerce(x, &t, &Ty::arr(Ty::Float));
                                    }
                                }
                            }
                            return Ty::arr(Ty::Float);
                        }
                        Ty::arr(widen(&self.join(elems)))
                    }
                }
            }
            ExprKind::Binary(op @ (BinOp::Eq | BinOp::Ne), l, r) if nil_lit(l).or(nil_lit(r)).is_some() => {
                // `x === null` / `x !== undefined` / `x == null`: is x present
                let op = *op;
                let (x, lit) = if nil_lit(r).is_some() { (l, nil_lit(r)) } else { (r, nil_lit(l)) };
                let test = match lit {
                    Some("#nil.null") => "#nil.isNull",
                    Some("#nil.undefined") => "#nil.isUndefined",
                    _ => "#nil.is",
                };
                let x = std::mem::replace(&mut **x, Expr::new(ExprKind::Bool(false), span));
                let mut is = Expr::new(std_call(test, vec![x]), span);
                is.ty = Ty::Bool;
                // `x === null` is "not present"
                e.kind = if op == BinOp::Eq { ExprKind::Unary(UnOp::Not, Box::new(is)) } else { is.kind };
                if let ExprKind::Unary(_, inner) = &mut e.kind {
                    self.infer(inner, None);
                    return Ty::Bool;
                }
                self.infer_inner(e, want)
            }
            ExprKind::Binary(op, l, r) => {
                let op = *op;
                self.binary(op, l, r, span)
            }
            ExprKind::Unary(op, x) => match op {
                UnOp::Not => {
                    self.expect_cond(x);
                    Ty::Bool
                }
                UnOp::Neg => {
                    let t = self.infer(x, want);
                    match self.resolve(&t) {
                        Ty::Int => Ty::Int,
                        Ty::Float => Ty::Float,
                        Ty::Decimal => {
                            self.err(dec_op(span, "-"));
                            Ty::Decimal
                        }
                        Ty::Unknown => Ty::Unknown,
                        other => {
                            self.err(Diagnostic::new(
                                "MARMOT-E201",
                                span,
                                format!("- applies only to int and float (got {})", other.show()),
                            ));
                            Ty::Unknown
                        }
                    }
                }
            },
            ExprKind::Cond(c, a, b) => {
                self.expect_cond(c);
                let (tn, en) = self.cond_narrow(c);
                self.narrow_frame_cond(&tn, c, true);
                let ta = match want {
                    Some(w) => self.expect(a, w),
                    None => self.infer(a, None),
                };
                self.pop();
                self.narrow_frame_cond(&en, c, false);
                let tb = match want {
                    Some(w) => self.expect(b, w),
                    None => self.infer(b, None),
                };
                self.pop();
                match want {
                    Some(w) => w.clone(),
                    None if self.num_join(&[ta.clone(), tb.clone()]) => {
                        self.coerce(a, &ta, &Ty::Float);
                        self.coerce(b, &tb, &Ty::Float);
                        Ty::Float
                    }
                    None => {
                        if self.sub(&ta, &tb) {
                            tb
                        } else if self.sub(&tb, &ta) {
                            ta
                        } else {
                            Ty::union(vec![ta, tb])
                        }
                    }
                }
            }
            ExprKind::Lambda { .. } => self.value_lambda(e, want_r.as_ref()),
            // checked again (a receiver checked once more as an argument …): from the lambda
            ExprKind::FnValue { lambda, .. } => {
                let l = (**lambda).clone();
                *e = l;
                self.value_lambda(e, want_r.as_ref())
            }
            ExprKind::Closure { .. } => e.ty.clone(),
            ExprKind::Apply { .. } => self.apply_fn(e),
            ExprKind::StdCall { name, .. } if name.starts_with("#nil.") => self.nil_call(e, want),
            ExprKind::StdCall { name, .. } if name == "#js.stringify" => self.js_stringify(e),
            // `Dir.Up` (the rewriter made it `#enum("Up")` of type `Dir`)
            ExprKind::StdCall { name, args, targs } if name == "#enum" => {
                let (Some(Ty::Named(q)), Some(ExprKind::Str(m))) = (targs.first(), args.first().map(|a| &a.kind))
                else {
                    return Ty::Unknown;
                };
                let (q, m) = (q.clone(), m.clone());
                let shown = q.rsplit(QUAL).next().unwrap_or(&q).to_string();
                match self.enums.get(&q).map(|ms| ms.iter().find(|(n, _)| *n == m).map(|(_, v)| v.kind.clone())) {
                    Some(Some(v)) => {
                        e.kind = v;
                        Ty::Named(q)
                    }
                    Some(None) => {
                        self.err(Diagnostic::new("MARMOT-E205", span, format!("enum {shown} has no member `{m}`")));
                        Ty::Unknown
                    }
                    None => {
                        self.err(
                            Diagnostic::new("MARMOT-E201", span, format!("`{shown}` is a type, not a value"))
                                .hint("Only enum types have members to read (E.A)."),
                        );
                        Ty::Unknown
                    }
                }
            }
            // `Level[x]` (the rewriter made it `#enum.at(x)` of type `Level`): the member's name, or
            // undefined, as TS's reverse mapping; `Dir["Up"]` is the member itself
            ExprKind::StdCall { name, args, targs } if name == "#enum.at" => {
                let (Some(Ty::Named(q)), Some(mut at)) = (targs.first().cloned(), args.first().cloned()) else {
                    return Ty::Unknown;
                };
                let shown = q.rsplit(QUAL).next().unwrap_or(&q).to_string();
                let Some(members) = self.enums.get(&q).cloned() else {
                    self.err(
                        Diagnostic::new("MARMOT-E201", span, format!("`{shown}` is a type, not a value"))
                            .hint("Only enum types have members to read (E.A, E[n])."),
                    );
                    return Ty::Unknown;
                };
                if let ExprKind::Str(_) = &at.kind {
                    e.kind = ExprKind::StdCall { name: "#enum".into(), args: vec![at], targs: vec![Ty::Named(q)] };
                    return self.infer(e, want);
                }
                if members.iter().any(|(_, v)| matches!(v.kind, ExprKind::Str(_))) {
                    self.err(
                        Diagnostic::new(
                            "MARMOT-E205",
                            span,
                            format!("`{shown}` is a string enum: it has no reverse lookup"),
                        )
                        .ts("A string enum has no member named by its value: the result is undefined.")
                        .hint("Use the member (Dir.Up) or its value (the string itself)."),
                    );
                    return Ty::Unknown;
                }
                let t = self.infer(&mut at, None);
                let rt = self.resolve(&t);
                if !matches!(rt, Ty::Int | Ty::Float) {
                    let shown_t = t.show();
                    self.err(Diagnostic::new(
                        "MARMOT-E201",
                        at.span,
                        format!("`{shown}[…]` needs a number, not {shown_t}"),
                    ));
                    return Ty::Unknown;
                }
                if !matches!(at.kind, ExprKind::Var(_) | ExprKind::Int(_) | ExprKind::Float(_)) {
                    self.err(
                        Diagnostic::new(
                            "MARMOT-E205",
                            at.span,
                            format!("`{shown}[…]` takes a name or a number literal"),
                        )
                        .hint("Put the value in a const first.")
                        .fix(format!("const k = …; {shown}[k]")),
                    );
                    return Ty::Unknown;
                }
                // the last member with a value wins, as TS assigns the reverse mapping in order
                let mut seen: Vec<(i64, String)> = Vec::new();
                for (m, v) in &members {
                    if let ExprKind::Int(n) = v.kind {
                        seen.retain(|(k, _)| *k != n);
                        seen.push((n, m.clone()));
                    }
                }
                let mut chain = Expr::new(
                    ExprKind::StdCall { name: "#nil.undefined".into(), args: Vec::new(), targs: Vec::new() },
                    span,
                );
                for (n, m) in seen.into_iter().rev() {
                    let test = Expr::new(
                        ExprKind::Binary(BinOp::Eq, Box::new(at.clone()), Box::new(Expr::new(ExprKind::Int(n), span))),
                        span,
                    );
                    chain = Expr::new(
                        ExprKind::Cond(Box::new(test), Box::new(Expr::new(ExprKind::Str(m), span)), Box::new(chain)),
                        span,
                    );
                }
                *e = chain;
                let want = Ty::Option(Box::new(Ty::Str));
                self.expect(e, &want);
                want
            }
            // `new Set(x)`: the values of an array, or a copy of a Set
            ExprKind::StdCall { name, args, .. } if name == "#set.new" && args.len() == 1 => {
                let t = self.trial_type(&args[0]);
                match self.resolve(&t) {
                    Ty::Array(_) => *name = "#set.from".into(),
                    Ty::Map(_, v) if *v == Ty::Never => *name = "#map.copy".into(),
                    Ty::Unknown => {}
                    other => {
                        self.err(
                            Diagnostic::new(
                                "MARMOT-E201",
                                span,
                                format!("new Set(x) takes an array or a Set (got {})", other.show()),
                            )
                            .fix("new Set(xs)"),
                        );
                        return Ty::Unknown;
                    }
                }
                self.infer(e, want)
            }
            ExprKind::StdCall { name, args, targs } if (name == "#as" || name == "#satisfies") && args.len() == 1 => {
                let to = targs.first().cloned().unwrap_or(Ty::Unknown);
                self.validate_ty(&to, span, false);
                let widen_only = name == "#as";
                let mut x = args.remove(0);
                let t = self.infer(&mut x, Some(&to));
                if !self.sub(&t, &to) && !(widen_only && self.coerce(&mut x, &t, &to)) {
                    let word = if widen_only { "as" } else { "satisfies" };
                    self.err(
                        Diagnostic::new(
                            "MARMOT-E110",
                            span,
                            format!("marmot is TS syntax but `{word}` cannot turn {} into {}", t.show(), to.show()),
                        )
                        .ts("as tells the checker to trust a type it cannot see.")
                        .hint("as only widens (a value already of that type). To narrow, check the value: compare its kind, or test it against undefined.")
                        .fix("if (shape.kind === \"circle\") { ... }"),
                    );
                }
                let out = if widen_only { to } else { t };
                *e = x;
                out
            }
            ExprKind::Call { .. } | ExprKind::Method { .. } | ExprKind::StdCall { .. } => self.call(e, want),
        }
    }

    /// `int`s and `number`s together (at least one `number`): TS sees one number type, so
    /// the `int`s become doubles.
    pub(crate) fn num_join(&self, ts: &[Ty]) -> bool {
        let rs: Vec<Ty> = ts.iter().map(|t| self.resolve(t)).collect();
        rs.iter().all(|t| matches!(t, Ty::Int | Ty::Float)) && rs.contains(&Ty::Float)
    }

    /// The type of values of types `ts` together (array elements): a type that fits in
    /// another one is dropped (`[{ n: 1 }, r]` with `r: R` is `R[]`, as `c ? { n: 1 } : r` is
    /// `R`); what is left is their union.
    pub(crate) fn join(&mut self, ts: Vec<Ty>) -> Ty {
        let mut kept: Vec<Ty> = Vec::new();
        for t in ts {
            if kept.iter().any(|k| self.sub(&t, k)) {
                continue;
            }
            let mut rest = Vec::new();
            for k in kept {
                if !self.sub(&k, &t) {
                    rest.push(k);
                }
            }
            rest.push(t);
            kept = rest;
        }
        Ty::union(kept)
    }
}
