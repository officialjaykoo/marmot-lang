use super::*;

impl Checker {
    pub(crate) fn check_switch(
        &mut self,
        span: Span,
        on: &mut Expr,
        cases: &mut [Case],
        default: &mut Option<Block>,
    ) -> bool {
        // `case Dir.Up:` is the member's string
        for c in cases.iter_mut() {
            for (l, lspan) in c.labels.iter_mut() {
                let Some((ty, m)) = l.strip_prefix(crate::syntax::ENUM_LABEL).and_then(|x| x.rsplit_once('.')) else {
                    continue;
                };
                let found =
                    self.enums.get(ty).and_then(|ms| ms.iter().find(|(n, _)| n == m)).map(|(_, v)| v.kind.clone());
                match found {
                    Some(ExprKind::Str(v)) => *l = v,
                    _ => {
                        self.err(
                            Diagnostic::new(
                                "MARMOT-E208",
                                *lspan,
                                "a case takes a string literal or a member of a string enum",
                            )
                            .hint("switch splits strings; for numbers write if / else if.")
                            .fix("if (n === Level.High) { ... }"),
                        );
                        *l = String::new();
                    }
                }
            }
        }
        let t = self.infer(on, None);
        let rt = self.expand(&t);
        let lits: Option<Vec<String>> = match &rt {
            Ty::StrLit(s) => Some(vec![s.clone()]),
            Ty::Union(items) if items.iter().all(|i| matches!(i, Ty::StrLit(_))) => {
                Some(items.iter().filter_map(|i| if let Ty::StrLit(s) = i { Some(s.clone()) } else { None }).collect())
            }
            _ => None,
        };
        let mut seen: Vec<String> = Vec::new();
        for c in cases.iter() {
            for (l, lspan) in &c.labels {
                if seen.contains(l) {
                    self.err(Diagnostic::new("MARMOT-E208", *lspan, format!("case \"{l}\" appears twice")));
                }
                seen.push(l.clone());
                if let Some(ls) = &lits {
                    if !ls.contains(l) {
                        self.err(
                            Diagnostic::new("MARMOT-E208", *lspan, format!("\"{l}\" is not a case of {}", t.show()))
                                .fix(format!("possible cases: {}", ls.join(", "))),
                        );
                    }
                }
            }
        }
        let mut complete = default.is_some();
        match &lits {
            Some(ls) => {
                let missing: Vec<&String> = ls.iter().filter(|l| !seen.contains(l)).collect();
                if default.is_some() {
                    self.err(
                        Diagnostic::new("MARMOT-E208", span, "a switch over a closed union must not have default")
                            .ts("default catches all remaining cases.")
                            .hint("List every case. When a new case is added, the checker shows where it is missing.")
                            .fix(format!(
                                "case {}:",
                                ls.iter().map(|l| format!("\"{l}\"")).collect::<Vec<_>>().join(": case ")
                            )),
                    );
                } else if !missing.is_empty() {
                    let m: Vec<String> = missing.iter().map(|l| format!("\"{l}\"")).collect();
                    self.err(
                        Diagnostic::new("MARMOT-E208", span, format!("switch does not handle {}", m.join(", ")))
                            .ts("Missing cases pass silently.")
                            .hint("Handle every case of a closed union.")
                            .fix(format!("case {}: ...", m.join(": case "))),
                    );
                } else {
                    complete = true;
                }
            }
            None => {
                if !matches!(rt, Ty::Str | Ty::Unknown) {
                    self.err(
                        Diagnostic::new("MARMOT-E208", on.span, format!("switch splits strings (got {})", t.show()))
                            .hint("For a discriminated union use switch (x.kind); write other conditions with if.")
                            .fix("switch (shape.kind) { ... }"),
                    );
                } else if default.is_none() {
                    self.err(
                        Diagnostic::new("MARMOT-E208", span, "a switch over string needs default")
                            .hint("An open string cannot list every value as a case.")
                            .fix("default: return err(\"UNKNOWN\");"),
                    );
                }
            }
        }
        if complete {
            self.facts.complete_switches.insert(span);
        }
        // narrowing target: `x`, `x.kind`, `x.a.kind` …
        let target = ref_path(on);
        let mut all_exit = true;
        for c in cases.iter_mut() {
            let labels: Vec<String> = c.labels.iter().map(|(l, _)| l.clone()).collect();
            let narrows = match &target {
                Some((n, path)) => self.narrow_by_labels(n, path, &labels, true),
                None => vec![],
            };
            self.narrow_frame(&narrows);
            let exits = self.check_block(&mut c.body) && !crate::flow::has_top_break(&c.body);
            self.pop();
            all_exit &= exits;
        }
        if let Some(d) = default {
            let exits = self.check_block(d) && !crate::flow::has_top_break(d);
            all_exit &= exits;
        }
        complete && all_exit
    }

