use super::*;

impl Checker {
    // ---------- types ----------

    /// Expands a named alias one level.
    /// The body of the named type `n` (user or standard).
    pub fn alias_body(&self, n: &str) -> Option<Ty> {
        self.types.get(n).cloned().or_else(|| stdlib::std_type(n))
    }

    pub fn resolve(&self, t: &Ty) -> Ty {
        let mut cur = t.clone();
        for _ in 0..MAX_DEPTH {
            match &cur {
                Ty::Named(n) => {
                    if self.type_params.get(n).is_some_and(|p| !p.is_empty()) {
                        return Ty::Unknown;
                    }
                    match self.types.get(n).cloned().or_else(|| stdlib::std_type(n)) {
                        Some(d) => cur = d,
                        None => return Ty::Unknown,
                    }
                }
                Ty::App(n, args) => match (self.types.get(n), self.type_params.get(n)) {
                    (Some(body), Some(ps)) if ps.len() == args.len() => cur = subst_params(body, ps, args),
                    _ => return Ty::Unknown,
                },
                _ => return cur,
            }
        }
        Ty::Unknown
    }

    /// Resolves aliases and turns Option/Result into their union of records.
    pub fn expand(&self, t: &Ty) -> Ty {
        match self.resolve(t) {
            Ty::Option(x) | Ty::Null(x) => Ty::Union(vec![
                Ty::record(vec![("kind".into(), Ty::lit("some")), ("value".into(), (*x).clone())]),
                Ty::record(vec![("kind".into(), Ty::lit("none"))]),
            ]),
            Ty::Result(x, e) => Ty::Union(vec![
                Ty::record(vec![("kind".into(), Ty::lit("ok")), ("value".into(), (*x).clone())]),
                Ty::record(vec![("kind".into(), Ty::lit("err")), ("error".into(), (*e).clone())]),
            ]),
            other => other,
        }
    }

    /// Like `variants`, but each paired with what to keep after narrowing: a class variant
    /// keeps its name (its methods), others their expansion.
    pub(crate) fn variants_kept(&self, t: &Ty) -> Vec<(Ty, Ty)> {
        if let Ty::Named(c) | Ty::App(c, _) = t {
            if self.classes.contains(c) {
                // an error class: the record types of it and the classes below it
                if let Some(body @ (Ty::Union(_) | Ty::Named(_))) = self.types.get(c) {
                    return match body {
                        Ty::Union(items) => items.iter().flat_map(|i| self.variants_kept(i)).collect(),
                        other => self.variants_kept(other),
                    };
                }
                return vec![(t.clone(), self.resolve(t))];
            }
        }
        match self.resolve(t) {
            Ty::Union(items) => items.iter().flat_map(|i| self.variants_kept(i)).collect(),
            Ty::Option(_) | Ty::Null(_) | Ty::Result(..) => {
                self.variants(t).into_iter().map(|v| (v.clone(), v)).collect()
            }
            other => vec![(other.clone(), other)],
        }
    }

    pub(crate) fn variants(&self, t: &Ty) -> Vec<Ty> {
        match self.expand(t) {
            Ty::Union(items) => items.into_iter().flat_map(|i| self.variants(&i)).collect(),
            other => vec![other],
        }
    }

    pub fn sub(&self, a: &Ty, b: &Ty) -> bool {
        self.sub_d(a, b, 0)
    }

