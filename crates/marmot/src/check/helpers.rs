use super::*;

pub(crate) fn is_decimal_text(s: &str) -> bool {
    let body = s.strip_prefix('-').unwrap_or(s);
    let mut parts = body.splitn(2, '.');
    let int = parts.next().unwrap_or("");
    let frac = parts.next();
    !int.is_empty()
        && int.bytes().all(|b| b.is_ascii_digit())
        && frac.is_none_or(|f| !f.is_empty() && f.bytes().all(|b| b.is_ascii_digit()))
}

pub(crate) trait CodeHint {
    fn code_hint(self, code: &'static str, hint: &str, fix: &str) -> Self;
}

impl CodeHint for Diagnostic {
    fn code_hint(mut self, code: &'static str, hint: &str, fix: &str) -> Self {
        self.code = code;
        self.hint(hint).fix(fix)
    }
}

/// (name, span) of each parameter of a lambda.
pub(crate) fn params_of(e: &Expr) -> Vec<(String, Span)> {
    let lam = match &e.kind {
        ExprKind::FnValue { lambda, .. } => lambda,
        _ => e,
    };
    match &lam.kind {
        ExprKind::Lambda { params, .. } => params.iter().map(|p| (p.name.clone(), p.span)).collect(),
        _ => Vec::new(),
    }
}

pub(crate) fn kind_name(k: VarKind) -> &'static str {
    match k {
        VarKind::Const => "const",
        VarKind::Let => "let",
        VarKind::Param => "parameter",
        VarKind::Loop => "loop variable",
        VarKind::Global => "module-level const",
    }
}

pub(crate) fn unknown_name(span: Span, name: &str) -> Diagnostic {
    if matches!(name, "Atomics" | "SharedArrayBuffer") {
        return no_shared_memory(span, name);
    }
    let hint = match name {
        "Set" => "Instead of a Set use a Map<string, boolean> or includes on an array.",
        "Exit" | "Cli" => "Exit and Cli are types. Build values with record literals.",
        _ => "This name is not declared. The standard functions are listed in docs/rules/04-standard-functions.md.",
    };
    Diagnostic::new("MARMOT-E200", span, format!("unknown name: {name}")).hint(hint)
}

/// `SharedArrayBuffer` and `Atomics`: threads share no memory in marmot.
pub(crate) fn no_shared_memory(span: Span, name: &str) -> Diagnostic {
    Diagnostic::new("MARMOT-E108", span, format!("marmot has no memory shared between threads (`{name}`)"))
        .ts("Workers share a SharedArrayBuffer and synchronize with Atomics.")
        .hint("Workers exchange messages: a copy, or typed arrays moved without a copy by postMessage(t, [t.buffer]) (docs/rules/11-workers.md).")
        .fix("w.postMessage(t, [t.buffer]);  // t: Float64Array; the worker sends it back the same way")
}

/// A variable or a field of one (`f`, `o.f`, `o.a.f`): reading it twice gives the same value.
pub(crate) fn is_path(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Var(_) => true,
        ExprKind::Field(x, _) => is_path(x),
        _ => false,
    }
}

pub(crate) fn arity(span: Span, name: &str, want: usize, got: usize) -> Diagnostic {
    Diagnostic::new("MARMOT-E212", span, format!("{name} expects {want} arguments, got {got}"))
}

pub(crate) fn cannot_infer(span: Span) -> Diagnostic {
    Diagnostic::new("MARMOT-E211", span, "cannot infer the type")
        .ts("Infers the type of an empty array, an empty Map or none() from later uses.")
        .hint("Write the type on the variable.")
        .fix("const items: string[] = [];  const counts: Map<string, int> = map.empty();  const found: Option<Note> = none();")
}

pub(crate) fn dec_op(span: Span, op: &str) -> Diagnostic {
    let fix = match op {
        "+" => "dec.add(a, b)",
        "-" => "dec.sub(a, b)",
        "*" => "dec.mul(a, b)",
        "===" | "!==" => "dec.cmp(a, b) === 0",
        _ => "dec.cmp(a, b) < 0",
    };
    Diagnostic::new("MARMOT-E203", span, format!("{op} cannot be used on decimal"))
        .ts("Uses the number operators (0.1 + 0.2 errors in money calculations).")
        .hint("Compute with dec.add, dec.sub, dec.mul and dec.cmp. There is no division.")
        .fix(fix)
}

pub(crate) fn str_index(span: Span) -> Diagnostic {
    Diagnostic::new("MARMOT-E107", span, "string indexing s[i] does not exist")
        .ts("s[i] is one UTF-16 unit.")
        .hint("Use s.at(i) (Option<string>) or s.charAt(i), named as in TS. The list of characters (code points) is str.chars(s).")
        .fix("s.at(0)")
}