    /// Narrowings for the path `name.a.b…` being one of `labels` (`positive`) or none of them.
    /// The last field is first taken as a discriminant of the object before it (`x.a.kind`
    /// narrows `x.a`), else the value at the path itself is narrowed (`x.mode`). Values are
    /// immutable, so a path from a `const`, parameter or loop variable keeps its type.
    pub(crate) fn narrow_by_labels(
        &self,
        name: &str,
        path: &[String],
        labels: &[String],
        positive: bool,
    ) -> Vec<(String, Ty)> {
        let Some(v) = self.lookup(name) else { return vec![] };
        if !matches!(v.kind, VarKind::Const | VarKind::Param | VarKind::Global | VarKind::Loop) {
            return vec![];
        }
        let attempt = |obj: &[String], field: Option<&str>| {
            self.replace_at(&v.ty, obj, &|t| self.narrow_ty(t, field, labels, positive))
        };
        let narrowed = match path.split_last() {
            Some((f, obj)) => attempt(obj, Some(f)).or_else(|| attempt(path, None)),
            None => attempt(&[], None),
        };
        narrowed.map(|t| vec![(name.to_string(), t)]).unwrap_or_default()
    }

    /// (when present, when missing) for the path `root.path…` of a value that may be missing:
    /// present, its type is the `some` variant and the path is marked so reading it gives the
    /// value (`present_value`). A `let` is narrowed too; `unassigned` drops it where the region
    /// assigns it.
    pub(crate) fn narrow_nil(&self, root: &str, path: &[String]) -> (Narrows, Narrows) {
        let Some(v) = self.lookup(root) else { return (vec![], vec![]) };
        if !matches!(v.kind, VarKind::Const | VarKind::Param | VarKind::Global | VarKind::Loop | VarKind::Let) {
            return (vec![], vec![]);
        }
        let labels = vec!["some".to_string()];
        let yes = self.replace_at(&v.ty, path, &|t| self.narrow_ty(t, Some("kind"), &labels, true));
        let no = self.replace_at(&v.ty, path, &|t| self.narrow_ty(t, Some("kind"), &labels, false));
        let mut yes: Narrows = yes.map(|t| vec![(root.to_string(), t)]).unwrap_or_default();
        if !yes.is_empty() {
            yes.push((some_mark(root, path), Ty::Unknown));
        }
        (yes, no.map(|t| vec![(root.to_string(), t)]).unwrap_or_default())
    }

    /// After `x = value` into a `let x: T | null`: when the value is present, `x` is narrowed
    /// to it (the checker wrapped it as `some(v)`).
    pub(crate) fn assigned_present(&self, name: &str, declared: &Ty, value: &Expr) -> Narrows {
        let present = matches!(&value.kind, ExprKind::Call { name, .. } if name == "some");
        if !present || self.nullable(declared).is_none() {
            return vec![];
        }
        let labels = vec!["some".to_string()];
        match self.narrow_ty(declared, Some("kind"), &labels, true) {
            Some(t) => vec![(name.to_string(), t), (some_mark(name, &[]), Ty::Unknown)],
            None => vec![],
        }
    }

    /// `narrows` without the `let` variables that `region` assigns (TS narrows them only up to
    /// the assignment).
    pub(crate) fn unassigned(&self, narrows: Narrows, region: &[Stmt]) -> Narrows {
        let lets: Vec<&String> = narrows
            .iter()
            .map(|(n, _)| n)
            .filter(|n| {
                let root = n.split(SOME_MARK).next().unwrap_or(n);
                self.lookup(root).is_some_and(|v| v.kind == VarKind::Let)
            })
            .collect();
        if lets.is_empty() {
            return narrows;
        }
        let assigned = assigned_names(&region.to_vec());
        narrows
            .into_iter()
            .filter(|(n, _)| {
                let root = n.split(SOME_MARK).next().unwrap_or(n);
                !(self.lookup(root).is_some_and(|v| v.kind == VarKind::Let) && assigned.contains(root))
            })
            .collect()
    }

