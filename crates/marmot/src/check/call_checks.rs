use super::*;

impl Checker {
    /// `db.findBy(t, "field", value)`: a literal name of a primitive field of the row type, and a
    /// value of that field's type.
    pub(crate) fn check_find_by(&mut self, table: &Expr, field: &Expr, value: &Expr) {
        let Ty::Table(row) = self.resolve(&table.ty) else { return };
        let ExprKind::Str(name) = &field.kind else {
            self.err(
                Diagnostic::new("MARMOT-E201", field.span, "the field name of findBy must be a string literal")
                    .hint("The checker verifies that the row type has the field and that the value has its type.")
                    .fix("db.findBy(todos, \"done\", false)"),
            );
            return;
        };
        let Ty::Record(fs) = self.resolve(&row) else { return };
        let Some((_, ft)) = fs.iter().find(|(n, _)| n == name) else {
            self.err(Diagnostic::new("MARMOT-E205", field.span, format!("{} has no field `{name}`", row.show())));
            return;
        };
        let ft = self.resolve(ft);
        let prim = matches!(ft, Ty::Int | Ty::Float | Ty::Bool | Ty::Str | Ty::StrLit(_))
            || matches!(&ft, Ty::Union(i) if i.iter().all(|x| matches!(x, Ty::StrLit(_))));
        if !prim {
            self.err(
                Diagnostic::new(
                    "MARMOT-E201",
                    field.span,
                    format!("findBy works only on fields of primitive types (`{name}`: {})", ft.show()),
                )
                .hint("Search by int, float, boolean or string fields, and filter the rest with filter."),
            );
            return;
        }
        let want = if matches!(ft, Ty::StrLit(_) | Ty::Union(_)) { Ty::Str } else { ft.clone() };
        if !self.sub(&value.ty, &want) {
            self.err(Diagnostic::new(
                "MARMOT-E201",
                value.span,
                format!("`{name}` is {}, but the value is {}", ft.show(), value.ty.show()),
            ));
        }
    }

    /// `http.match(req, method, "/todos/:id")`: `Option<{ id: string }>`, one field per `:name`
    /// of the pattern, which must be a string literal.
    pub(crate) fn route_type(&mut self, args: &[Expr], span: Span) -> Ty {
        let Some(ExprKind::Str(pattern)) = args.get(2).map(|a| &a.kind) else {
            self.err(
                Diagnostic::new("MARMOT-E201", span, "the pattern of http.match must be a string literal")
                    .hint("The `:name` segments of the pattern become the fields of the result record.")
                    .fix("http.match(req, \"GET\", \"/todos/:id\")"),
            );
            return Ty::opt(Ty::Record(Vec::new()));
        };
        let mut names: Vec<String> = Vec::new();
        for seg in pattern.split('/') {
            if let Some(n) = seg.strip_prefix(':') {
                if n.is_empty() || names.iter().any(|x| x == n) {
                    self.err(Diagnostic::new(
                        "MARMOT-E201",
                        args[2].span,
                        format!("`:{n}` in the http.match pattern is empty or appears twice"),
                    ));
                    continue;
                }
                names.push(n.to_string());
            }
        }
        names.sort();
        Ty::opt(Ty::Record(names.into_iter().map(|n| (n, Ty::Str)).collect()))
    }

    /// The `#class` values of the error class type `class` and the classes below it.
    pub(crate) fn class_labels(&self, class: &Ty) -> Vec<String> {
        let r = self.resolve(class);
        let mut out: Vec<String> = self
            .variants(&r)
            .iter()
            .filter_map(|v| match v {
                Ty::Record(fs) => fs.iter().find(|(n, _)| n == crate::errors::CLASS_FIELD).and_then(|(_, t)| match t {
                    Ty::StrLit(s) => Some(s.clone()),
                    _ => None,
                }),
                _ => None,
            })
            .collect();
        out.sort();
        out
    }

    /// `x instanceof C`: `x` is an error and `C` an error class.
    pub(crate) fn instance_of(&mut self, x: &mut Expr, class: &Ty, span: Span) -> Ty {
        let t = self.infer(x, None);
        self.validate_ty(class, span, false);
        if self.class_labels(class).is_empty() {
            self.err(
                Diagnostic::new("MARMOT-E114", span, format!("instanceof takes an error class (got {})", class.show()))
                    .ts("Checks the class of a value at run time.")
                    .hint("Values other than errors have known types; split a union by its kind field.")
                    .fix("if (shape.kind === \"circle\") { ... }"),
            );
        } else if t != Ty::Unknown && !self.sub(&t, &crate::errors::error_ty()) {
            self.err(
                Diagnostic::new("MARMOT-E114", x.span, format!("instanceof works only on errors (got {})", t.show()))
                    .hint("Values other than errors have known types; split a union by its kind field.")
                    .fix("if (shape.kind === \"circle\") { ... }"),
            );
        }
        Ty::Bool
    }