pub(crate) fn regex_pos(span: Span) -> Diagnostic {
    Diagnostic::new("MARMOT-E115", span, "regular expressions may only be used as re.test(s) or s.split(re)")
        .hint("Do not store regular expressions in variables or pass them to other functions.")
        .fix("/^\\d+$/.test(text)")
}

/// Shortest call path from `from` to `to` (both included), in code-point order on ties.
pub(crate) fn shortest_path(
    graph: &BTreeMap<String, Vec<(String, Span)>>,
    from: &str,
    to: &str,
) -> Option<Vec<String>> {
    let mut prev: BTreeMap<&str, &str> = BTreeMap::new();
    let mut queue = std::collections::VecDeque::from([from]);
    let mut seen = BTreeSet::from([from]);
    while let Some(n) = queue.pop_front() {
        if n == to {
            let mut path = vec![to.to_string()];
            let mut cur = to;
            while let Some(p) = prev.get(cur) {
                path.push(p.to_string());
                cur = p;
            }
            path.reverse();
            return Some(path);
        }
        let mut next: Vec<&str> = graph.get(n).map(|v| v.iter().map(|(c, _)| c.as_str()).collect()).unwrap_or_default();
        next.sort_unstable();
        next.dedup();
        for c in next {
            if seen.insert(c) {
                prev.insert(c, n);
                queue.push_back(c);
            }
        }
    }
    None
}

pub fn cap_leak(span: Span, what: &str) -> Diagnostic {
    Diagnostic::new("MARMOT-E301", span, format!("a capability value cannot be {what}"))
        .ts("Dependencies are stored in objects or globals and used anywhere.")
        .hint("Take capabilities as parameters, and only call their methods or pass them on as capability parameters of other functions, so the signature shows every side effect.")
        .fix("function save(db: Db, note: Note): Result<Note, DbError> { return db.insert(notes, note); }")
}

/// The body of a `forEach` callback as a loop body: each `return` becomes `continue` (a
/// returned call is still made). `false` when a `return` is inside a loop of the body, where
/// `continue` would mean that loop.
pub(crate) fn returns_to_continue(b: &mut Block, in_loop: bool) -> bool {
    let mut i = 0;
    while i < b.len() {
        let span = b[i].span;
        let ok = match &mut b[i].kind {
            StmtKind::Return(v) => {
                if in_loop {
                    return false;
                }
                let call = matches!(
                    v.kind,
                    ExprKind::Call { .. } | ExprKind::Method { .. } | ExprKind::StdCall { .. } | ExprKind::Apply { .. }
                ) && !matches!(&v.kind, ExprKind::StdCall { name, .. } if name == "#nil.undefined");
                if call {
                    let v = v.clone();
                    b[i].kind = StmtKind::Expr(v);
                    b.insert(i + 1, Stmt { kind: StmtKind::Continue, span });
                    i += 1;
                } else {
                    b[i].kind = StmtKind::Continue;
                }
                true
            }
            StmtKind::If { then, els, .. } => {
                returns_to_continue(then, in_loop) && els.as_mut().is_none_or(|e| returns_to_continue(e, in_loop))
            }
            StmtKind::Switch { cases, default, .. } => {
                // `continue` inside a `switch` continues the loop around it, as TS does
                cases.iter_mut().all(|c| returns_to_continue(&mut c.body, in_loop))
                    && default.as_mut().is_none_or(|d| returns_to_continue(d, in_loop))
            }
            StmtKind::ForOf { body, .. } | StmtKind::ForRange { body, .. } | StmtKind::While { body, .. } => {
                returns_to_continue(body, true)
            }
            StmtKind::Try { body, catch, finally } => {
                returns_to_continue(body, in_loop)
                    && catch.as_mut().is_none_or(|c| returns_to_continue(&mut c.body, in_loop))
                    && finally.as_mut().is_none_or(|f| returns_to_continue(f, in_loop))
            }
            _ => true,
        };
        if !ok {
            return false;
        }
        i += 1;
    }
    true
}

/// A `break` in `b` that leaves it (not inside a loop or `switch` of its own).
pub(crate) fn inner_break(b: &[Stmt]) -> bool {
    b.iter().any(|s| match &s.kind {
        StmtKind::Break => true,
        StmtKind::If { then, els, .. } => inner_break(then) || els.as_ref().is_some_and(|e| inner_break(e)),
        StmtKind::Try { body, catch, finally } => {
            inner_break(body)
                || catch.as_ref().is_some_and(|c| inner_break(&c.body))
                || finally.as_ref().is_some_and(|f| inner_break(f))
        }
        _ => false,
    })
}