    /// `t` with the type at `path` replaced by `f` of it (`None` when it cannot be or `f` changes
    /// nothing). Every step must be a single record.
    pub(crate) fn replace_at(&self, t: &Ty, path: &[String], f: &dyn Fn(&Ty) -> Option<Ty>) -> Option<Ty> {
        let Some((first, rest)) = path.split_first() else { return f(t) };
        let vars = self.variants(t);
        let [Ty::Record(fs)] = &vars[..] else { return None };
        let i = fs.iter().position(|(n, _)| n == first)?;
        let inner = self.replace_at(&fs[i].1, rest, f)?;
        let mut fs = fs.clone();
        fs[i].1 = inner;
        Some(Ty::Record(fs))
    }

    /// `t` (or its discriminant `field`) being one of `labels` or none of them; `None` when that
    /// changes nothing.
    pub(crate) fn narrow_ty(&self, t: &Ty, field: Option<&str>, labels: &[String], positive: bool) -> Option<Ty> {
        if field.is_none() && self.resolve(t) == Ty::Str {
            // `switch (s) { case "a": ... }` on a plain string: s is "a" inside the case
            return positive.then(|| Ty::union(labels.iter().map(|l| Ty::lit(l)).collect()));
        }
        let vars = self.variants_kept(t);
        if vars.len() < 2 {
            return None;
        }
        let total = vars.len();
        let keep: Vec<Ty> = vars
            .into_iter()
            .filter(|(_, var)| {
                let lit = match field {
                    Some(f) => match var {
                        Ty::Record(fs) => fs.iter().find(|(n, _)| n == f).and_then(|(_, t)| match t {
                            Ty::StrLit(s) => Some(s.clone()),
                            _ => None,
                        }),
                        _ => None,
                    },
                    None => match var {
                        Ty::StrLit(s) => Some(s.clone()),
                        _ => None,
                    },
                };
                match lit {
                    Some(l) => labels.contains(&l) == positive,
                    None => true,
                }
            })
            .map(|(kept, _)| kept)
            .collect();
        (keep.len() != total).then(|| Ty::union(keep))
    }

    /// (narrowings when true, narrowings when false)
    pub(crate) fn cond_narrow(&mut self, c: &Expr) -> (Narrows, Narrows) {
        match &c.kind {
            ExprKind::Binary(op @ (BinOp::Eq | BinOp::Ne), l, r) => {
                let (subject, lit) = match (is_data_lit(r), is_data_lit(l)) {
                    (Some(s), _) => (l, s),
                    (None, Some(s)) => (r, s),
                    _ => return (vec![], vec![]),
                };
                let Some((name, path)) = ref_path(subject) else { return (vec![], vec![]) };
                let labels = vec![lit.to_string()];
                let yes = self.narrow_by_labels(&name, &path, &labels, true);
                let no = self.narrow_by_labels(&name, &path, &labels, false);
                if *op == BinOp::Eq {
                    (yes, no)
                } else {
                    (no, yes)
                }
            }
            ExprKind::Unary(UnOp::Not, x) => {
                let (a, b) = self.cond_narrow(x);
                (b, a)
            }
            ExprKind::StdCall { name, args, targs }
                if name == crate::syntax::INSTANCEOF && args.len() == 1 && targs.len() == 1 =>
            {
                let labels = self.class_labels(&targs[0]);
                match ref_path(&args[0]) {
                    Some((root, mut path)) => {
                        path.push(crate::errors::CLASS_FIELD.into());
                        let yes = self.narrow_by_labels(&root, &path, &labels, true);
                        let no = self.narrow_by_labels(&root, &path, &labels, false);
                        (yes, no)
                    }
                    None => (vec![], vec![]),
                }
            }
            ExprKind::StdCall { name, args, .. }
                if matches!(name.as_str(), "#nil.is" | "#nil.isNull" | "#nil.isUndefined") && args.len() == 1 =>
            {
                match ref_path(&args[0]) {
                    Some((root, path)) => self.narrow_nil(&root, &path),
                    None => (vec![], vec![]),
                }
            }
            // b is read where a holds (`a !== null && a.b !== undefined`)
            ExprKind::Binary(BinOp::And, a, b) => {
                let (mut ta, _) = self.cond_narrow(a);
                self.narrow_frame(&ta);
                let (tb, _) = self.cond_narrow(b);
                self.pop();
                ta.extend(tb);
                (ta, vec![])
            }
            ExprKind::Binary(BinOp::Or, a, b) => {
                let (_, mut fa) = self.cond_narrow(a);
                self.narrow_frame(&fa);
                let (_, fb) = self.cond_narrow(b);
                self.pop();
                fa.extend(fb);
                (vec![], fa)
            }
            _ => (vec![], vec![]),
        }
    }