    /// Does `t` reach the type `me` inside a function type (`in_fn`: already inside one)?
    pub(crate) fn fn_reaches(&self, t: &Ty, me: &str, seen: &mut BTreeSet<String>, in_fn: bool) -> bool {
        match t {
            Ty::Named(n) | Ty::App(n, _) => {
                if n == me && in_fn {
                    return true;
                }
                let key = format!("{}{}", t.show(), in_fn);
                if !seen.insert(key) {
                    return false;
                }
                if let Ty::App(_, xs) = t {
                    if xs.iter().any(|x| self.fn_reaches(x, me, seen, in_fn)) {
                        return true;
                    }
                }
                match self.resolve(t) {
                    Ty::Named(_) | Ty::App(..) | Ty::Unknown => false,
                    body => self.fn_reaches(&body, me, seen, in_fn),
                }
            }
            Ty::Fn(ps, r) => ps.iter().chain(std::iter::once(&**r)).any(|x| self.fn_reaches(x, me, seen, true)),
            Ty::Array(x) | Ty::Option(x) | Ty::Null(x) | Ty::Table(x) | Ty::WorkerScope(x) => {
                self.fn_reaches(x, me, seen, in_fn)
            }
            Ty::Map(a, b) | Ty::Result(a, b) | Ty::Worker(a, b) | Ty::Coll(_, a, b) => {
                self.fn_reaches(a, me, seen, in_fn) || self.fn_reaches(b, me, seen, in_fn)
            }
            Ty::Record(fs) => fs.iter().any(|(_, x)| self.fn_reaches(x, me, seen, in_fn)),
            Ty::Union(xs) => xs.iter().any(|x| self.fn_reaches(x, me, seen, in_fn)),
            _ => false,
        }
    }

    /// Does a value of type `t` hold a function value?
    pub(crate) fn holds_fn(&self, t: &Ty, seen: &mut BTreeSet<String>) -> bool {
        self.holds(t, &|t| matches!(t, Ty::Fn(..)), seen)
    }

    /// Whether a value of type `t` can hold a typed array (anywhere inside).
    pub(crate) fn holds_typed(&self, t: &Ty) -> bool {
        self.holds(t, &|t| matches!(t, Ty::Typed(_)), &mut BTreeSet::new())
    }

    /// Whether a value of type `t` can hold a value whose type `hit` picks.
    fn holds(&self, t: &Ty, hit: &dyn Fn(&Ty) -> bool, seen: &mut BTreeSet<String>) -> bool {
        if hit(t) {
            return true;
        }
        match t {
            Ty::Array(x) | Ty::Option(x) | Ty::Null(x) | Ty::Table(x) | Ty::WorkerScope(x) => self.holds(x, hit, seen),
            Ty::Map(a, b) | Ty::Result(a, b) => self.holds(a, hit, seen) || self.holds(b, hit, seen),
            Ty::Record(fs) => fs.iter().any(|(_, x)| self.holds(x, hit, seen)),
            Ty::Union(xs) => xs.iter().any(|x| self.holds(x, hit, seen)),
            Ty::Named(_) | Ty::App(..) => {
                if !seen.insert(t.show()) {
                    return false;
                }
                match self.resolve(t) {
                    Ty::Named(_) | Ty::App(..) => false,
                    body => self.holds(&body, hit, seen),
                }
            }
            _ => false,
        }
    }

    /// E201 for a typed array given to `equals` or `json.encode` (they work on plain data).
    fn typed_data(&mut self, name: &str, args: &[Expr], span: Span) {
        if args.iter().any(|a| self.holds_typed(&a.ty)) {
            let fix = if name == "equals" { "equals([...a], [...b])" } else { "json.encode([...t])" };
            self.err(
                Diagnostic::new("MARMOT-E201", span, format!("{name} cannot take a typed array"))
                    .hint("A typed array is not plain data in marmot. Spread it into an array first.")
                    .fix(fix),
            );
        }
    }