pub(crate) fn mid_break(span: Span) -> Diagnostic {
    Diagnostic::new("MARMOT-E208", span, "a `break` before the end of a case in a switch on a number")
        .hint("End the case there with an if / else instead of an early break.")
        .fix("if (cond) { … } else { … }")
}

/// `return undefined;` (the end of a `void` function).
pub(crate) fn void_return(span: Span) -> Stmt {
    let value = Expr {
        kind: ExprKind::StdCall { name: "#nil.undefined".into(), args: Vec::new(), targs: Vec::new() },
        span,
        ty: Ty::void(),
    };
    Stmt { kind: StmtKind::Return(value), span }
}

/// Whether a `return` in `b` (not in a nested arrow function) gives a value other than
/// `undefined`.
pub(crate) fn returns_value(b: &[Stmt]) -> bool {
    let mut found = false;
    crate::closures::for_each_stmt(b, &mut |s| {
        if let StmtKind::Return(e) = &s.kind {
            if !matches!(&e.kind, ExprKind::StdCall { name, .. } if name == "#nil.undefined") {
                found = true;
            }
        }
    });
    found
}

pub(crate) fn missing_return(span: Span, name: &str) -> Diagnostic {
    Diagnostic::new("MARMOT-E404", span, format!("not all code paths of {name} return a value"))
        .ts("Running off the end returns undefined.")
        .hint("Return a value on every path. A switch that handles every case does not run off the end.")
        .fix("return ...;")
}

/// Names assigned anywhere inside a block (for loop-bound checks).
/// Calls `f` on each direct sub-expression of `e` (not inside block-bodied arrow functions).
pub fn for_each_child(e: &mut Expr, f: &mut dyn FnMut(&mut Expr)) {
    match &mut e.kind {
        ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Str(_) | ExprKind::Bool(_) | ExprKind::Regex { .. } => {}
        ExprKind::Var(_) => {}
        ExprKind::Template { exprs, .. } => exprs.iter_mut().for_each(f),
        ExprKind::Field(x, _) | ExprKind::Unary(_, x) => f(x),
        ExprKind::Index(a, b) | ExprKind::Binary(_, a, b) => {
            f(a);
            f(b);
        }
        ExprKind::Call { args, .. } | ExprKind::StdCall { args, .. } => args.iter_mut().for_each(f),
        ExprKind::Method { recv, args, .. } => {
            f(recv);
            args.iter_mut().for_each(f);
        }
        ExprKind::Record(fs) => {
            for x in fs {
                match x {
                    RecField::Field(_, v) | RecField::Spread(v) => f(v),
                }
            }
        }
        ExprKind::Array(xs) => {
            for x in xs {
                match x {
                    ArrElem::Item(v) | ArrElem::Spread(v) => f(v),
                }
            }
        }
        ExprKind::Cond(a, b, c) => {
            f(a);
            f(b);
            f(c);
        }
        ExprKind::Lambda { body, .. } => {
            if let LambdaBody::Expr(x) = body {
                f(x);
            }
        }
        ExprKind::Apply { callee, args } => {
            f(callee);
            args.iter_mut().for_each(f);
        }
        ExprKind::FnValue { lambda, .. } => f(lambda),
        ExprKind::Closure { captures, .. } => captures.iter_mut().for_each(f),
    }
}

/// Writes the types `widened` (by statement span) on the `let`/`const` statements of `b`,
/// arrow function bodies included.
pub(crate) fn annotate_lets(b: &mut Block, widened: &[(Span, Ty)]) {
    fn expr(e: &mut Expr, w: &[(Span, Ty)]) {
        for_each_child(e, &mut |x| expr(x, w));
        if let ExprKind::Lambda { body: LambdaBody::Block(b), .. } = &mut e.kind {
            annotate_lets(b, w);
        }
    }
    for s in b.iter_mut() {
        match &mut s.kind {
            StmtKind::Let { ty, value, .. } => {
                if let Some((_, t)) = widened.iter().find(|(at, _)| *at == s.span) {
                    *ty = Some(t.clone());
                }
                expr(value, widened);
            }
            StmtKind::Assign { value, .. }
            | StmtKind::Return(value)
            | StmtKind::Expr(value)
            | StmtKind::Throw(value) => expr(value, widened),
            StmtKind::Try { body, catch, finally } => {
                annotate_lets(body, widened);
                if let Some(c) = catch {
                    annotate_lets(&mut c.body, widened);
                }
                if let Some(f) = finally {
                    annotate_lets(f, widened);
                }
            }
            StmtKind::If { then, els, .. } => {
                annotate_lets(then, widened);
                if let Some(e) = els {
                    annotate_lets(e, widened);
                }
            }
            StmtKind::Switch { cases, default, .. } => {
                for c in cases {
                    annotate_lets(&mut c.body, widened);
                }
                if let Some(d) = default {
                    annotate_lets(d, widened);
                }
            }
            StmtKind::ForOf { body, iter, .. } => {
                expr(iter, widened);
                annotate_lets(body, widened);
            }
            StmtKind::ForRange { body, .. } | StmtKind::While { body, .. } => annotate_lets(body, widened),
            StmtKind::Break | StmtKind::Continue => {}
        }
    }
}