    /// A condition: `boolean`, or a value tested as TS does (`if (name)`, `while (n)`,
    /// `!items`): rewritten to the comparison TS makes (`truthy`).
    pub(crate) fn expect_cond(&mut self, c: &mut Expr) {
        match &mut c.kind {
            ExprKind::Unary(UnOp::Not, x) => {
                self.expect_cond(x);
                c.ty = Ty::Bool;
                return;
            }
            ExprKind::Binary(op @ (BinOp::And | BinOp::Or), l, r) => {
                let op = *op;
                self.expect_cond(l);
                let (tn, fn_) = self.cond_narrow(l);
                self.narrow_frame(if op == BinOp::And { &tn } else { &fn_ });
                self.expect_cond(r);
                self.pop();
                c.ty = Ty::Bool;
                return;
            }
            _ => {}
        }
        let t = self.infer(c, Some(&Ty::Bool));
        if self.sub(&t, &Ty::Bool) {
            return;
        }
        match self.truthy(c, &t) {
            Some(mut k) => {
                if k.ty != Ty::Bool {
                    self.expect_cond(&mut k);
                }
                *c = k;
            }
            None => self.err(
                Diagnostic::new("MARMOT-E204", c.span, format!("{} cannot be a condition", t.show()))
                    .ts("Uses the truthiness of a value.")
                    .hint("Write the comparison.")
                    .fix("if (text !== \"\")  /  if (count > 0)  /  if (found !== undefined)"),
            ),
        }
    }

    /// The comparison TS's truthiness makes for a checked `c` of type `t` (`ToBoolean`):
    /// `0`, `NaN`, `""`, null and undefined are false; a record, array or Map is always true
    /// (refused: a test that cannot fail is a mistake).
    pub(crate) fn truthy(&mut self, c: &Expr, t: &Ty) -> Option<Expr> {
        let span = c.span;
        let mk = |k: ExprKind| Expr::new(k, span);
        // already checked: typed here, not checked again
        let typed = |k: ExprKind, ty: Ty| Expr { kind: k, span, ty };
        let ne = |lit: ExprKind, ty: Ty| {
            typed(ExprKind::Binary(BinOp::Ne, Box::new(c.clone()), Box::new(typed(lit, ty))), Ty::Bool)
        };
        match self.resolve(t) {
            Ty::Int => Some(ne(ExprKind::Int(0), Ty::Int)),
            Ty::Float => Some(typed(std_call("#num.truthy", vec![c.clone()]), Ty::Bool)),
            Ty::Str | Ty::StrLit(_) => Some(ne(ExprKind::Str(String::new()), Ty::Str)),
            Ty::Union(items) if items.iter().all(|i| matches!(i, Ty::StrLit(_))) => {
                Some(ne(ExprKind::Str(String::new()), Ty::Str))
            }
            Ty::Null(x) | Ty::Option(x) => {
                // present, and (for a number, string or boolean) truthy itself
                let raw = match &c.kind {
                    ExprKind::StdCall { name, args, .. } if name == "#nil.value" => args[0].clone(),
                    _ => c.clone(),
                };
                let inner = self.resolve(&x);
                if matches!(inner, Ty::Null(_) | Ty::Option(_)) {
                    return None;
                }
                let is = mk(std_call("#nil.is", vec![raw.clone()]));
                if !matches!(inner, Ty::Int | Ty::Float | Ty::Str | Ty::StrLit(_) | Ty::Bool | Ty::Union(_)) {
                    return Some(is);
                }
                if matches!(&inner, Ty::Union(items) if !items.iter().all(|i| matches!(i, Ty::StrLit(_)))) {
                    return Some(is);
                }
                // `xs[i]` and the like: present, and the value read again (no call in it)
                if ref_path(&raw).is_none() {
                    if !self.pure(&raw) {
                        return None;
                    }
                    let is = typed(std_call("#nil.is", vec![raw.clone()]), Ty::Bool);
                    let val = typed(std_call("#nil.value", vec![raw]), inner.clone());
                    let test = if inner == Ty::Bool { val } else { self.truthy(&val, &inner)? };
                    return Some(typed(ExprKind::Binary(BinOp::And, Box::new(is), Box::new(test)), Ty::Bool));
                }
                Some(mk(ExprKind::Binary(BinOp::And, Box::new(is), Box::new(raw))))
            }
            _ => None,
        }
    }
}
