use super::*;

impl Checker {
    pub(crate) fn field_ty(&mut self, rt: &Ty, f: &str, span: Span, recv: &Expr) -> Ty {
        let r = self.resolve(rt);
        match &r {
            Ty::Unknown => return Ty::Unknown,
            // TS `.length`: UTF-16 code units (`str.charCount` counts code points)
            Ty::Str | Ty::StrLit(_) if f == "length" => return Ty::Int,
            t if f == "length" && is_str_union(t) => return Ty::Int,
            Ty::Array(_) | Ty::Typed(_) | Ty::BitSet if f == "length" => return Ty::Int,
            Ty::Coll(k, ..) if f == "length" && *k != CollKind::Lines => return Ty::Int,
            Ty::Map(..) if f == "size" => return Ty::Int,
            _ => {}
        }
        let vars = self.variants(&r);
        let mut out: Vec<Ty> = Vec::new();
        let mut missing = false;
        for v in &vars {
            match v {
                Ty::Record(fs) => match fs.iter().find(|(n, _)| n == f) {
                    Some((_, t)) => out.push(t.clone()),
                    None => missing = true,
                },
                Ty::Unknown => {}
                _ => missing = true,
            }
        }
        if !missing && !out.is_empty() {
            return Ty::union(out);
        }
        let is_opt_res = matches!(r, Ty::Option(_) | Ty::Null(_) | Ty::Result(..))
            || (vars.len() > 1
                && vars.iter().all(|v| matches!(v, Ty::Record(fs) if fs.iter().any(|(n, _)| n == "kind"))));
        if is_opt_res && !out.is_empty() {
            let name = match &recv.kind {
                ExprKind::Var(n) => n.clone(),
                _ => "x".into(),
            };
            let (kind, what) = match f {
                "error" => ("err", "err"),
                _ => match r {
                    Ty::Result(..) => ("ok", "ok"),
                    _ => ("some", "some"),
                },
            };
            let first_kind = vars
                .iter()
                .find_map(|v| match v {
                    Ty::Record(fs) if fs.iter().any(|(n, _)| n == f) => {
                        fs.iter().find(|(n, _)| n == "kind").map(|(_, t)| t.show())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| format!("\"{kind}\""));
            if self.kind_refused.contains(&format!("{}\0{name}", self.current_fn)) {
                return Ty::union(out);
            }
            self.err(
                Diagnostic::new("MARMOT-E206", span, format!("`{name}` is read with .{f} before its kind is checked ({})", rt.show()))
                    .ts("Takes the value out trusting it is there (undefined if not).")
                    .hint(format!("First check that kind is \"{what}\"; inside that branch .{f} is available. Only const variables and parameters are narrowed."))
                    .fix(format!("if ({name}.kind === {first_kind}) {{ ... {name}.{f} ... }}")),
            );
            return Ty::union(out);
        }
        if let Some((null, inner)) = self.nullable(rt) {
            let word = if null { "null" } else { "undefined" };
            let ts = if matches!(recv.kind, ExprKind::Index(..)) {
                "xs[i] is T in TS even past the end (then it is undefined at run time)."
            } else {
                "Reading a field of a value that may be missing."
            };
            self.err(
                Diagnostic::new(
                    "MARMOT-E206",
                    span,
                    format!("`.{f}` read from a value that may be {word} ({} | {word})", inner.show()),
                )
                .ts(ts)
                .hint(format!("Check it first (`if (x !== {word})`), or read with ?. (undefined when missing) and give a fallback with ??."))
                .edit(Edit::new(Span::new(recv.span.end, recv.span.end)).t("?")),
            );
            return Ty::Unknown;
        }
        // `r.ok`, `r.isOk`, `o.some` … on a Result or an Option: the shape is `kind`
        if let Some(d) = self.status_field_error(&r, rt, f, span, recv) {
            self.err(d);
            return Ty::Unknown;
        }
        let mut d = Diagnostic::new("MARMOT-E205", span, format!("{} has no field `{f}`", rt.show()));
        let names: Vec<String> = match &r {
            Ty::Record(fs) => fs.iter().map(|(n, _)| n.clone()).collect(),
            _ => Vec::new(),
        };
        let texty = |t: &Ty| {
            matches!(t, Ty::Str | Ty::StrLit(_))
                || matches!(t, Ty::Union(i) if i.iter().all(|x| matches!(x, Ty::StrLit(_))))
        };
        if texty(&r) && matches!(f, "message" | "code" | "name" | "reason" | "text") {
            d = d
                .hint(format!(
                    "{} is plain text (one of a few fixed words), not a record: use the value itself.",
                    rt.show()
                ))
                .edit(Edit::new(span).s(recv.span));
        } else if let Ty::Typed(k) = &r {
            d = d
                .hint(format!(
                    "{} has only `length` in marmot: its memory is never shared, so there is no buffer, byteOffset or byteLength (bytes: length * {}); `t.buffer` is written only in a postMessage transfer list.",
                    k.name(),
                    k.size()
                ))
                .fix("t.length");
        } else if names.is_empty() {
            d = d.hint("Only the fields written in the type can be read.");
        } else {
            let near = names
                .iter()
                .find(|n| n.to_lowercase() == f.to_lowercase() || n.starts_with(f) || f.starts_with(n.as_str()));
            d = d.hint(format!("The fields of {} are: {}.", rt.show(), names.join(", ")));
            if let Some(n) = near {
                d = d.edit(Edit::new(Span::new(span.end - f.len() as u32, span.end)).t(n.clone()));
            } else {
                d = d.fix(format!("use one of: {}", names.join(", ")));
            }
        }
        self.err(d);
        Ty::Unknown
    }

    /// The error for a TS-library habit on a `Result` / `Option` (`.ok`, `.isErr`, `.some` …):
    /// names the real shape and gives the exact `kind` test.
    fn status_field_error(&mut self, r: &Ty, rt: &Ty, f: &str, span: Span, recv: &Expr) -> Option<Diagnostic> {
        let (is_result, is_opt) = (matches!(r, Ty::Result(..)), matches!(r, Ty::Option(_) | Ty::Null(_)));
        if !is_result && !is_opt {
            return None;
        }
        let kind = match (f, is_result) {
            ("ok" | "isOk" | "success" | "succeeded", true) => "ok",
            ("isErr" | "isError" | "failed" | "failure", true) => "err",
            ("some" | "isSome" | "has" | "present" | "exists", false) => "some",
            ("none" | "isNone" | "empty", false) => "none",
            _ => return None,
        };
        let ExprKind::Var(name) = &recv.kind else { return None };
        self.kind_refused.insert(format!("{}\0{name}", self.current_fn));
        let shape = if is_result {
            "Result is { kind: \"ok\", value } | { kind: \"err\", error }"
        } else {
            "Option is { kind: \"some\", value } | { kind: \"none\" }"
        };
        // the method-call form `r.isOk()` is not this error (E205 on methods); here `r.ok`
        Some(
            Diagnostic::new("MARMOT-E205", span, format!("{} has no field `{f}`: a {shape}", rt.show()))
                .ts("Libraries often return { ok, value, error }; marmot's Result has no `ok` field.")
                .hint(format!("Test the kind: `{name}.kind === \"{kind}\"`. Inside that branch `.value` / `.error` are available."))
                .edit(Edit::new(span).t(format!("({name}.kind === \"{kind}\")"))),
        )
    }

    pub(crate) fn record_lit(&mut self, fields: &mut [RecField], want: Option<&Ty>, span: Span) -> Ty {
        // pick the expected record (a union variant chosen by a literal discriminant)
        let mut target: Option<Vec<(String, Ty)>> = None;
        if let Some(w) = want {
            let vars = self.variants(w);
            let recs: Vec<Vec<(String, Ty)>> =
                vars.iter().filter_map(|v| if let Ty::Record(fs) = v { Some(fs.clone()) } else { None }).collect();
            if recs.len() == 1 {
                target = recs.into_iter().next();
            } else if recs.len() > 1 {
                for f in fields.iter() {
                    if let RecField::Field(n, v) = f {
                        if let ExprKind::Str(lit) = &v.kind {
                            let hit: Vec<&Vec<(String, Ty)>> = recs
                                .iter()
                                .filter(|fs| fs.iter().any(|(fname, t)| fname == n && *t == Ty::StrLit(lit.clone())))
                                .collect();
                            if hit.len() == 1 {
                                target = Some(hit[0].clone());
                                break;
                            }
                        }
                    }
                }
            }
        }
        let mut out: Vec<(String, Ty)> = Vec::new();
        let mut explicit: Vec<String> = Vec::new();
        for f in fields.iter_mut() {
            match f {
                RecField::Spread(x) => {
                    let t = self.infer(x, None);
                    match self.expand(&t) {
                        Ty::Record(fs) => {
                            for (n, t) in fs {
                                out.retain(|(o, _)| *o != n);
                                out.push((n, t));
                            }
                        }
                        Ty::Unknown => {}
                        other => self.err(
                            Diagnostic::new(
                                "MARMOT-E201",
                                x.span,
                                format!("only records can be spread into a record (got {})", other.show()),
                            )
                            .hint("Narrow a union by its kind before spreading it."),
                        ),
                    }
                }
                RecField::Field(n, x) => {
                    if explicit.contains(n) {
                        self.err(Diagnostic::new("MARMOT-E214", x.span, format!("field `{n}` appears twice")));
                    }
                    explicit.push(n.clone());
                    let fw =
                        target.as_ref().and_then(|fs| fs.iter().find(|(fname, _)| fname == n)).map(|(_, t)| t.clone());
                    let t = match &fw {
                        Some(w) => self.expect(x, w),
                        None => {
                            let t = self.infer(x, None);
                            if target.is_some() {
                                t
                            } else {
                                widen(&t)
                            }
                        }
                    };
                    if contains_cap(&t) {
                        self.err(cap_leak(x.span, "put in a record"));
                    }
                    if t == Ty::Regex {
                        self.err(regex_pos(x.span));
                    }
                    let t = fw.unwrap_or(t);
                    out.retain(|(o, _)| o != n);
                    out.push((n.clone(), t));
                }
            }
        }
        // a missing property that may be undefined (`a?: T`) is undefined, as in TS
        if let Some(fs) = &target {
            for (n, t) in fs {
                if !out.iter().any(|(o, _)| o == n) && matches!(self.resolve(t), Ty::Option(_)) {
                    out.push((n.clone(), t.clone()));
                    let mut none = Expr::new(std_call("#nil.undefined", Vec::new()), span);
                    none.ty = t.clone();
                    self.filled.push((span, n.clone(), none));
                }
            }
        }
        let got = Ty::record(out);
        if let (Some(fs), Ty::Record(gs)) = (&target, &got) {
            let missing: Vec<&String> =
                fs.iter().map(|(n, _)| n).filter(|n| !gs.iter().any(|(g, _)| g == *n)).collect();
            let extra: Vec<&String> = gs.iter().map(|(n, _)| n).filter(|n| !fs.iter().any(|(f, _)| f == *n)).collect();
            if !missing.is_empty() {
                let m: Vec<String> = missing.iter().map(|s| s.to_string()).collect();
                self.err(
                    Diagnostic::new("MARMOT-E201", span, format!("missing fields in record: {}", m.join(", ")))
                        .ts("A missing optional property is undefined.")
                        .hint("Fill every field of a record. For a value that may be missing, give the field an Option type and put none().")
                        .fix(format!("{{ ..., {}: ... }}", m.join(": ..., "))),
                );
                return want.cloned().unwrap_or(got);
            }
            if !extra.is_empty() {
                let m: Vec<String> = extra.iter().map(|s| s.to_string()).collect();
                self.err(
                    Diagnostic::new("MARMOT-E201", span, format!("fields not in the type: {}", m.join(", ")))
                        .hint("Put in only the fields written in the type."),
                );
                return want.cloned().unwrap_or(got);
            }
            let _ = span;
        }
        got
    }

    pub(crate) fn binary(&mut self, op: BinOp, l: &mut Expr, r: &mut Expr, span: Span) -> Ty {
        if matches!(op, BinOp::And | BinOp::Or) {
            // as a value (`const ok = a && b`) TS gives one of the operands: both boolean here
            let word = if op == BinOp::And { "&&" } else { "||" };
            let lt = self.infer(l, Some(&Ty::Bool));
            let (tn, fn_) = self.cond_narrow(l);
            self.narrow_frame_cond(if op == BinOp::And { &tn } else { &fn_ }, l, op == BinOp::And);
            let rt = self.infer(r, Some(&Ty::Bool));
            self.pop();
            for (x, t) in [(&*l, &lt), (&*r, &rt)] {
                if !self.sub(t, &Ty::Bool) && *t != Ty::Unknown {
                    let fix = if op == BinOp::Or {
                        "a ?? fallback  /  a !== \"\" ? a : fallback"
                    } else {
                        "a !== undefined ? b : undefined"
                    };
                    self.err(
                        Diagnostic::new(
                            "MARMOT-E204",
                            x.span,
                            format!("marmot is TS syntax but `{word}` gives only a boolean here (got {})", t.show()),
                        )
                        .ts(format!("As a value, {word} gives one of its operands, not true or false."))
                        .hint(format!("Outside conditions both sides of {word} are boolean. To pick a value, use ?? or a ternary."))
                        .fix(fix),
                    );
                }
            }
            return Ty::Bool;
        }
        let lt = self.infer(l, None);
        let want_r = if self.resolve(&lt) == Ty::Float { Some(Ty::Float) } else { None };
        let rt = self.infer(r, want_r.as_ref());
        let (mut a, mut b) = (self.resolve(&lt), self.resolve(&rt));
        let (mut lt, mut rt) = (lt, rt);
        // `xs[i]` that may be `undefined`, beside a number: NaN in arithmetic, false in `<` … (as in TS)
        if matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem)
            || matches!(op, BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge)
        {
            let (nl, nr) = (self.numeric_option(l, &lt), self.numeric_option(r, &rt));
            let num_side = |t: &Ty| matches!(t, Ty::Int | Ty::Float);
            if (nl.is_some() || nr.is_some()) && (nl.is_some() || num_side(&a)) && (nr.is_some() || num_side(&b)) {
                if let Some(inner) = nl {
                    self.option_as_float(l, &inner);
                    (lt, a) = (Ty::Float, Ty::Float);
                }
                if let Some(inner) = nr {
                    self.option_as_float(r, &inner);
                    (rt, b) = (Ty::Float, Ty::Float);
                }
            }
        }
        if matches!(op, BinOp::Eq | BinOp::Ne) && self.option_equality(l, r, &a, &b) {
            return Ty::Bool;
        }
        // TS has one number type (a double): an `int` beside a `number`, and both sides of
        // `/`, are computed as doubles (every `int` is an exact double, so nothing changes)
        let num = |t: &Ty| matches!(t, Ty::Int | Ty::Float);
        let arith = !matches!(op, BinOp::And | BinOp::Or);
        if arith && num(&a) && num(&b) && (a != b || (op == BinOp::Div && a == Ty::Int)) {
            for (x, xt) in [(&mut *l, &mut lt), (&mut *r, &mut rt)] {
                if self.resolve(xt) == Ty::Int {
                    self.coerce(x, &Ty::Int, &Ty::Float);
                    *xt = Ty::Float;
                }
            }
            (a, b) = (Ty::Float, Ty::Float);
        }
        let strish = |t: &Ty| {
            matches!(t, Ty::Str | Ty::StrLit(_))
                || matches!(t, Ty::Union(i) if i.iter().all(|x| matches!(x, Ty::Str | Ty::StrLit(_))))
        };
        // `"n = " + n`: TS turns the number or boolean into text, as a template does
        if op == BinOp::Add && (strish(&a) != strish(&b)) {
            let other = if strish(&a) { &b } else { &a };
            if matches!(other, Ty::Int | Ty::Float | Ty::Bool) {
                let x = if strish(&a) { &mut *r } else { &mut *l };
                wrap(x, Ty::Str, |v| ExprKind::Template { quasis: vec![String::new(), String::new()], exprs: vec![v] });
                return Ty::Str;
            }
            // a value that may be missing: `undefined` or `null` when it is
            if let Ty::Option(inner) | Ty::Null(inner) = other {
                let inner = self.resolve(inner);
                let prim = matches!(inner, Ty::Int | Ty::Float | Ty::Bool) || strish(&inner);
                if prim {
                    let null = matches!(other, Ty::Null(_));
                    let x = if strish(&a) { &mut *r } else { &mut *l };
                    let xspan = x.span;
                    let flag = Expr { kind: ExprKind::Bool(null), span: xspan, ty: Ty::Bool };
                    wrap(x, Ty::Str, |v| std_call("#nil.text", vec![v, flag]));
                    return Ty::Str;
                }
            }
        }
        // `a < b` on strings: TS compares UTF-16 code units, as `str.cmp` does
        if matches!(op, BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge) && strish(&a) && strish(&b) {
            let span_l = l.span;
            let left = std::mem::replace(&mut *l, Expr::new(ExprKind::Int(0), span_l));
            let right = std::mem::replace(&mut *r, Expr { kind: ExprKind::Int(0), span: span_l, ty: Ty::Int });
            *l = Expr { kind: std_call("str.cmp", vec![left, right]), span: span_l, ty: Ty::Int };
            return Ty::Bool;
        }
        // the operands' own source, when both are written out (not made by lowering `x++`)
        let sides = (l.span.end <= r.span.start
            && span.start <= l.span.start
            && r.span.end <= span.end
            && l.span.start < l.span.end
            && r.span.start < r.span.end)
            .then_some((l.span, r.span));
        self.binary_typed(op, &a, &b, span, &lt, &rt, sides)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn binary_typed(
        &mut self,
        op: BinOp,
        a: &Ty,
        b: &Ty,
        span: Span,
        lt: &Ty,
        rt: &Ty,
        sides: Option<(Span, Span)>,
    ) -> Ty {
        if *a == Ty::Unknown || *b == Ty::Unknown {
            return if matches!(op, BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge | BinOp::Eq | BinOp::Ne) {
                Ty::Bool
            } else {
                Ty::Unknown
            };
        }
        let strish = |t: &Ty| {
            matches!(t, Ty::Str | Ty::StrLit(_))
                || matches!(t, Ty::Union(i) if i.iter().all(|x| matches!(x, Ty::Str | Ty::StrLit(_))))
        };
        let num = |t: &Ty| matches!(t, Ty::Int | Ty::Float);
        match op {
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => {
                if *a == Ty::Decimal || *b == Ty::Decimal {
                    self.err(dec_op(span, op.text()));
                    return Ty::Decimal;
                }
                if op == BinOp::Add && (strish(a) || strish(b)) {
                    if strish(a) && strish(b) {
                        return Ty::Str;
                    }
                    self.err(
                        Diagnostic::new(
                            "MARMOT-E204",
                            span,
                            format!(
                                "cannot join a string and {} with +",
                                if strish(a) { rt.show() } else { lt.show() }
                            ),
                        )
                        .ts("\"a\" + 1 becomes \"a1\" (automatic conversion).")
                        .hint("Use a template to put other values into text.")
                        .fix("`count: ${n}`"),
                    );
                    return Ty::Str;
                }
                if num(a) && num(b) && a == b {
                    return a.clone();
                }
                self.err(Diagnostic::new(
                    "MARMOT-E201",
                    span,
                    format!("{} cannot be used with {} and {}", op.text(), lt.show(), rt.show()),
                ));
                Ty::Unknown
            }
            BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                if *a == Ty::Decimal || *b == Ty::Decimal {
                    self.err(dec_op(span, op.text()));
                } else if strish(a) || strish(b) {
                    let mut d = Diagnostic::new("MARMOT-E204", span, "strings are not compared with < or >")
                        .ts("String < compares UTF-16 units; for digit strings \"10\" < \"9\" is true.")
                        .hint("str.cmp(a, b) returns -1, 0 or 1 in the same UTF-16 order.")
                        .fix("str.cmp(a, b) < 0");
                    if let (Some((ls, rs)), true) = (sides, strish(a) && strish(b)) {
                        // the same order as TS's operator: same result
                        d = d.edit(Edit::new(span).t("str.cmp(").s(ls).t(", ").s(rs).t(format!(") {} 0", op.text())));
                    }
                    self.err(d);
                } else if !(num(a) && num(b)) {
                    self.err(Diagnostic::new(
                        "MARMOT-E201",
                        span,
                        format!("{} applies only to int and float ({}, {})", op.text(), lt.show(), rt.show()),
                    ));
                }
                Ty::Bool
            }
            BinOp::Eq | BinOp::Ne => {
                let prim = |t: &Ty| matches!(t, Ty::Int | Ty::Float | Ty::Bool) || strish(t);
                if *a == Ty::Decimal || *b == Ty::Decimal {
                    self.err(dec_op(span, op.text()));
                } else if !prim(a) || !prim(b) {
                    let bad = if prim(a) { b } else { a };
                    let bad_show = if prim(a) { rt.show() } else { lt.show() };
                    let nullable = |t: &Ty| matches!(t, Ty::Option(_) | Ty::Null(_));
                    let d = if nullable(a) && nullable(b) {
                        Diagnostic::new(
                            "MARMOT-E209",
                            span,
                            format!("{} and {} cannot be compared with {}", lt.show(), rt.show(), op.text()),
                        )
                        .ts("null === undefined is false, so the two missing values differ.")
                        .hint("Compare each side with null / undefined on its own first.")
                        .fix("a === null ? b === undefined : a === b")
                    } else if nullable(bad) {
                        let inner = match bad {
                            Ty::Option(i) | Ty::Null(i) => self.resolve(i).show(),
                            _ => String::new(),
                        };
                        Diagnostic::new(
                            "MARMOT-E209",
                            span,
                            format!("{bad_show} can be compared with {} only against a {inner} or null/undefined", op.text()),
                        )
                        .hint("A value that may be missing is compared with a plain value of its own type (`x === \"a\"`), or with null/undefined.")
                        .fix(format!("x {} <a {inner} value>", op.text()))
                    } else if matches!(bad, Ty::Result(..)) || matches!(self.variants(bad).as_slice(), [_, _, ..]) {
                        Diagnostic::new(
                            "MARMOT-E209",
                            span,
                            format!("{bad_show} cannot be compared with {}: it is a union of records", op.text()),
                        )
                        .ts("=== on objects compares identity (same object), never the content.")
                        .hint("Compare the `kind` field to tell the cases apart, then the fields you need.")
                        .fix("a.kind === \"ok\"")
                    } else if matches!(bad, Ty::Typed(_)) {
                        Diagnostic::new(
                            "MARMOT-E209",
                            span,
                            format!("{bad_show} cannot be compared with {}: typed arrays have no value ===", op.text()),
                        )
                        .ts("=== on typed arrays compares identity (same object).")
                        .hint("Compare the elements as arrays.")
                        .fix("equals([...a], [...b])")
                    } else {
                        Diagnostic::new(
                            "MARMOT-E209",
                            span,
                            format!(
                                "{bad_show} cannot be compared with {}: records, arrays and maps have no value ===",
                                op.text()
                            ),
                        )
                        .ts("=== on records and arrays compares identity (same object).")
                        .hint("To compare values use equals(a, b); to compare one field use a.field === b.field.")
                        .fix("equals(a, b)")
                    };
                    self.err(d);
                } else if strish(a) && strish(b) {
                    let lits = |t: &Ty| -> Option<Vec<Ty>> {
                        match t {
                            Ty::StrLit(_) => Some(vec![t.clone()]),
                            Ty::Union(i) if i.iter().all(|x| matches!(x, Ty::StrLit(_))) => Some(i.clone()),
                            _ => None,
                        }
                    };
                    if let (Some(x), Some(y)) = (lits(a), lits(b)) {
                        if !x.iter().any(|t| y.contains(t)) {
                            self.err(
                                Diagnostic::new(
                                    "MARMOT-E201",
                                    span,
                                    format!("{} and {} can never be equal", lt.show(), rt.show()),
                                )
                                .hint("The value is not in the literal union. Check the spelling."),
                            );
                        }
                    }
                } else if !(a == b || (num(a) && num(b) && a == b)) {
                    let msg = "MARMOT-E201";
                    self.err(
                        Diagnostic::new(msg, span, format!("cannot compare {} and {}", lt.show(), rt.show()))
                            .hint("Both sides must have the same type."),
                    );
                }
                Ty::Bool
            }
            BinOp::And | BinOp::Or => Ty::Bool,
        }
    }
}