pub fn assigned_names(b: &Block) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    fn walk(b: &Block, out: &mut BTreeSet<String>) {
        for s in b {
            match &s.kind {
                StmtKind::Assign { name, .. } => {
                    out.insert(name.clone());
                }
                StmtKind::If { then, els, .. } => {
                    walk(then, out);
                    if let Some(e) = els {
                        walk(e, out);
                    }
                }
                StmtKind::Switch { cases, default, .. } => {
                    for c in cases {
                        walk(&c.body, out);
                    }
                    if let Some(d) = default {
                        walk(d, out);
                    }
                }
                StmtKind::ForOf { body, .. } | StmtKind::ForRange { body, .. } | StmtKind::While { body, .. } => {
                    walk(body, out)
                }
                StmtKind::Try { body, catch, finally } => {
                    walk(body, out);
                    if let Some(c) = catch {
                        walk(&c.body, out);
                    }
                    if let Some(f) = finally {
                        walk(f, out);
                    }
                }
                _ => {}
            }
        }
    }
    walk(b, &mut out);
    out
}

pub fn free_vars(e: &Expr, out: &mut BTreeSet<String>) {
    match &e.kind {
        ExprKind::Var(n) => {
            out.insert(n.clone());
        }
        ExprKind::Field(x, _) | ExprKind::Unary(_, x) => free_vars(x, out),
        ExprKind::Index(a, b) | ExprKind::Binary(_, a, b) => {
            free_vars(a, out);
            free_vars(b, out);
        }
        ExprKind::Cond(a, b, c) => {
            free_vars(a, out);
            free_vars(b, out);
            free_vars(c, out);
        }
        ExprKind::Call { args, .. } | ExprKind::StdCall { args, .. } => args.iter().for_each(|a| free_vars(a, out)),
        ExprKind::Method { recv, args, .. } => {
            free_vars(recv, out);
            args.iter().for_each(|a| free_vars(a, out));
        }
        ExprKind::Template { exprs, .. } => exprs.iter().for_each(|a| free_vars(a, out)),
        ExprKind::Record(fs) => fs.iter().for_each(|f| match f {
            RecField::Field(_, x) | RecField::Spread(x) => free_vars(x, out),
        }),
        ExprKind::Array(items) => items.iter().for_each(|i| match i {
            ArrElem::Item(x) | ArrElem::Spread(x) => free_vars(x, out),
        }),
        ExprKind::Apply { callee, args } => {
            free_vars(callee, out);
            args.iter().for_each(|a| free_vars(a, out));
        }
        ExprKind::FnValue { captures, .. } => out.extend(captures.iter().map(|(n, _)| n.clone())),
        ExprKind::Closure { captures, .. } => captures.iter().for_each(|a| free_vars(a, out)),
        _ => {}
    }
}

/// An exact edit for a TS string method marmot does not have: `s.substr(a, n)` with
/// non-negative literals is `s.slice(a, a + n)`; `s.charCodeAt(i)` is `s.codePointAt(i)` (an
/// `Option<int>`: none instead of NaN, the whole code point of a surrogate pair).
pub(crate) fn missing_method_edit(recv_ty: &Ty, name: &str, span: Span, recv: Span, args: &[Expr]) -> Option<Edit> {
    if !matches!(recv_ty, Ty::Str | Ty::StrLit(_)) {
        return None;
    }
    let lit = |e: &Expr| match e.kind {
        ExprKind::Int(k) if k >= 0 => Some(k),
        _ => None,
    };
    match (name, args) {
        ("substr", [a]) => lit(a).map(|a| Edit::new(span).s(recv).t(format!(".slice({a})"))),
        ("substr", [a, n]) => {
            let (a, n) = (lit(a)?, lit(n)?);
            Some(Edit::new(span).s(recv).t(format!(".slice({a}, {})", a.checked_add(n)?)))
        }
        ("charCodeAt", [i]) => Some(Edit::new(span).s(recv).t(".codePointAt(").s(i.span).t(")").changing_ts(
            "it gives an Option<int>: none instead of NaN past the end, and the whole code point of a surrogate pair",
        )),
        _ => None,
    }
}