    pub(crate) fn sub_d(&self, a: &Ty, b: &Ty, d: u32) -> bool {
        if d > MAX_DEPTH {
            return true;
        }
        let d = d + 1;
        // a tensor type named by an alias (`type Img = Tensor<[28, 28]>`) is the tensor type
        if let Some(a2) = self.tensor_alias(a) {
            return self.sub_d(&a2, b, d);
        }
        if let Some(b2) = self.tensor_alias(b) {
            return self.sub_d(a, &b2, d);
        }
        // a record is not a tensor: only the built-in functions make tensors (the sizes in the
        // type are a claim they keep)
        if self.is_tensor_app(b)
            && !self.is_tensor_app(a)
            && !matches!(a, Ty::Unknown | Ty::Never)
            && self.tensor_mod != Some(self.cur)
        {
            return false;
        }
        if a == b || matches!(a, Ty::Unknown | Ty::Never) || matches!(b, Ty::Unknown) {
            return true;
        }
        if let (Ty::Named(x), Ty::Named(y)) = (a, b) {
            if x == y {
                return true;
            }
        }
        if let (Ty::App(x, xa), Ty::App(y, ya)) = (a, b) {
            // a tensor of sizes known at run time takes any shape; the other way needs a check
            if x == y && xa.len() == ya.len() && x.starts_with(crate::tensor::STD_ID) {
                return xa.iter().zip(ya.iter()).all(|(p, q)| self.sub_d(p, q, d));
            }
            if x == y && xa.len() == ya.len() {
                return xa.iter().zip(ya.iter()).all(|(p, q)| self.sub_d(p, q, d) && self.sub_d(q, p, d));
            }
        }
        // A class type takes only its own instances (made by `new`), as in TS where a plain
        // object lacks the methods.
        if let Ty::Named(y) | Ty::App(y, _) = b {
            if self.classes.contains(y) {
                // an error class is the union of its own record type and those below it
                if let Some(body @ (Ty::Union(_) | Ty::Named(_))) = self.types.get(y) {
                    return self.sub_d(a, body, d);
                }
                return false;
            }
        }
        // a class value keeps its name until it meets a union (which may list the class)
        let a_class = matches!(a, Ty::Named(x) | Ty::App(x, _) if self.classes.contains(x));
        if matches!(a, Ty::Named(_) | Ty::App(..)) && !a_class {
            return self.sub_d(&self.resolve(a), b, d);
        }
        if matches!(b, Ty::Named(_) | Ty::App(..)) {
            return self.sub_d(a, &self.resolve(b), d);
        }
        if a_class && !matches!(b, Ty::Union(_) | Ty::Option(_) | Ty::Null(_) | Ty::Result(..)) {
            return self.sub_d(&self.resolve(a), b, d);
        }
        if let Ty::Union(items) = a {
            return items.iter().all(|i| self.sub_d(i, b, d));
        }
        match (a, b) {
            (Ty::Option(x), Ty::Option(y)) | (Ty::Null(x), Ty::Null(y)) => return self.sub_d(x, y, d),
            // `null` is not `undefined` (TS keeps them apart too)
            (Ty::Option(_), Ty::Null(_)) | (Ty::Null(_), Ty::Option(_)) => return false,
            (Ty::Result(x1, e1), Ty::Result(x2, e2)) => return self.sub_d(x1, x2, d) && self.sub_d(e1, e2, d),
            _ => {}
        }
        if matches!(b, Ty::Union(_) | Ty::Option(_) | Ty::Null(_) | Ty::Result(..)) {
            if matches!(a, Ty::Option(_) | Ty::Null(_) | Ty::Result(..)) {
                return self.sub_d(&self.expand(a), b, d);
            }
            let bv = match self.expand(b) {
                Ty::Union(items) => items,
                other => vec![other],
            };
            return bv.iter().any(|v| self.sub_d(a, v, d));
        }
        if matches!(a, Ty::Option(_) | Ty::Null(_) | Ty::Result(..)) {
            return self.sub_d(&self.expand(a), b, d);
        }
        match (a, b) {
            // tensor dimensions: equal, or one of them only known at run time
            (Ty::StrLit(_), _) | (_, Ty::StrLit(_)) if a.is_dim() || b.is_dim() => {
                a.is_dim() && b.is_dim() && b.is_any_dim()
            }
            (Ty::StrLit(_), Ty::Str) => true,
            (Ty::Array(x), Ty::Array(y)) => self.sub_d(x, y, d),
            (Ty::Table(x), Ty::Table(y)) | (Ty::WorkerScope(x), Ty::WorkerScope(y)) => {
                self.sub_d(x, y, d) && self.sub_d(y, x, d)
            }
            (Ty::Coll(k1, a1, b1), Ty::Coll(k2, a2, b2)) if k1 == k2 => {
                self.sub_d(a1, a2, d) && self.sub_d(a2, a1, d) && self.sub_d(b1, b2, d) && self.sub_d(b2, b1, d)
            }
            (Ty::Worker(a1, b1), Ty::Worker(a2, b2)) => {
                self.sub_d(a1, a2, d) && self.sub_d(a2, a1, d) && self.sub_d(b1, b2, d) && self.sub_d(b2, b1, d)
            }
            (Ty::Map(k1, v1), Ty::Map(k2, v2)) => {
                self.sub_d(k1, k2, d) && self.sub_d(k2, k1, d) && self.sub_d(v1, v2, d)
            }
            (Ty::Record(f1), Ty::Record(f2)) => {
                f1.len() == f2.len()
                    && f1.iter().zip(f2.iter()).all(|((n1, t1), (n2, t2))| n1 == n2 && self.sub_d(t1, t2, d))
            }
            // the same number of parameters: a closure is called with exactly its own
            (Ty::Fn(p1, r1), Ty::Fn(p2, r2)) => {
                p1.len() == p2.len()
                    && p1.iter().zip(p2.iter()).all(|(x, y)| self.sub_d(y, x, d))
                    && self.sub_d(r1, r2, d)
            }
            _ => false,
        }
    }

    pub(crate) fn is_tensor_app(&self, t: &Ty) -> bool {
        matches!(t, Ty::App(n, _) if n.starts_with(crate::tensor::STD_ID))
    }

