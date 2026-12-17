use super::*;

impl Checker {
    // ---------- calls ----------

    pub(crate) fn call(&mut self, e: &mut Expr, want: Option<&Ty>) -> Ty {
        let span = e.span;
        // `Float64Array.from(xs)`
        if self.typed_static(e) {
            return self.typed_std(e);
        }
        // `t[i] = x` on a typed array
        let assign_to = match &e.kind {
            ExprKind::StdCall { name, args, .. } if name == "#arr.assign" && args.len() == 3 => Some(args[0].clone()),
            _ => None,
        };
        if let Some(target) = assign_to {
            let tt = self.trial_type(&target);
            if matches!(self.resolve(&tt), Ty::Typed(_)) {
                if let ExprKind::StdCall { name, .. } = &mut e.kind {
                    *name = "#ta.assign".into();
                }
                return self.typed_std(e);
            }
        }
        // `tensor.matmul(a, b)` → the call of the built-in module's `tensor$matmul`; the sizes of
        // `tensor.zeros(2, 3)` are the literal arguments
        if let ExprKind::Method { recv, name, args, targs } = &mut e.kind {
            if matches!(&recv.kind, ExprKind::Var(ns) if ns == "tensor") && self.lookup("tensor").is_none() {
                if !self.features.contains("tensor") {
                    self.use_feature("tensor", "tensor", span);
                    for a in args.iter_mut() {
                        self.infer(a, None);
                    }
                    return Ty::Unknown;
                }
                if name == "matmulFast" {
                    self.use_feature("tensor", "tensor.matmulFast", span);
                }
                let q = crate::tensor::fn_name(name);
                if self.fns.contains_key(&q) {
                    let args = std::mem::take(args);
                    let mut targs = std::mem::take(targs);
                    if targs.is_empty() {
                        let dim_of = |a: Option<&Expr>| match a.map(|x| &x.kind) {
                            Some(ExprKind::Int(n)) if *n >= 0 => Ty::dim(*n as u64),
                            _ => Ty::any_dim(),
                        };
                        match name.as_str() {
                            "zeros" => targs = vec![dim_of(args.first()), dim_of(args.get(1))],
                            "from" => targs = vec![dim_of(args.get(1)), dim_of(args.get(2))],
                            _ => {}
                        }
                    }
                    e.kind = ExprKind::Call { name: q, args, targs };
                } else {
                    let names = [
                        "zeros",
                        "from",
                        "matmul",
                        "matmulFast",
                        "add",
                        "sub",
                        "mul",
                        "scale",
                        "relu",
                        "addRow",
                        "transpose",
                        "argmax",
                        "get",
                        "sum",
                    ];
                    for a in args.iter_mut() {
                        self.infer(a, None);
                    }
                    self.err(
                        Diagnostic::new("MARMOT-E205", span, format!("unknown standard function `tensor.{name}`"))
                            .hint(format!("tensor has {} (docs/builtins/tensor.md).", names.join(", ")))
                            .fix("tensor.matmul(a, b)"),
                    );
                    return Ty::Unknown;
                }
            }
        }
        // namespace call `str.charCount(x)` → StdCall; constant `Math.PI` → StdCall without arguments
        if let ExprKind::Method { recv, name, args, targs } = &mut e.kind {
            if let ExprKind::Var(ns) = &recv.kind {
                if stdlib::NAMESPACES.contains(&ns.as_str()) && self.lookup(ns).is_none() {
                    if stdlib::ns_const(ns, name).is_some() {
                        self.err(Diagnostic::new(
                            "MARMOT-E205",
                            span,
                            format!("`{ns}.{name}` is a value, not a function"),
                        ));
                    }
                    let full = format!("{ns}.{name}");
                    let args = std::mem::take(args);
                    let targs = std::mem::take(targs);
                    e.kind = ExprKind::StdCall { name: full, args, targs };
                }
            }
        }
        if let ExprKind::Field(recv, name) = &e.kind {
            if let ExprKind::Var(ns) = &recv.kind {
                if stdlib::NAMESPACES.contains(&ns.as_str()) && self.lookup(ns).is_none() {
                    let full = format!("{ns}.{name}");
                    let t = stdlib::ns_const(ns, name);
                    e.kind = ExprKind::StdCall { name: full.clone(), args: Vec::new(), targs: Vec::new() };
                    return match t {
                        Some(t) => t,
                        None => {
                            self.err(Diagnostic::new("MARMOT-E205", span, format!("unknown value `{full}`")));
                            Ty::Unknown
                        }
                    };
                }
            }
        }
        // `json.toString(v)` / `json.toStringPretty(v)` of a data value that is not `Json`:
        // `json.encode(v)` first (serde_json's `to_string` takes any value it can serialize)
        if let ExprKind::StdCall { name, args, .. } = &mut e.kind {
            if matches!(name.as_str(), "json.toString" | "json.toStringPretty") && args.len() == 1 {
                let t = self.trial_type(&args[0]);
                let is_json =
                    matches!(&t, Ty::Named(n) if n == "Json") || self.resolve(&t) == self.resolve(&Ty::named("Json"));
                if t != Ty::Unknown && !is_json {
                    let at = args[0].span;
                    let v = std::mem::replace(&mut args[0], Expr::new(ExprKind::Int(0), at));
                    args[0] = Expr::new(std_call("json.encode", vec![v]), at);
                }
            }
        }
        // a name an official package gives (`table`, `http.json`, `simd.matmulFast`)
        let gated_name = match &e.kind {
            ExprKind::StdCall { name, .. } => Some(name.clone()),
            ExprKind::Call { name, .. } if name == "table" => Some(name.clone()),
            _ => None,
        };
        if let Some(feature) = gated_name.as_deref().and_then(crate::official::feature_of_call) {
            self.use_feature(feature, gated_name.as_deref().unwrap_or_default(), span);
        }
        // `f(x)` on a local function value
        if let ExprKind::Call { name, args, targs } = &mut e.kind {
            if !name.contains(QUAL) && self.lookup(name).is_some() {
                if !targs.is_empty() {
                    self.err(Diagnostic::new("MARMOT-E212", span, "a function value takes no type arguments"));
                }
                let callee = Expr::new(ExprKind::Var(name.clone()), span);
                let args = std::mem::take(args);
                e.kind = ExprKind::Apply { callee: Box::new(callee), args };
                return self.apply_fn(e);
            }
        }
        match &mut e.kind {
            ExprKind::Call { name, args, targs } => {
                let name = name.clone();
                if let Some(f) = self.fns.get(&name).cloned() {
                    if !f.tparams.is_empty() {
                        self.facts.calls.entry(self.current_fn.clone()).or_default().push((name.clone(), span));
                        if self.in_const_init {
                            self.err(Diagnostic::new(
                                "MARMOT-E114",
                                span,
                                "module-level const cannot call user functions",
                            ));
                        }
                        // instantiate: T_i → inference variable i
                        let vars: Vec<Ty> = (0..f.tparams.len() as u32).map(Ty::Var).collect();
                        let sig = Sig {
                            vars: f.tparams.len() as u32,
                            params: f.params.iter().map(|p| subst_params(p, &f.tparams, &vars)).collect(),
                            ret: subst_params(&f.ret, &f.tparams, &vars),
                            min: f.params.len(),
                            rest: false,
                        };
                        let explicit = targs.clone();
                        let t = self.apply_sig_in(local_name(&name), &sig, args, want, span, &explicit, true);
                        *targs = self.last_subst.iter().map(|x| x.clone().unwrap_or(Ty::Unknown)).collect();
                        return t;
                    }
                    if !targs.is_empty() {
                        self.err(Diagnostic::new(
                            "MARMOT-E212",
                            span,
                            format!("`{}` is not a generic function and takes no type arguments", local_name(&name)),
                        ));
                    }
                    self.facts.calls.entry(self.current_fn.clone()).or_default().push((name.clone(), span));
                    if self.in_const_init {
                        self.err(
                            Diagnostic::new(
                                "MARMOT-E114",
                                span,
                                "module-level const cannot call user functions",
                            )
                            .ts("Functions run when the module is loaded (initialization order problems).")
                            .hint("A top-level const is built only from literals, standard functions and earlier consts.")
                            .fix("Call it inside a function."),
                        );
                    }
                    // an argument left out where the parameter may be undefined (`x?: T`) is undefined
                    while args.len() < f.params.len() && matches!(self.resolve(&f.params[args.len()]), Ty::Option(_)) {
                        let mut none = Expr::new(std_call("#nil.undefined", Vec::new()), span);
                        none.ty = f.params[args.len()].clone();
                        args.push(none);
                    }
                    if args.len() != f.params.len() {
                        // a method's receiver is its first parameter: count what was written
                        let recv = usize::from(f.params.first().is_some_and(|_| self.is_method(&name)));
                        self.err(arity(span, local_name(&name), f.params.len() - recv, args.len() - recv));
                    }
                    for (a, p) in args.iter_mut().zip(f.params.iter()) {
                        if matches!(p, Ty::Cap(_)) {
                            if let ExprKind::Var(_) = a.kind {
                                self.allowed_cap = Some(a.span);
                            }
                        }
                        self.expect(a, p);
                        self.allowed_cap = None;
                        if a.ty == Ty::Regex {
                            self.err(regex_pos(a.span));
                        }
                    }
                    for a in args.iter_mut().skip(f.params.len()) {
                        self.infer(a, None);
                    }
                    return f.ret;
                }
                // `unwrapOr(x, d)` where `x` can never be missing (an `xs[i]` known to exist) is `x`
                if name == "unwrapOr" && args.len() == 2 {
                    let snap = self.snapshot();
                    let t = self.infer(&mut args[0], None);
                    let plain = !matches!(self.resolve(&t), Ty::Option(_) | Ty::Null(_) | Ty::Unknown | Ty::Var(_));
                    if plain && self.nullable(&t).is_none() {
                        self.expect(&mut args[1], &t);
                        let first = args.swap_remove(0);
                        *e = first;
                        return t;
                    }
                    self.restore(snap);
                }
                if let Some(sig) = stdlib::global_fn(&name) {
                    let explicit = targs.clone();
                    let t = self.apply_sig(&name, &sig, args, want, span, &explicit);
                    self.std_extra(&name, args, &t, span);
                    return t;
                }
                for a in args.iter_mut() {
                    self.infer(a, None);
                }
                if name == "SharedArrayBuffer.new" {
                    self.err(no_shared_memory(span, "SharedArrayBuffer"));
                } else if let Some(class) = name.strip_suffix(".new") {
                    self.err(
                        Diagnostic::new(
                            "MARMOT-E103",
                            span,
                            format!("`{}` is not a class, so new cannot be used", local_name(class)),
                        )
                        .ts("new creates objects.")
                        .hint("new is only for the classes of this program. Build records with literals.")
                        .fix("const p: Point = { x: 1, y: 2 };"),
                    );
                } else if !FORBIDDEN_GLOBALS.contains(&name.as_str()) {
                    if self.lookup(&name).is_some() {
                        self.err(Diagnostic::new("MARMOT-E113", span, format!("`{name}` is not a function")));
                    } else {
                        self.err(unknown_name(span, &name));
                    }
                }
                Ty::Unknown
            }
            ExprKind::StdCall { name, args, targs }
                if name == crate::syntax::INSTANCEOF && args.len() == 1 && targs.len() == 1 =>
            {
                let class = targs[0].clone();
                self.instance_of(&mut args[0], &class, span)
            }
            ExprKind::StdCall { name, .. } if name.starts_with("#ta.") => self.typed_std(e),
            ExprKind::StdCall { name, .. } if name.starts_with("#bits.") => self.bit_std(e),
            ExprKind::StdCall { name, .. } if name.starts_with("#worker.") => self.worker_std(e),
            ExprKind::StdCall { name, .. } if name.starts_with("#text.") => self.text_std(e),
            ExprKind::StdCall { name, .. } if name.starts_with("simd.") => self.simd_call(e),
            ExprKind::StdCall { name, args, targs } => {
                let name = name.clone();
                let (ns, f) = name.split_once('.').unwrap_or(("", ""));
                match stdlib::ns_fn(ns, f) {
                    Some(sig) => {
                        let explicit = targs.clone();
                        let t = self.apply_sig(&name, &sig, args, want, span, &explicit);
                        // `new Map<K, V>()`, `new Set<T>()`: the written key type follows the
                        // rules of a written `Map<K, V>` (an annotation reports its own)
                        if !explicit.is_empty()
                            && matches!(
                                name.as_str(),
                                "map.empty"
                                    | "#map.copy"
                                    | "#set.new"
                                    | "#coll.newDeque"
                                    | "#coll.newHeap"
                                    | "#coll.newSorted"
                            )
                        {
                            self.validate_ty(&t, span, false);
                        }
                        self.std_extra(&name, args, &t, span);
                        if name == "http.match" {
                            return self.route_type(args, span);
                        }
                        t
                    }
                    None => {
                        for a in args.iter_mut() {
                            self.infer(a, None);
                        }
                        if let Some((code, hint, fix)) = stdlib::missing_ns_advice(ns, f) {
                            self.err(
                                Diagnostic::new(code, span, format!("`{name}` does not exist")).hint(hint).fix(fix),
                            );
                        } else if stdlib::ns_const(ns, f).is_some() {
                            // reported where the call was rewritten
                        } else if ns == "http" {
                            // a member of the `http-server` package's namespace
                            let mut d =
                                Diagnostic::new("MARMOT-E205", span, format!("unknown standard function `{name}`"));
                            d = match (crate::official::member_advice(ns, f), crate::official::nearest_member(ns, f)) {
                                (Some((hint, fix)), _) => d.hint(hint).fix(fix),
                                (None, Some(near)) => d
                                    .hint(format!("Did you mean `{ns}.{near}`? The members of `http` are {}; see docs/packages/http-server.md.", crate::official::members(ns).join(", ")))
                                    .fix(format!("{ns}.{near}(...)")),
                                (None, None) => d
                                    .hint(format!("The members of `http` are {}; see docs/packages/http-server.md (made by `marmot add`; `marmot explain http-server` prints it).", crate::official::members(ns).join(", ")))
                                    .fix("http.json(200, json.encode(value))"),
                            };
                            self.err(d);
                        } else {
                            self.err(
                                match crate::reference::similar(None, f) {
                                    Some(near) => Diagnostic::new("MARMOT-E205", span, format!("unknown standard function `{name}`"))
                                        .hint(format!("Did you mean `{ns}.{near}`? The standard functions are in docs/reference/README.md."))
                                        .fix(format!("{ns}.{near}(...)")),
                                    None => Diagnostic::new("MARMOT-E205", span, format!("unknown standard function `{name}`"))
                                        .hint("The standard functions are in docs/reference/README.md.")
                                        .fix("pick one of the functions in docs/reference/README.md"),
                                },
                            );
                        }
                        Ty::Unknown
                    }
                }
            }
            ExprKind::Method { recv, name: name_slot, args, targs } => {
                let mut name = name_slot.clone();
                let explicit = targs.clone();
                if let ExprKind::Var(_) = recv.kind {
                    self.allowed_cap = Some(recv.span);
                }
                let before = self.diags.len();
                let mut rt = self.infer(recv, None);
                self.allowed_cap = None;
                if self.is_row_read(recv) {
                    self.row_of(recv);
                    rt = recv.ty.clone();
                }
                // a class method: `x.m(a)` → `P.m(x, a)`
                if let Ty::Named(c) | Ty::App(c, _) = &rt {
                    let full = member_name(c, &name);
                    if self.classes.contains(c) && self.fns.contains_key(&full) {
                        // the receiver is checked again as the first argument
                        self.diags.truncate(before);
                        let recv = std::mem::replace(recv, Box::new(Expr::new(ExprKind::Int(0), span)));
                        let mut all = vec![*recv];
                        all.append(args);
                        // explicit `x.m<U>()` names only the method's own type parameters
                        let targs = match (&rt, explicit.is_empty()) {
                            (Ty::App(_, cargs), false) => cargs.iter().cloned().chain(explicit).collect(),
                            _ => explicit,
                        };
                        e.kind = ExprKind::Call { name: full, args: all, targs };
                        return self.call(e, want);
                    }
                }
                let r = self.resolve(&rt);
                // `[...xs].sort(c)`, `xs.slice().reverse()`: the array is a fresh copy, so changing it
                // in place and `toSorted` / `toReversed` give the same result as in TS
                if let (Ty::Array(_), "sort" | "reverse") = (&r, name.as_str()) {
                    let fresh = match &recv.kind {
                        ExprKind::Array(_) => true,
                        ExprKind::Method { name: m, .. } => {
                            matches!(
                                m.as_str(),
                                "slice"
                                    | "map"
                                    | "filter"
                                    | "concat"
                                    | "toSorted"
                                    | "toReversed"
                                    | "toSpliced"
                                    | "flat"
                                    | "flatMap"
                                    | "split"
                            )
                        }
                        _ => false,
                    };
                    if fresh {
                        name = if name == "sort" { "toSorted".into() } else { "toReversed".into() };
                        *name_slot = name.clone();
                    }
                }
                if r == Ty::Unknown {
                    for a in args.iter_mut() {
                        self.infer(a, None);
                    }
                    return Ty::Unknown;
                }
                // `r.f(x)` where field `f` holds a function
                if let Ty::Record(fs) = &r {
                    if fs.iter().any(|(n, t)| *n == name && matches!(self.resolve(t), Ty::Fn(..))) {
                        let recv = std::mem::replace(recv, Box::new(Expr::new(ExprKind::Int(0), span)));
                        let rspan = recv.span;
                        let callee = Expr::new(ExprKind::Field(recv, name), Span::new(rspan.start, span.end));
                        let args = std::mem::take(args);
                        e.kind = ExprKind::Apply { callee: Box::new(callee), args };
                        self.diags.truncate(before);
                        return self.apply_fn(e);
                    }
                }
                if matches!(r, Ty::Worker(..) | Ty::WorkerScope(_)) {
                    let recv = std::mem::replace(recv, Box::new(Expr::new(ExprKind::Int(0), span)));
                    let (name, args) = (name.clone(), std::mem::take(args));
                    self.diags.truncate(before);
                    return self.worker_method(e, &r, *recv, &name, args);
                }
                // a union of string literals is a string (as in TS)
                let r = if is_str_union(&r) { Ty::Str } else { r };
                // an `int` is a TS number too: `n.toFixed(2)` is the double's method
                let r = if r == Ty::Int
                    && stdlib::method(&r, &name).is_none()
                    && stdlib::method(&Ty::Float, &name).is_some()
                {
                    self.coerce(recv, &Ty::Int, &Ty::Float);
                    Ty::Float
                } else {
                    r
                };
                // `s.charCodeAt(i)` is TS's own call where `0 <= i < s.length` is known (the same facts
                // that let `xs[i]` be an element); elsewhere it is NaN in TS, so it stays refused
                let char_code_blocked = r == Ty::Str && name == "charCodeAt" && {
                    let n = self.diags.len();
                    let mut probe: Vec<Expr> = args.clone();
                    for a in probe.iter_mut() {
                        self.infer(a, None);
                    }
                    self.diags.truncate(n);
                    !(probe.len() == 1
                        && self.resolve(&probe[0].ty) == Ty::Int
                        && self.in_range(&self.range_facts.clone(), recv, &probe[0], None))
                };
                if let Some(mut sig) = stdlib::method(&r, &name).filter(|_| !char_code_blocked) {
                    if let (Ty::Array(el), "toSorted", true) = (&r, name.as_str(), args.is_empty()) {
                        if !self.sub(el, &Ty::Str) {
                            self.err(
                                Diagnostic::new(
                                    "MARMOT-E212",
                                    span,
                                    format!(
                                        "toSorted() without a compare function works only on string[] (got {})",
                                        rt.show()
                                    ),
                                )
                                .ts("Without a compare function values are compared as text (10 sorts before 9).")
                                .hint("Pass a compare function that returns an int, e.g. (a, b) => a - b on ints.")
                                .fix("xs.toSorted((a, b) => a < b ? -1 : a > b ? 1 : 0)"),
                            );
                        }
                    }
                    if let (Ty::Array(el), "includes" | "indexOf" | "lastIndexOf") = (&r, name.as_str()) {
                        let prim = matches!(self.resolve(el), Ty::Int | Ty::Float | Ty::Bool | Ty::Str | Ty::StrLit(_))
                            || matches!(self.resolve(el), Ty::Union(ref i) if i.iter().all(|x| matches!(x, Ty::StrLit(_))));
                        if !prim {
                            self.err(
                                Diagnostic::new(
                                    "MARMOT-E209",
                                    span,
                                    format!(
                                        "{name} works only on arrays of primitive values (string, number, boolean)"
                                    ),
                                )
                                .ts("includes searches with === (identity).")
                                .hint("Search records with some and equals.")
                                .fix("items.some((x) => equals(x, target))"),
                            );
                        }
                        // literal-union arrays accept any string to search for
                        if matches!(self.resolve(el), Ty::StrLit(_) | Ty::Union(_)) {
                            sig.params[0] = Ty::Str;
                        }
                    }
                    if let (Ty::Array(el), "join") = (&r, name.as_str()) {
                        // numbers and booleans are joined as their text (TS's ToString)
                        let kind = match self.resolve(el) {
                            Ty::Int => Some(0),
                            Ty::Float => Some(1),
                            Ty::Bool => Some(2),
                            _ => None,
                        };
                        if let Some(k) = kind {
                            let at = recv.span;
                            wrap(recv, Ty::arr(Ty::Str), |x| {
                                std_call(
                                    "#arr.toStrings",
                                    vec![x, Expr { kind: ExprKind::Int(k), span: at, ty: Ty::Int }],
                                )
                            });
                        } else if !self.sub(el, &Ty::Str) {
                            self.err(
                                Diagnostic::new(
                                    "MARMOT-E204",
                                    span,
                                    format!("join works only on string[] (got {})", rt.show()),
                                )
                                .hint("Turn the values into text with map first.")
                                .fix("items.map((n) => `${n}`).join(\",\")"),
                            );
                        }
                    }
                    self.to_integer = matches!(r, Ty::Str | Ty::StrLit(_) | Ty::Array(_) | Ty::Float);
                    let t = self.apply_sig(&name, &sig, args, want, span, &explicit);
                    if let (Ty::Cap(Cap::Db), "findBy", [table, field, value]) = (&r, name.as_str(), &args[..]) {
                        self.check_find_by(table, field, value);
                    }
                    if let (Ty::Cap(Cap::Fs), "jsonLines", Ty::Result(lines, _)) = (&r, name.as_str(), &t) {
                        if let Ty::Coll(_, want, _) = &**lines {
                            if !matches!(**want, Ty::Unknown) && !self.plain_data(want, &mut Vec::new()) {
                                self.err(
                                    Diagnostic::new(
                                        "MARMOT-E201",
                                        span,
                                        format!("fs.jsonLines cannot read {}", want.show()),
                                    )
                                    .hint("The line type must be a concrete data type, as for json.decode (no functions, capabilities, type parameters or classes).")
                                    .fix("fs.jsonLines<{ id: int }>(path)"),
                                );
                            }
                        }
                    }
                    return t;
                }
                // an arrow function given to a missing method is not checked on its own
                for a in args.iter_mut().filter(|a| !matches!(a.kind, ExprKind::Lambda { .. })) {
                    self.infer(a, None);
                }
                if let Some((code, hint, fix)) = stdlib::missing_method_advice(&r, &name) {
                    let mut d = Diagnostic::new(code, span, format!("{} has no method .{name}()", rt.show()))
                        .ts(format!("Uses .{name}()."))
                        .hint(hint)
                        .fix(fix);
                    if let Some(edit) = missing_method_edit(&r, &name, span, recv.span, args) {
                        d = d.edit(edit);
                    }
                    if name == "forEach" {
                        if let Some((call, stmt)) = self.for_each_stmt.filter(|(call, _)| *call == span) {
                            debug_assert_eq!(call, span);
                            if let Some(e) = for_each_edit(&r, recv.span, args, stmt) {
                                d = d.edit(e);
                            }
                        }
                    }
                    self.err(d);
                } else {
                    let kind = match &r {
                        Ty::Str | Ty::StrLit(_) => Some(crate::reference::Recv::Str),
                        Ty::Array(_) => Some(crate::reference::Recv::Arr),
                        Ty::Map(..) => Some(crate::reference::Recv::Map),
                        Ty::Int => Some(crate::reference::Recv::Int),
                        Ty::Float => Some(crate::reference::Recv::Float),
                        _ => None,
                    };
                    let mut d = Diagnostic::new("MARMOT-E205", span, format!("{} has no method .{name}()", rt.show()));
                    if let Ty::Cap(Cap::Db) = &r {
                        // a member of the `sqlite` package's capability
                        d = match (crate::official::member_advice("db", &name), crate::official::nearest_member("db", &name)) {
                            (Some((hint, fix)), _) => d.hint(hint).fix(fix),
                            (None, Some(near)) => d
                                .hint(format!("Did you mean `db.{near}`? The methods of `db` are {}; see docs/packages/sqlite.md.", crate::official::members("db").join(", ")))
                                .fix(format!("db.{near}(...)")),
                            (None, None) => d
                                .hint(format!("The methods of `db` are {}; see docs/packages/sqlite.md (made by `marmot add`; `marmot explain sqlite` prints it).", crate::official::members("db").join(", ")))
                                .fix("db.get(notes, id)"),
                        };
                        if name == "table" && explicit.is_empty() && args.len() == 1 {
                            d = d.edit(Edit::new(span).t("table(").s(args[0].span).t(")"));
                        }
                        self.err(d);
                        return Ty::Unknown;
                    }
                    d = match kind.and_then(|k| crate::reference::similar(Some(k), &name)) {
                        Some(near) => d
                            .hint(format!("Did you mean `.{near}()`? The methods of {} are in docs/builtins.md.", rt.show()))
                            .fix(format!("x.{near}(...)")),
                        None => d
                            .hint("This method does not exist for this type in marmot. TS built-ins are listed in docs/builtins.md, standard functions in docs/reference/README.md.")
                            .fix("use a method from docs/builtins.md, or a function from docs/reference/README.md"),
                    };
                    self.err(d);
                }
                Ty::Unknown
            }
            _ => Ty::Unknown,
        }
    }