    /// A type `json.decode` can read: data only, with no type parameter left.
    pub(crate) fn plain_data(&self, t: &Ty, seen: &mut Vec<String>) -> bool {
        match t {
            Ty::Int | Ty::Float | Ty::Decimal | Ty::Bool | Ty::Str | Ty::StrLit(_) => true,
            Ty::Array(x) | Ty::Option(x) | Ty::Null(x) => self.plain_data(x, seen),
            // a Map with number keys or a Set has no JSON object form
            Ty::Map(a, b) if self.resolve(a) == Ty::Float || **b == Ty::Never => false,
            Ty::Map(a, b) | Ty::Result(a, b) => self.plain_data(a, seen) && self.plain_data(b, seen),
            Ty::Record(fs) => fs.iter().all(|(_, x)| self.plain_data(x, seen)),
            Ty::Union(xs) => xs.iter().all(|x| self.plain_data(x, seen)),
            Ty::Named(n) | Ty::App(n, _) if self.classes.contains(n) => false,
            Ty::Worker(..)
            | Ty::WorkerScope(_)
            | Ty::Writer
            | Ty::BitSet
            | Ty::Coll(..)
            | Ty::TextEncoder
            | Ty::TextDecoder => false,
            Ty::Named(_) | Ty::App(..) => {
                let key = t.show();
                if seen.contains(&key) {
                    return true;
                }
                seen.push(key);
                match self.resolve(t) {
                    Ty::Unknown => false,
                    body => self.plain_data(&body, seen),
                }
            }
            _ => false,
        }
    }