    /// `Tensor<…>` itself for a name that stands for it.
    pub(crate) fn tensor_alias(&self, t: &Ty) -> Option<Ty> {
        let mut cur = t.clone();
        for _ in 0..8 {
            let Ty::Named(n) = &cur else { break };
            let body = self.types.get(n)?.clone();
            if self.type_params.get(n).is_some_and(|p| !p.is_empty()) {
                return None;
            }
            cur = body;
        }
        if self.is_tensor_app(&cur) && cur != *t {
            Some(cur)
        } else {
            None
        }
    }

    /// Validates a type written in source: names exist, no capability inside data.
    pub(crate) fn validate_ty(&mut self, t: &Ty, span: Span, cap_ok: bool) {
        match t {
            Ty::App(n, args) => {
                match self.type_params.get(n).map(|p| p.len()) {
                    Some(k) if k == args.len() && k > 0 => {}
                    Some(k) => self.err(
                        Diagnostic::new(
                            "MARMOT-E212",
                            span,
                            format!("`{}` needs {k} type arguments (got {})", local_name(n), args.len()),
                        )
                        .fix(format!("{}<...>", local_name(n))),
                    ),
                    None if n == "Tensor" || n.ends_with("/Tensor") => self.use_feature("tensor", "Tensor", span),
                    None => self.err(
                        Diagnostic::new("MARMOT-E200", span, format!("unknown generic type: {}", local_name(n)))
                            .fix(format!("type {}<T> = {{ ... }};", local_name(n))),
                    ),
                }
                for a in args.clone() {
                    self.validate_ty(&a, span, false);
                }
            }
            Ty::Named(n) if self.type_params.get(n).is_some_and(|p| !p.is_empty()) => {
                let k = self.type_params.get(n).map(|p| p.len()).unwrap_or(0);
                self.err(
                    Diagnostic::new(
                        "MARMOT-E212",
                        span,
                        format!("generic type `{}` needs {k} type arguments", local_name(n)),
                    )
                    .fix(format!("{}<int>", local_name(n))),
                );
            }
            Ty::Named(n) => {
                if !self.types.contains_key(n) && stdlib::std_type(n).is_none() {
                    if n == "Tensor" || n.ends_with("/Tensor") {
                        self.use_feature("tensor", "Tensor", span);
                        return;
                    }
                    self.err(
                        Diagnostic::new("MARMOT-E200", span, format!("unknown type: {n}"))
                            .hint("Declare types at module top level with type, or use a standard type (Json, Cli, Exit, HttpRequest ...).")
                            .fix(format!("type {n} = {{ ... }};")),
                    );
                }
            }
            Ty::Regex => self.err(regex_pos(span)),
            Ty::Cap(c) if !cap_ok => self.err(
                Diagnostic::new("MARMOT-E302", span, format!("the capability type {} may appear only as a function parameter type", c.name()))
                    .ts("Dependencies are packed into objects and passed around.")
                    .hint("Capabilities are received only as function parameters, so the signature alone shows the side effects.")
                    .fix(format!("function save({}: {}, ...): ...", c.name().to_lowercase(), c.name())),
            ),
            Ty::Option(x) if **x == Ty::Never => self.err(
                Diagnostic::new("MARMOT-E101", span, "`void` is only a return type")
                    .ts("void as a parameter or variable type holds only undefined.")
                    .hint("Use void only as the return type of a function or function type. Write `T | undefined` for a value that may be missing.")
                    .fix("string | undefined"),
            ),
            Ty::Array(x) | Ty::Option(x) | Ty::Null(x) | Ty::Table(x) | Ty::WorkerScope(x) => self.validate_ty(x, span, false),
            Ty::Coll(CollKind::Sorted, a, _) if !matches!(self.resolve(a), Ty::Str | Ty::Int | Ty::Float | Ty::Unknown) => {
                self.err(
                    Diagnostic::new(
                        "MARMOT-E201",
                        span,
                        format!("BTreeMap keys are strings or numbers (got {})", a.show()),
                    )
                    .hint("Use a string key made from the fields, or a number.")
                    .fix("BTreeMap<string, V>"),
                );
            }
            Ty::Worker(a, b) | Ty::Coll(_, a, b) => {
                self.validate_ty(a, span, false);
                self.validate_ty(b, span, false);
            }
            Ty::Map(a, b) => {
                let ra = self.resolve(a);
                if !matches!(ra, Ty::Str | Ty::Int | Ty::Float | Ty::StrLit(_) | Ty::Unknown)
                    && !matches!(&ra, Ty::Union(items) if items.iter().all(|i| matches!(i, Ty::StrLit(_))))
                {
                    self.err(
                        Diagnostic::new(
                            "MARMOT-E201",
                            span,
                            format!("Map keys and Set values are strings or numbers (got {})", a.show()),
                        )
                        .ts("A Map or Set compares objects by identity.")
                        .hint("Use a string key made from the fields.")
                        .fix("Map<string, V>"),
                    );
                }
                self.validate_ty(a, span, false);
                self.validate_ty(b, span, false);
            }
            Ty::Result(a, b) => {
                self.validate_ty(a, span, false);
                self.validate_ty(b, span, false);
            }
            Ty::Record(fs) => {
                for (_, t) in fs.clone() {
                    self.validate_ty(&t, span, false);
                }
            }
            Ty::Union(items) => {
                for t in items.clone() {
                    if matches!(self.resolve(&t), Ty::Fn(..)) {
                        self.err(
                            Diagnostic::new("MARMOT-E113", span, "a union cannot hold a function type")
                                .ts("typeof x === \"function\" tells a function apart.")
                                .hint("Only `T | undefined` (an optional function) holds a function: wrap the other cases in records with a kind field.")
                                .fix("{ kind: \"fn\"; run: (x: int) => int } | { kind: \"value\"; value: int }"),
                        );
                    }
                    self.validate_ty(&t, span, false);
                }
            }
            // a function may take capabilities (its caller passes them, so they stay visible)
            Ty::Fn(ps, r) => {
                for p in ps.clone() {
                    self.validate_ty(&p, span, true);
                }
                self.validate_ret(&r.clone(), span);
            }
            _ => {}
        }
    }