    /// Generic application: bind from the expected type, then arguments, then lambdas.
    pub(crate) fn apply_sig(
        &mut self,
        name: &str,
        sig: &Sig,
        args: &mut [Expr],
        want: Option<&Ty>,
        span: Span,
        explicit: &[Ty],
    ) -> Ty {
        self.apply_sig_in(name, sig, args, want, span, explicit, false)
    }

    /// `user`: a generic function of the program, which takes function values (closures);
    /// a standard function runs its arrow function arguments in place.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn apply_sig_in(
        &mut self,
        name: &str,
        sig: &Sig,
        args: &mut [Expr],
        want: Option<&Ty>,
        span: Span,
        explicit: &[Ty],
        user: bool,
    ) -> Ty {
        let to_integer = std::mem::replace(&mut self.to_integer, false);
        let mut s: Vec<Option<Ty>> = vec![None; sig.vars as usize];
        if !explicit.is_empty() {
            if explicit.len() == sig.vars as usize {
                for (i, t) in explicit.iter().enumerate() {
                    self.validate_ty(t, span, false);
                    s[i] = Some(t.clone());
                }
            } else {
                self.err(Diagnostic::new(
                    "MARMOT-E212",
                    span,
                    format!("{name} needs {} type arguments (got {})", sig.vars, explicit.len()),
                ));
            }
        }
        let fitted;
        let sig = match sig.for_args(args.len()) {
            Some(params) => {
                fitted = Sig { params, ..sig.clone() };
                &fitted
            }
            None => {
                let want = if sig.rest {
                    format!("at least {}", sig.min)
                } else if sig.min < sig.params.len() {
                    format!("{} to {}", sig.min, sig.params.len())
                } else {
                    format!("{}", sig.params.len())
                };
                let shown: Vec<String> = sig.params.iter().map(|p| p.show()).collect();
                self.err(
                    Diagnostic::new(
                        "MARMOT-E212",
                        span,
                        format!("{name} expects {want} arguments, got {}", args.len()),
                    )
                    .hint(format!("Parameters: ({}).", shown.join(", ")))
                    .fix(format!("{name}({})", shown.join(", "))),
                );
                sig
            }
        };
        if let Some(w) = want {
            // (not from a tensor shape: the arguments say what the sizes are, and a wrong
            // expectation should be reported where it is written, on the result)
            if contains_var(&sig.ret) && self.tensor_dims(w).is_none() {
                self.bind_from(&sig.ret, w, &mut s, 0);
            }
        }
        // `xs.map(f)`: `(x, i) => f(x)` (TS passes every argument; f reads its own)
        if !user {
            for (a, p) in args.iter_mut().zip(sig.params.iter()) {
                if let Ty::Fn(ps, _) = p {
                    if !matches!(a.kind, ExprKind::Lambda { .. }) {
                        self.eta_expand(a, ps.len(), name);
                    }
                }
            }
        }
        // non-lambda args first
        let mut shape_failed = false;
        for (ai, (a, p)) in args.iter_mut().zip(sig.params.iter()).enumerate() {
            if matches!(a.kind, ExprKind::Lambda { .. }) {
                continue;
            }
            let p_now = subst(p, &s);
            let cap_param = matches!(p_now, Ty::Cap(_));
            if cap_param {
                if let ExprKind::Var(_) = a.kind {
                    self.allowed_cap = Some(a.span);
                }
            }
            let int_var = contains_var(p) && self.resolve(&p_now) == Ty::Int;
            let t = if contains_var(&p_now) {
                self.infer(a, None)
            } else if int_var {
                // bound to `int` by an earlier argument; a `number` here makes it `number`
                self.infer(a, Some(&p_now))
            } else if to_integer && p_now == Ty::Int {
                self.expect_integer(a, "#num.toInteger")
            } else if self.tensor_dims(&p_now).is_some() {
                let t = self.infer(a, Some(&p_now));
                if !self.sub(&t, &p_now) && !self.coerce(a, &t, &p_now) {
                    match self.shape_arg_mismatch(a, name, ai, &p_now, &t) {
                        Some(d) => self.err(d),
                        None => self.mismatch(a, &t, &p_now),
                    }
                }
                t
            } else {
                self.expect(a, &p_now)
            };
            self.allowed_cap = None;
            if contains_cap(&t) && !cap_param {
                self.err(cap_leak(a.span, "passed here"));
            }
            if (contains_var(&p_now) && !self.unify(&p_now, &t, &mut s)) || (int_var && !self.unify(p, &t, &mut s)) {
                if let Some(d) = self.shape_arg_mismatch(a, name, ai, &p_now, &t) {
                    self.err(d);
                    shape_failed = true;
                    continue;
                }
                self.err(Diagnostic::new(
                    "MARMOT-E201",
                    a.span,
                    format!("argument type mismatch in {name}: expected {}, got {}", subst(p, &s).show(), t.show()),
                ));
            }
        }
        // `mapAll([1, 2], (x: number) => …)`: the written parameter types count (T is number)
        if user {
            for (a, p) in args.iter().zip(sig.params.iter()) {
                let (ExprKind::Lambda { params, .. }, Ty::Fn(ps, _)) = (&a.kind, p) else { continue };
                for (lp, pt) in params.iter().zip(ps.iter()) {
                    if let Some(t) = &lp.ty {
                        if contains_var(pt) {
                            self.unify(pt, t, &mut s);
                        }
                    }
                }
            }
        }
        // lambdas; again when an `int` type argument became `number` while checking them (the
        // arrow functions' parameters may have that type: `reduce((acc, x) => acc + x, 0)`)
        let saved: Vec<(usize, Expr)> = args
            .iter()
            .enumerate()
            .filter(|(_, a)| matches!(a.kind, ExprKind::Lambda { .. }))
            .map(|(i, a)| (i, a.clone()))
            .collect();
        for round in 0..2 {
            let snap = self.snapshot();
            let mut rerun = false;
            for (a, p) in args.iter_mut().zip(sig.params.iter()) {
                if !matches!(a.kind, ExprKind::Lambda { .. }) {
                    continue;
                }
                let p_now = subst(p, &s);
                let Ty::Fn(ps, r) = p_now else {
                    self.err(Diagnostic::new("MARMOT-E113", a.span, format!("{name} does not take a function")));
                    continue;
                };
                // a result bound to `int` may still turn out to be a `number`: infer it
                let r = match p {
                    Ty::Fn(_, pr) if contains_var(pr) && self.resolve(&r) == Ty::Int => (**pr).clone(),
                    _ => *r,
                };
                // a sort comparison is a function value the runtime calls (V8's order of calls)
                self.next_lambda_value = name == "toSorted";
                let t = self.lambda(a, &ps, &r);
                if let Ty::Fn(_, got_r) = &t {
                    if contains_var(&r) {
                        self.widened.set(false);
                        self.unify(&r, got_r, &mut s);
                        rerun |= self.widened.get();
                    }
                }
            }
            if !rerun || round == 1 {
                break;
            }
            self.restore(snap);
            for (i, a) in &saved {
                args[*i] = a.clone();
            }
        }
        // a generic function of the program gets function values, and so does a sort
        if user || name == "toSorted" {
            for (a, p) in args.iter_mut().zip(sig.params.iter()) {
                if matches!(a.kind, ExprKind::Lambda { .. }) {
                    let pf = subst(p, &s);
                    if !contains_var(&pf) {
                        self.fn_value_of_checked(a, &pf);
                    }
                }
            }
        }
        // arguments checked as `int` where the type argument became `number`
        for (a, p) in args.iter_mut().zip(sig.params.iter()) {
            if matches!(a.kind, ExprKind::Lambda { .. }) {
                continue;
            }
            let pf = subst(p, &s);
            if !contains_var(&pf) && !self.sub(&a.ty, &pf) {
                let at = a.ty.clone();
                self.coerce(a, &at, &pf);
            }
        }
        let ret = subst(&sig.ret, &s);
        self.last_subst = s;
        if contains_var(&ret) {
            // an argument that already has an error (type unknown) is the cause, not a missing annotation
            if !shape_failed && !args.iter().any(|a| matches!(a.ty, Ty::Unknown)) {
                self.err(cannot_infer(span));
            }
            return Ty::Unknown;
        }
        ret
    }

    pub(crate) fn bind_from(&self, pat: &Ty, t: &Ty, s: &mut Vec<Option<Ty>>, d: u32) {
        if d > MAX_DEPTH {
            return;
        }
        match pat {
            Ty::Var(i) => {
                if s[*i as usize].is_none() && !contains_var(t) && *t != Ty::Unknown {
                    s[*i as usize] = Some(t.clone());
                }
            }
            Ty::App(n, pa) => match t {
                Ty::App(m, ta) if n == m && pa.len() == ta.len() => {
                    for (x, y) in pa.iter().zip(ta.iter()) {
                        self.bind_from(x, y, s, d + 1);
                    }
                }
                _ => {
                    let body = self.resolve(pat);
                    self.bind_from(&body, t, s, d + 1);
                }
            },
            _ => {
                let t = self.resolve(t);
                match (pat, &t) {
                    (Ty::Record(f1), Ty::Record(f2)) if f1.len() == f2.len() => {
                        for ((n1, a), (n2, b)) in f1.iter().zip(f2.iter()) {
                            if n1 == n2 {
                                self.bind_from(a, b, s, d + 1);
                            }
                        }
                    }
                    (Ty::Option(a), Ty::Option(b))
                    | (Ty::Null(a), Ty::Null(b))
                    | (Ty::Array(a), Ty::Array(b))
                    | (Ty::Table(a), Ty::Table(b))
                    | (Ty::WorkerScope(a), Ty::WorkerScope(b)) => self.bind_from(a, b, s, d + 1),
                    (Ty::Option(a), Ty::Null(b)) | (Ty::Null(a), Ty::Option(b)) => self.bind_from(a, b, s, d + 1),
                    (Ty::Result(a1, b1), Ty::Result(a2, b2))
                    | (Ty::Map(a1, b1), Ty::Map(a2, b2))
                    | (Ty::Worker(a1, b1), Ty::Worker(a2, b2)) => {
                        self.bind_from(a1, a2, s, d + 1);
                        self.bind_from(b1, b2, s, d + 1);
                    }
                    (Ty::Coll(k1, a1, b1), Ty::Coll(k2, a2, b2)) if k1 == k2 => {
                        self.bind_from(a1, a2, s, d + 1);
                        self.bind_from(b1, b2, s, d + 1);
                    }
                    _ => {}
                }
            }
        }
    }

    pub(crate) fn unify(&self, pat: &Ty, t: &Ty, s: &mut Vec<Option<Ty>>) -> bool {
        match pat {
            Ty::Var(i) => match s[*i as usize].clone() {
                Some(bound) => {
                    if self.sub(t, &bound) {
                        true
                    } else if self.sub(&bound, t) {
                        s[*i as usize] = Some(widen(t));
                        true
                    } else if self.resolve(&bound) == Ty::Int && self.resolve(t) == Ty::Float {
                        // `Math.max(n, 0.5)`, `reduce((a, x) => a + x, 0)` over number[]: one
                        // number type in TS; the `int` arguments are converted after inference
                        s[*i as usize] = Some(Ty::Float);
                        self.widened.set(true);
                        true
                    } else {
                        self.resolve(&bound) == Ty::Float && self.resolve(t) == Ty::Int
                    }
                }
                None => {
                    if *t != Ty::Unknown {
                        s[*i as usize] = Some(widen(t));
                    }
                    true
                }
            },
            _ if !contains_var(pat) => self.sub(t, pat),
            Ty::App(n, pa) => match t {
                Ty::App(m, ta) if n == m && pa.len() == ta.len() => {
                    pa.iter().zip(ta.iter()).all(|(x, y)| self.unify(x, y, s))
                }
                _ => {
                    let body = self.resolve(pat);
                    body != Ty::Unknown && self.unify(&body, t, s)
                }
            },
            _ => {
                let rt = self.resolve(t);
                match (pat, &rt) {
                    (Ty::Record(f1), Ty::Record(f2)) => {
                        f1.len() == f2.len()
                            && f1.iter().zip(f2.iter()).all(|((n1, a), (n2, b))| n1 == n2 && self.unify(a, b, s))
                    }
                    (Ty::Fn(p1, r1), Ty::Fn(p2, r2)) => {
                        p1.len() >= p2.len()
                            && p1.iter().zip(p2.iter()).all(|(a, b)| self.unify(a, b, s))
                            && self.unify(r1, r2, s)
                    }
                    (Ty::Union(pv), Ty::Union(tv)) if pv.len() == tv.len() => {
                        pv.iter().zip(tv.iter()).all(|(a, b)| self.unify(a, b, s))
                    }
                    (Ty::Union(pv), _) => {
                        // one variant of a union pattern (e.g. a narrowed value)
                        for v in pv {
                            let mut trial = s.clone();
                            if self.unify(v, &rt, &mut trial) {
                                *s = trial;
                                return true;
                            }
                        }
                        false
                    }
                    (Ty::Option(a), Ty::Option(b))
                    | (Ty::Null(a), Ty::Null(b))
                    | (Ty::Array(a), Ty::Array(b))
                    | (Ty::Table(a), Ty::Table(b))
                    | (Ty::WorkerScope(a), Ty::WorkerScope(b)) => self.unify(a, b, s),
                    (Ty::Result(a1, b1), Ty::Result(a2, b2))
                    | (Ty::Map(a1, b1), Ty::Map(a2, b2))
                    | (Ty::Worker(a1, b1), Ty::Worker(a2, b2)) => self.unify(a1, a2, s) && self.unify(b1, b2, s),
                    (Ty::Coll(k1, a1, b1), Ty::Coll(k2, a2, b2)) if k1 == k2 => {
                        self.unify(a1, a2, s) && self.unify(b1, b2, s)
                    }
                    (_, Ty::Unknown) => true,
                    (Ty::Option(_) | Ty::Null(_), Ty::Union(_)) | (Ty::Result(..), Ty::Union(_)) => {
                        // a narrowed Option/Result variant
                        let ex = self.expand(&subst(pat, s));
                        self.sub(&rt, &ex)
                    }
                    _ => false,
                }
            }
        }
    }
}