    /// Extra rules of specific std functions.
    pub(crate) fn std_extra(&mut self, name: &str, args: &[Expr], t: &Ty, span: Span) {
        match name {
            "Math.abs" | "Math.sign" | "Math.min" | "Math.max" => {
                if !matches!(self.resolve(t), Ty::Int | Ty::Float | Ty::Unknown) {
                    self.err(
                        Diagnostic::new("MARMOT-E201", span, format!("{name} takes int or float (got {})", t.show()))
                            .hint("The arguments are all int or all float. Convert with toFloat(n) to mix them."),
                    );
                }
            }
            "list.binarySearch" => {
                let elem = args.first().map(|a| self.resolve(&a.ty));
                if let Some(Ty::Array(el)) = elem {
                    if !matches!(self.resolve(&el), Ty::Int | Ty::Float | Ty::Str | Ty::StrLit(_) | Ty::Unknown) {
                        self.err(
                            Diagnostic::new(
                                "MARMOT-E201",
                                span,
                                format!("list.binarySearch needs an array of int, number or string (got {})", el.show()),
                            )
                            .hint("Search an array of records by building the array of keys first: list.binarySearch(xs.map((x) => x.id), id).")
                            .fix("list.binarySearch(ids, id)"),
                        );
                    }
                }
            }
            "list.sortByKey" => {
                if let Some(ExprKind::Lambda { ret: Some(key), .. }) = args.get(1).map(|f| &f.kind) {
                    if !matches!(self.resolve(key), Ty::Int | Ty::Float | Ty::Str | Ty::Unknown) {
                        self.err(
                            Diagnostic::new(
                                "MARMOT-E201",
                                span,
                                format!("list.sortByKey needs an int, number or string key (got {})", key.show()),
                            )
                            .hint("For other keys sort with toSorted and a compare function.")
                            .fix("list.sortByKey(xs, (x) => x.id)"),
                        );
                    }
                }
            }
            "json.encode" | "json.toWriter" => {
                self.typed_data(name, args, span);
                let value = if name == "json.toWriter" { args.get(1) } else { args.first() };
                if value.is_some_and(|a| self.holds_fn(&a.ty, &mut BTreeSet::new())) {
                    self.err(
                        Diagnostic::new("MARMOT-E201", span, format!("{name} cannot take a function value"))
                            .ts("JSON.stringify leaves functions out.")
                            .hint("Encode only the data fields.")
                            .fix("json.encode({ name: x.name })"),
                    );
                }
                if value.is_some_and(|a| contains_param(&a.ty)) {
                    self.err(
                        Diagnostic::new(
                            "MARMOT-E201",
                            span,
                            format!("{name} cannot take a value whose type contains a type parameter (T)"),
                        )
                        .hint(
                            "JSON and database boundaries need concrete types. Call it outside generic functions, with a value of a concrete type.",
                        ),
                    );
                }
            }
            "json.decode" => {
                let Ty::Result(want, _) = t else { return };
                if matches!(**want, Ty::Unknown) {
                    return;
                }
                if !self.plain_data(want, &mut Vec::new()) {
                    self.err(
                        Diagnostic::new(
                            "MARMOT-E201",
                            span,
                            format!("json.decode cannot read {}", want.show()),
                        )
                        .hint("The target type must be a concrete data type (numbers, strings, booleans, decimal, arrays, Map, records, unions). Not type parameters, functions, capabilities, regular expressions, tables or classes (make class values with new).")
                        .fix("json.decode<{ title: string }>(text)"),
                    );
                }
            }
            "dec.lit" => {
                let ok = matches!(args.first().map(|a| &a.kind), Some(ExprKind::Str(s)) if is_decimal_text(s));
                if !ok {
                    self.err(
                        Diagnostic::new("MARMOT-E213", span, "dec.lit takes a decimal literal string")
                            .hint("Convert text received at run time with dec.parse(s) (Option<decimal>).")
                            .fix("dec.lit(\"0.10\")"),
                    );
                }
            }
            "table" => {
                if let Ty::Table(row) = t {
                    if contains_param(row) {
                        self.err(Diagnostic::new(
                            "MARMOT-E201",
                            span,
                            "the row type of table cannot contain a type parameter (T)",
                        ));
                    }
                    let ok = matches!(self.expand(row), Ty::Record(ref fs) if fs.iter().any(|(n, ft)| n == "id" && *ft == Ty::Str));
                    if !ok {
                        self.err(
                            Diagnostic::new(
                                "MARMOT-E201",
                                span,
                                format!("the row type of Table needs an id: string field (got {})", row.show()),
                            )
                            .fix("type Note = { id: string; ... };  const notes: Table<Note> = table(\"notes\");"),
                        );
                    }
                }
                if !matches!(args.first().map(|a| &a.kind), Some(ExprKind::Str(_))) {
                    self.err(
                        Diagnostic::new("MARMOT-E213", span, "the table name must be a string literal")
                            .fix("table(\"notes\")"),
                    );
                }
            }
            "http.match" => {
                for a in args.iter().skip(1) {
                    if !matches!(a.kind, ExprKind::Str(_)) {
                        self.err(
                            Diagnostic::new(
                                "MARMOT-E213",
                                a.span,
                                "the method and path of http.match must be string literals",
                            )
                            .fix("http.match(req, \"GET\", \"/v1/notes/:id\")"),
                        );
                    }
                }
            }
            "equals" => {
                self.typed_data(name, args, span);
                if let Some(a) = args.first() {
                    if matches!(
                        self.resolve(&a.ty),
                        Ty::Fn(..)
                            | Ty::Regex
                            | Ty::Table(_)
                            | Ty::Worker(..)
                            | Ty::WorkerScope(_)
                            | Ty::Writer
                            | Ty::BitSet
                            | Ty::Coll(..)
                            | Ty::TextEncoder
                            | Ty::TextDecoder
                    ) {
                        self.err(Diagnostic::new("MARMOT-E201", span, "equals compares only data values"));
                    }
                }
            }
            _ => {}
        }
        for a in args {
            let allowed = matches!(name, "split" | "test" | "replace" | "replaceAll");
            if let (true, Ty::Regex, ExprKind::Regex { pattern, flags }) = (allowed, &a.ty, &a.kind) {
                let replace = matches!(name, "replace" | "replaceAll");
                let global = flags.contains('g');
                let named = pattern.contains("(?<")
                    && pattern
                        .match_indices("(?<")
                        .any(|(i, _)| !matches!(pattern.as_bytes().get(i + 3), Some(b'=' | b'!')));
                if global && !replace {
                    // `/x/g.test(s)` remembers where it stopped in TS; `split` ignores the flag
                    self.err(
                        Diagnostic::new(
                            "MARMOT-E115",
                            a.span,
                            format!("the flag `g` is only used with replace and replaceAll, not {name}"),
                        )
                        .ts("A /x/g regular expression remembers where its last match ended (lastIndex).")
                        .hint("Remove the g: `re.test(s)` and `s.split(re)` look at the whole text each time.")
                        .fix(format!("/{pattern}/")),
                    );
                } else if replace && name == "replaceAll" && !global {
                    self.err(
                        Diagnostic::new(
                            "MARMOT-E115",
                            a.span,
                            "replaceAll with a regular expression needs the g flag (TS throws without it)",
                        )
                        .hint("Add g to replace every match, or use replace(/…/, …) for the first match only.")
                        .fix(format!("/{pattern}/g")),
                    );
                } else if replace && named {
                    self.err(
                        Diagnostic::new("MARMOT-E115", a.span, "named groups are not supported in replace")
                            .hint("Use numbered groups ( … ) and $1, $2 in the replacement.")
                            .fix("s.replace(/(a)(b)/, \"$2$1\")"),
                    );
                }
            } else if a.ty == Ty::Regex {
                self.err(regex_pos(a.span));
            }
        }
    }
}