    /// A return type: `void` is allowed here.
    pub(crate) fn validate_ret(&mut self, t: &Ty, span: Span) {
        if !t.is_void() {
            self.validate_ty(t, span, false);
        }
    }

    // ---------- scopes ----------

    pub(crate) fn push(&mut self) {
        self.scopes.push(HashMap::new());
        self.fact_marks.push(self.range_facts.len());
    }
    pub(crate) fn pop(&mut self) {
        self.scopes.pop();
        if let Some(m) = self.fact_marks.pop() {
            self.range_facts.truncate(m);
        }
    }
    /// `narrow_frame`, and the integer facts the condition gives (`xs.length > 0`) while the frame is open.
    pub(crate) fn narrow_frame_cond(&mut self, narrows: &[(String, Ty)], cond: &Expr, truth: bool) {
        self.narrow_frame(narrows);
        let facts = self.cond_facts(cond, truth);
        self.range_facts.extend(facts);
    }
    pub(crate) fn lookup(&self, name: &str) -> Option<&VarInfo> {
        self.scopes.iter().rev().find_map(|s| s.get(name))
    }
    pub(crate) fn declare(&mut self, name: &str, ty: Ty, kind: VarKind, span: Span) {
        let dup = self.scopes.last().is_some_and(|s| s.contains_key(name));
        if dup {
            self.err(
                Diagnostic::new("MARMOT-E214", span, format!("`{name}` is already declared in this scope"))
                    .hint("To rebind it, declare it with let and write `name = value;`.")
                    .fix(format!("{name} = ...;")),
            );
            return;
        }
        self.forget_facts(name);
        if let Some(s) = self.scopes.last_mut() {
            s.insert(name.to_string(), VarInfo { ty, kind, origin: None, some: Vec::new(), lit: None });
        }
    }
    /// Shadows `name` with a narrowed type in a new frame (caller pops). An entry
    /// `root\u{1}a\u{1}b` (`some_mark`) marks the path `root.a.b` as not null/undefined.
    pub(crate) fn narrow_frame(&mut self, narrows: &[(String, Ty)]) {
        self.push();
        let shared = |n: &str| self.shared.contains(n.split(SOME_MARK).next().unwrap_or(n));
        let narrows: Vec<(String, Ty)> = narrows.iter().filter(|(n, _)| !shared(n)).cloned().collect();
        let narrows = &narrows[..];
        for (n, t) in narrows {
            if n.contains(SOME_MARK) {
                continue;
            }
            let (kind, origin, some) = match self.lookup(n) {
                Some(v) => (v.kind, v.origin, v.some.clone()),
                None => (VarKind::Const, None, Vec::new()),
            };
            if let Some(s) = self.scopes.last_mut() {
                s.insert(n.clone(), VarInfo { ty: t.clone(), kind, origin, some, lit: None });
            }
        }
        for (n, _) in narrows {
            let Some((root, path)) = n.split_once(SOME_MARK) else { continue };
            let path: Vec<String> =
                if path.is_empty() { Vec::new() } else { path.split(SOME_MARK).map(String::from).collect() };
            let info = self.scopes.last().and_then(|s| s.get(root)).cloned().or_else(|| self.lookup(root).cloned());
            let Some(mut info) = info else { continue };
            if !info.some.contains(&path) {
                info.some.push(path);
            }
            if let Some(s) = self.scopes.last_mut() {
                s.insert(root.to_string(), info);
            }
        }
    }
}