/// `xs.forEach((x) => body);` → `for (const x of xs) body` (a Map's `(v, k)` → `[k, v]`). Only
/// when the meaning is the same: no `return` in the body (it would leave the function instead of
/// going to the next element) and no index parameter.
pub(crate) fn for_each_edit(recv_ty: &Ty, recv: Span, args: &[Expr], stmt: Span) -> Option<Edit> {
    let [arg] = args else { return None };
    let ExprKind::Lambda { params, body, .. } = &arg.kind else { return None };
    let names: Vec<&str> = params.iter().map(|p| p.name.as_str()).collect();
    let bind = match (recv_ty, names.as_slice()) {
        (Ty::Array(_), [x]) => x.to_string(),
        (Ty::Map(..), [v, k]) => format!("[{k}, {v}]"),
        _ => return None,
    };
    // what the loop resolves: the arrow function outside a std call (E113), an outer variable
    // changed in it (E210) and, for an expression body, an assignment as that expression (E114)
    let e = Edit::new(stmt).t(format!("for (const {bind} of ")).s(recv).t(") ");
    Some(match body {
        LambdaBody::Expr(x) => e.t("{ ").s(x.span).t("; }").resolving(&["MARMOT-E113", "MARMOT-E114", "MARMOT-E210"]),
        LambdaBody::Block(b) if !crate::mutation::has_return(b) => {
            e.after(arg.span, "=>").resolving(&["MARMOT-E113", "MARMOT-E210"])
        }
        LambdaBody::Block(_) => return None,
    })
}

impl Checker {
    /// `m.keys()` / `m.values()` on a Map where TS wants something to iterate (a spread, a
    /// `for...of`): the array `map.keys(m)` / `map.values(m)` holds the same values in the same
    /// order. Returns the array type when `x` was rewritten.
    pub(crate) fn lower_map_iter(&mut self, x: &mut Expr, for_of: bool) -> Option<Ty> {
        let ExprKind::Method { recv, name, args, .. } = &mut x.kind else { return None };
        if !(matches!(name.as_str(), "keys" | "values") || (for_of && name == "entries")) || !args.is_empty() {
            return None;
        }
        let snap = self.snapshot();
        let rt = self.infer(recv, None);
        let (k, v) = match self.resolve(&rt) {
            Ty::Map(k, v) if *v != Ty::Never => (*k, *v),
            _ => {
                self.restore(snap);
                return None;
            }
        };
        // `for (const [k, v] of m.entries())` iterates the Map itself
        if name == "entries" {
            let inner = std::mem::replace(&mut **recv, Expr::new(ExprKind::Int(0), x.span));
            *x = inner;
            return Some(rt);
        }
        let (std, el) = if name == "keys" { ("map.keys", k) } else { ("map.values", v) };
        let arr = Ty::arr(el);
        let inner = std::mem::replace(&mut **recv, Expr::new(ExprKind::Int(0), x.span));
        x.kind = std_call(std, vec![inner]);
        x.ty = arr.clone();
        Some(arr)
    }
}

impl Checker {
    /// A name that an official package gives is used here: recorded, or MARMOT-E305 when the program
    /// does not use the package (once per file and feature).
    pub(crate) fn use_feature(&mut self, feature: &str, what: &str, span: Span) {
        if self.features.contains(feature) {
            // the program really uses it: its native code is linked (the prelude of `tensor` is
            // checked whether or not a program calls it, so it does not count)
            if Some(self.cur) != self.tensor_mod {
                self.used.insert(feature.to_string());
            }
            return;
        }
        if !self.gated.insert((self.cur, feature.to_string())) {
            return;
        }
        let Some((_, name, git, tag, gives)) = crate::official::package_of(feature) else { return };
        self.err(
            Diagnostic::new(
                "MARMOT-E305",
                span,
                format!("`{what}` is not in the core: it comes from the official package `{name}`"),
            )
            .hint(format!(
                "The package gives {gives}. Add it to the project with `marmot add {git}@{tag} --as {name}` (then `marmot fetch`); \
                 it copies the package reference to docs/packages/{name}.md (`marmot explain {name}` prints it). \
                 docs/rules/10-packages.md says how packages work."
            )),
        );
    }
}
