use super::*;

impl Checker {
    // ---------- module ----------

    pub fn check_program(&mut self, p: &mut Program) {
        let n = p.modules.len();
        let quals: Vec<String> = p.files.iter().map(|f| f.id.clone()).collect();
        let q = |m: usize, name: &str| format!("{}{QUAL}{name}", quals[m]);
        self.tensor_mod = p.files.iter().position(|f| f.id == crate::tensor::STD_ID);
        self.features = p.features.clone();
        self.gate_signatures(p);
        // 1. type aliases of every module
        for (m, module) in p.modules.iter().enumerate() {
            self.cur = m;
            for it in &module.items {
                if let Item::Type(t) = it {
                    if stdlib::STD_TYPE_NAMES.contains(&t.name.as_str())
                        || matches!(t.name.as_str(), "int" | "float" | "decimal" | "Map" | "RegExp")
                        || Cap::from_name(&t.name).is_some()
                    {
                        self.err(
                            Diagnostic::new("MARMOT-E214", t.span, format!("`{}` is a standard type name", t.name))
                                .fix("Choose another name."),
                        );
                        continue;
                    }
                    self.type_params.insert(q(m, &t.name), t.params.clone());
                    if !t.members.is_empty() {
                        self.enums.insert(q(m, &t.name), t.members.clone());
                    }
                    if t.class.is_some() {
                        self.classes.insert(q(m, &t.name));
                    }
                    if self.types.insert(q(m, &t.name), t.ty.clone()).is_some() {
                        self.err(Diagnostic::new(
                            "MARMOT-E214",
                            t.span,
                            format!("type `{}` is declared twice", t.name),
                        ));
                    }
                }
            }
        }
        // `interface A extends B`: A's own fields plus B's (repeated, so bases that extend
        // are merged first)
        type Ext = (String, usize, Ty, Vec<(Ty, Span)>);
        let ext: Vec<Ext> = p
            .modules
            .iter()
            .enumerate()
            .flat_map(|(m, module)| module.items.iter().map(move |it| (m, it)))
            .filter_map(|(m, it)| match it {
                Item::Type(t) if !t.extends.is_empty() => Some((q(m, &t.name), m, t.ty.clone(), t.extends.clone())),
                _ => None,
            })
            .collect();
        for round in 0..=ext.len() {
            for (name, m, own, bases) in &ext {
                let mut fields: Vec<(String, Ty)> = Vec::new();
                for (b, span) in bases {
                    match self.resolve(b) {
                        Ty::Record(fs) => {
                            for (n, t) in fs {
                                fields.retain(|(o, _)| *o != n);
                                fields.push((n, t));
                            }
                        }
                        other if round == ext.len() => {
                            self.cur = *m;
                            self.err(
                                Diagnostic::new(
                                    "MARMOT-E201",
                                    *span,
                                    format!("an interface extends only record types (got {})", other.show()),
                                )
                                .fix("interface B { ... }  interface A extends B { ... }"),
                            );
                        }
                        _ => {}
                    }
                }
                if let Ty::Record(fs) = own {
                    for (n, t) in fs {
                        fields.retain(|(o, _)| o != n);
                        fields.push((n.clone(), t.clone()));
                    }
                }
                self.types.insert(name.clone(), Ty::record(fields));
            }
        }
        // the merged record is the type (code generation reads it from the declaration)
        for (m, module) in p.modules.iter_mut().enumerate() {
            for it in module.items.iter_mut() {
                if let Item::Type(t) = it {
                    if !t.extends.is_empty() {
                        if let Some(merged) = self.types.get(&q(m, &t.name)) {
                            t.ty = merged.clone();
                        }
                    }
                }
            }
        }
        for (m, module) in p.modules.iter().enumerate() {
            self.cur = m;
            for it in &module.items {
                if let Item::Type(t) = it {
                    let ty = t.ty.clone();
                    self.validate_ty(&ty, t.span, false);
                    let me = q(m, &t.name);
                    if self.fn_reaches(&ty, &me, &mut BTreeSet::new(), false) {
                        self.err(
                            Diagnostic::new("MARMOT-E406", t.span, format!("the recursive type `{}` holds a function that takes or returns it", t.name))
                                .ts("A function may receive the value that holds it.")
                                .hint("A function value applied to itself could run forever, unseen by the termination checks. Keep functions out of recursive types; pass them as separate parameters.")
                                .fix(format!("type {} = {{ ... }}  without the function field, and a parameter f: (x: {}) => R", t.name, t.name)),
                        );
                    }
                    for (i, span) in t.class.iter().flat_map(|c| c.implements.iter()) {
                        self.validate_ty(i, *span, false);
                        let me = if t.params.is_empty() {
                            Ty::Named(q(m, &t.name))
                        } else {
                            Ty::App(q(m, &t.name), t.params.iter().map(|p| Ty::Param(p.clone())).collect())
                        };
                        let ok = self.sub(&self.resolve(&me), i);
                        if !ok {
                            self.err(
                                Diagnostic::new(
                                    "MARMOT-E201",
                                    *span,
                                    format!("the fields of class {} ({}) do not match {}", t.name, ty.show(), i.show()),
                                )
                                .ts("implements checks that the class has that shape.")
                                .hint("A record type needs exactly the same fields. Methods are not fields, so implements cannot require them.")
                                .fix(format!("type {} = {};", i.show(), ty.show())),
                            );
                        }
                    }
                }
            }
        }
        // 2. function signatures of every module
        for m in 0..n {
            self.cur = m;
            for it in &p.modules[m].items {
                if let Item::Fn(f) = it {
                    let qn = q(m, &f.name);
                    // A function may share a std namespace name: `list.map(...)` always means the
                    // namespace, because a function value has no members.
                    if self.fns.contains_key(&qn) || stdlib::global_fn(&f.name).is_some() {
                        self.err(
                            Diagnostic::new(
                                "MARMOT-E214",
                                f.span,
                                format!("function name `{}` is already taken (standard functions included)", f.name),
                            )
                            .fix("Choose another name."),
                        );
                        continue;
                    }
                    self.fns.insert(
                        qn,
                        FnSig {
                            tparams: f.tparams.clone(),
                            params: f.params.iter().map(|p| p.ty.clone()).collect(),
                            ret: f.ret.clone(),
                            span: f.span,
                        },
                    );
                }
            }
        }
        // 3. module constants, imports first
        let mut globals: Vec<HashMap<String, VarInfo>> = vec![HashMap::new(); n];
        for &m in &p.order.clone() {
            self.cur = m;
            self.scopes.clear();
            self.push();
            for (name, (t, kind)) in &p.imports[m] {
                if *kind == NameKind::Const {
                    if let Some(v) = globals[*t].get(name).cloned() {
                        self.scopes[0].insert(name.clone(), v);
                    }
                }
            }
            self.local_fns = self.module_fns(p, m);
            for it in p.modules[m].items.iter_mut() {
                if let Item::Const(c) = it {
                    if self.local_fns.contains(&c.name) {
                        self.err(Diagnostic::new(
                            "MARMOT-E214",
                            c.span,
                            format!("`{}` clashes with a function name", c.name),
                        ));
                    }
                    if let Some(t) = &c.ty {
                        let t = t.clone();
                        self.validate_ty(&t, c.span, false);
                    }
                    self.in_const_init = true;
                    let ty = match c.ty.clone() {
                        Some(t) => {
                            self.expect(&mut c.value, &t);
                            t
                        }
                        None => {
                            let t = self.infer(&mut c.value, None);
                            self.final_let_ty(&t, false, c.value.span)
                        }
                    };
                    self.in_const_init = false;
                    c.ty = Some(ty.clone());
                    self.declare(&c.name.clone(), ty.clone(), VarKind::Global, c.span);
                    globals[m].insert(
                        c.name.clone(),
                        VarInfo { ty, kind: VarKind::Global, origin: None, some: Vec::new(), lit: None },
                    );
                }
            }
            // 4. function bodies
            for it in p.modules[m].items.iter_mut() {
                if let Item::Fn(f) = it {
                    self.current_fn = q(m, &f.name);
                    self.check_fn(f);
                }
            }
            self.pop();
            // 5. entry shapes
            let test_file = p.files[m].id.ends_with(".test.marmot.ts");
            for it in &p.modules[m].items {
                if let Item::Fn(f) = it {
                    self.check_entry(f);
                    if test_file && f.name.starts_with("test") {
                        self.check_test_fn(f);
                    }
                }
            }
        }
        // 6. functions calling each other must end (a worker started in a cycle is E401)
        self.check_recursion(&quals);
        self.check_groups(p, &quals);
        // changes in place must give what TS gives (after every body: a call's result counts as
        // new when the function always returns a new value)
        let fns: Vec<(usize, String, &FnDef)> = p
            .modules
            .iter()
            .enumerate()
            .flat_map(|(m, module)| {
                module.items.iter().filter_map(move |it| match it {
                    Item::Fn(f) if !f.external => Some((m, f)),
                    _ => None,
                })
            })
            .map(|(m, f)| (m, q(m, &f.name), f))
            .collect();
        let fresh = crate::mutation::fresh_functions(fns.iter().map(|(_, n, f)| (n.as_str(), *f)));
        let only_workers = worker_only_handlers(fns.iter().map(|(_, _, f)| *f));
        let mut found = Vec::new();
        for (m, q, f) in &fns {
            let event = f.params.first().map(|p| p.name.as_str()).filter(|_| only_workers.contains(q));
            for d in crate::mutation::check(f, &|t| self.resolve(t), &fresh, event) {
                found.push((*m, d));
            }
            let has_fn = |t: &Ty| crate::cells::has_fn(t, &|n| self.alias_body(n));
            for d in crate::closures::capture_changes(f, &has_fn) {
                found.push((*m, d));
            }
        }
        let throws = crate::errors::analyze(p);
        found.extend(crate::errors::inline_throws(p, &throws));
        for (m, d) in found {
            self.cur = m;
            self.err(d);
        }
        p.used_features = self.used.clone();
    }

    /// Local names of the functions visible in module `m` (its own and imported ones).
    pub(crate) fn module_fns(&self, p: &Program, m: usize) -> HashSet<String> {
        let mut out: HashSet<String> = p.modules[m]
            .items
            .iter()
            .filter_map(|it| match it {
                Item::Fn(f) => Some(f.name.clone()),
                _ => None,
            })
            .collect();
        for (name, (_, kind)) in &p.imports[m] {
            if *kind == NameKind::Fn {
                out.insert(name.clone());
            }
        }
        out
    }

    /// In `*.test.marmot.ts`, functions named `test...` are tests: `function testName(): Check[]`.
    pub(crate) fn check_test_fn(&mut self, f: &FnDef) {
        let ret_ok = matches!(&f.ret, Ty::Array(x) if matches!(&**x, Ty::Named(n) if n == "Check"));
        // A test may take `db: Db` (a fresh in-memory database per test), `clock: Clock` (fixed
        // at 2026-01-01T00:00:00Z) and `rand: Rand` (seeded): fakes, so a test gives the same
        // result every run (like Jest's fake timers and a fixed seed).
        let params_ok = f.params.iter().all(|p| matches!(p.ty, Ty::Cap(Cap::Db | Cap::Clock | Cap::Rand)));
        if !params_ok || !ret_ok {
            self.err(
                Diagnostic::new(
                    "MARMOT-E215",
                    f.span,
                    format!("test function `{}` may take only `db: Db`, `clock: Clock` and `rand: Rand`, and returns Check[]", f.name),
                )
                .ts("Test functions throw through expect(...).")
                .hint("Collect the Check values returned by assertEqual(actual, expected) and assertTrue(condition) into an array and return it. Take `db: Db` if you need a database (a fresh in-memory database for each test), `clock: Clock` for a clock fixed at 1767225600000 (2026-01-01T00:00:00Z) and `rand: Rand` for seeded randomness (the same ids every run). Functions whose names do not start with test are helpers.")
                .fix(format!("function {}(): Check[] {{ return [assertEqual(add(1, 2), 3)]; }}", f.name)),
            );
        }
    }

    /// `main(cli: Cli, caps...): Exit` and the HTTP server `handle(req: HttpRequest, caps...): HttpResponse`.
    pub(crate) fn check_entry(&mut self, f: &FnDef) {
        let (first, ret, example) = match (f.exported, f.name.as_str()) {
            (true, "main") => ("Cli", "Exit", "export function main(cli: Cli, fs: Fs): Exit"),
            (true, "handle") => {
                ("HttpRequest", "HttpResponse", "export function handle(req: HttpRequest, db: Db): HttpResponse")
            }
            _ => return,
        };
        // `export function main(): int` (or boolean): prints the value.
        if f.name == "main" && f.params.is_empty() && matches!(f.ret, Ty::Int | Ty::Bool) {
            return;
        }
        let first_ok = matches!(f.params.first().map(|p| &p.ty), Some(Ty::Named(n)) if n == first);
        let rest_ok = f.params.iter().skip(1).all(|p| matches!(p.ty, Ty::Cap(_)));
        let ret_ok = matches!(&f.ret, Ty::Named(n) if n == ret);
        if !(first_ok && rest_ok && ret_ok) {
            self.err(
                Diagnostic::new(
                    "MARMOT-E215",
                    f.span,
                    format!(
                        "entry function `{}` must take `{first}` first, then only capabilities, and return `{ret}`",
                        f.name
                    ),
                )
                .hint("Capability parameters (Fs, Db, Net, Rand, Clock, Log): only the ones you need, in any order. A program that only computes a value may also be `export function main(): int` (or boolean).")
                .fix(example),
            );
        }
    }

    /// E401: a cycle in the call graph through other functions (mutual recursion). A function
    /// calling itself (directly or in its own arrow functions) is checked by E405 instead.
    pub(crate) fn check_recursion(&mut self, modules: &[String]) {
        let graph: BTreeMap<String, Vec<(String, Span)>> = self
            .facts
            .calls
            .iter()
            .map(|(k, v)| (k.clone(), v.iter().filter(|(c, _)| self.fns.contains_key(c)).cloned().collect()))
            .collect();
        let mut found = Vec::new();
        for (caller, edges) in &graph {
            // a direct self-call is checked by `decreases` (E405)
            // (functions calling each other are allowed: `decreases::check_group` looks at their
            // termination; only a worker started in a cycle stays an error)
            for (callee, span) in edges.iter().filter(|(_, s)| self.worker_starts.contains(s)) {
                // a path callee → ... → caller closes the cycle
                if let Some(path) = shortest_path(&graph, callee, caller) {
                    let mut cycle = vec![caller.clone()];
                    cycle.extend(path);
                    found.push((*span, cycle));
                }
            }
        }
        for (span, cycle) in found {
            let caller_mod = cycle[0].rsplit_once(QUAL).map(|(m, _)| m).unwrap_or("");
            self.cur = modules.iter().position(|m| m == caller_mod).unwrap_or(0);
            let shown = cycle.iter().map(|n| local_name(n)).collect::<Vec<_>>().join(" → ");
            self.err(
                Diagnostic::new("MARMOT-E401", span, format!("functions call each other recursively: {shown}"))
                    .ts("Functions may call each other in a cycle.")
                    .hint("Mutual recursion does not exist, so that every function can be shown to end. Merge into one function that calls itself (with a decreasing argument) or use a bounded for loop.")
                    .fix("function walk(t: Tree): int { … walk(t.left) … }  or  for (const x of items) { ... }"),
            );
        }
    }

    /// E405 for functions that call each other: each cycle of the call graph (a strongly
    /// connected group of two or more functions) needs one parameter position that gets smaller
    /// at every call between its members (a warning; an error when no path can return).
    pub(crate) fn check_groups(&mut self, p: &Program, modules: &[String]) {
        let graph: BTreeMap<String, Vec<(String, Span)>> = self
            .facts
            .calls
            .iter()
            .map(|(k, v)| (k.clone(), v.iter().filter(|(c, _)| self.fns.contains_key(c)).cloned().collect()))
            .collect();
        let defs: BTreeMap<String, (usize, &FnDef)> = p
            .modules
            .iter()
            .enumerate()
            .flat_map(|(m, module)| {
                module.items.iter().filter_map(move |it| match it {
                    Item::Fn(f) if !f.external => Some((format!("{}{QUAL}{}", modules[m], f.name), (m, f))),
                    _ => None,
                })
            })
            .collect();
        let mut done: BTreeSet<String> = BTreeSet::new();
        for name in graph.keys() {
            if done.contains(name) || !defs.contains_key(name) {
                continue;
            }
            // the functions on a cycle through `name`
            let group: Vec<String> = graph
                .keys()
                .filter(|g| {
                    defs.contains_key(*g)
                        && (g.as_str() == name
                            || (shortest_path(&graph, name, g).is_some() && shortest_path(&graph, g, name).is_some()))
                })
                .cloned()
                .collect();
            done.extend(group.iter().cloned());
            if group.len() < 2 {
                continue;
            }
            let members: Vec<(String, &FnDef)> = group.iter().map(|g| (g.clone(), defs[g].1)).collect();
            for (k, d) in crate::decreases::check_group(&members) {
                self.cur = defs[&group[k]].0;
                self.err(d);
            }
        }
    }

    pub(crate) fn check_fn(&mut self, f: &mut FnDef) {
        self.facts.calls.entry(f.name.clone()).or_default();
        if f.external {
            self.check_external(f);
            return;
        }
        self.push();
        self.shared = crate::cells::shared_names(&f.body);
        self.changed_in_fn = index::order_changed(&f.body);
        self.changed_in_fn.extend(statements::method_changed(&f.body));
        for p in &f.params {
            self.validate_ty(&p.ty, p.span, true);
            self.declare(&p.name, p.ty.clone(), VarKind::Param, p.span);
        }
        let ret = f.ret.clone();
        self.validate_ret(&ret, f.span);
        if contains_cap(&ret) {
            self.err(cap_leak(f.span, "returned"));
        }
        // a class constructor builds the record of its fields
        let is_ctor = self.current_fn.strip_suffix(".new").is_some_and(|c| self.classes.contains(c));
        let ret = if is_ctor { self.resolve(&ret) } else { ret };
        // checked again while a local declared as an `int` turns out to be a `number`
        let original = f.body.clone();
        let mut widened: Vec<(Span, Ty)> = Vec::new();
        let mut exits;
        let mut round = 0;
        loop {
            let snap = self.snapshot();
            let before = self.widen_requests.len();
            self.ret_stack.push(Some(ret.clone()));
            exits = self.check_block(&mut f.body);
            self.ret_stack.pop();
            let new: Vec<(Span, Ty)> = self.widen_requests.drain(before..).collect();
            round += 1;
            if new.is_empty() || round > 8 {
                break;
            }
            for (at, t) in new {
                widened.retain(|(s, _)| *s != at);
                widened.push((at, t));
            }
            self.restore(snap);
            f.body = original.clone();
            annotate_lets(&mut f.body, &widened);
        }
        self.pop();
        if !exits && f.ret.is_void() {
            // running off the end of a `void` function returns undefined
            let end = Span::new(f.span.end.saturating_sub(1), f.span.end);
            f.body.push(void_return(end));
        } else if !exits && f.ret != Ty::Unknown {
            let end = Span::new(f.span.end.saturating_sub(1), f.span.end);
            self.err(missing_return(end, &format!("`{}`", f.name)));
        }
        // E405: every call of `f` to itself must make a measure smaller
        for d in crate::decreases::check(f, &self.current_fn.clone()) {
            self.err(d);
        }
    }

    /// `declare function name(ffi: Ffi, a: int, …): T;` — a C function: the `Ffi` capability
    /// first (calling C is a side effect), then values C understands (`int` = int64_t, `float`
    /// = double, `boolean` = bool, `string` = const char* UTF-8, a typed array = a pointer to
    /// its elements, which C only reads), and such a result (not a typed array).
    pub(crate) fn check_external(&mut self, f: &FnDef) {
        let c_value = |t: &Ty| matches!(t, Ty::Int | Ty::Float | Ty::Bool | Ty::Str);
        let first_ffi = matches!(f.params.first().map(|p| &p.ty), Some(Ty::Cap(Cap::Ffi)));
        // the other capabilities are what the C function does (its declared effects; not passed to C)
        let declared = |t: &Ty| matches!(t, Ty::Cap(c) if !matches!(c, Cap::Ffi));
        let rest_ok =
            f.params.iter().skip(1).all(|p| c_value(&p.ty) || declared(&p.ty) || matches!(p.ty, Ty::Typed(_)));
        let ok = first_ffi && rest_ok && c_value(&f.ret) && f.tparams.is_empty();
        if !ok {
            self.err(
                Diagnostic::new(
                    "MARMOT-E303",
                    f.span,
                    format!("the C function declaration `{}` has the wrong shape", f.name),
                )
                .ts("declare function only states the type of a function defined elsewhere.")
                .hint("The first parameter is the capability `ffi: Ffi` (calling C is a side effect). Then the capabilities the C function uses, which declare its effects (fs: Fs if it touches files, net: Net …; they are not passed to C). The other parameters and the result are int (int64_t), float (double), boolean (bool) or string (const char*); a parameter can also be a typed array (a const pointer to its elements, e.g. Float64Array = const double*). No generics.")
                .fix(format!("declare function {}(ffi: Ffi, x: float): float;", f.name)),
            );
        }
    }
}

impl Checker {
    /// E305 for the signatures that use what an official package gives: the `Db` capability,
    /// the HTTP types and the entry point `handle`.
    fn gate_signatures(&mut self, p: &Program) {
        for (m, module) in p.modules.iter().enumerate() {
            self.cur = m;
            for it in &module.items {
                let Item::Fn(f) = it else { continue };
                for param in &f.params {
                    match &param.ty {
                        Ty::Cap(Cap::Db) => self.use_feature("db", "Db", param.span),
                        Ty::Named(n) => {
                            if let Some(feature) = crate::official::feature_of_type(n) {
                                self.use_feature(feature, n, param.span);
                            }
                        }
                        _ => {}
                    }
                }
                if let Ty::Named(n) = &f.ret {
                    if let Some(feature) = crate::official::feature_of_type(n) {
                        self.use_feature(feature, n, f.span);
                    }
                }
            }
        }
    }
}

/// Worker handlers (`onmessage` of a module some `new Worker` starts) that nothing else calls or
/// holds as a value: only a worker runs them, with an event made for that one call.
fn worker_only_handlers<'a>(fns: impl Iterator<Item = &'a FnDef>) -> BTreeSet<String> {
    let mut started: BTreeMap<String, usize> = BTreeMap::new();
    let mut named: BTreeMap<String, usize> = BTreeMap::new();
    let mut called: BTreeSet<String> = BTreeSet::new();
    for f in fns {
        crate::syntax::walk_exprs(&mut f.body.clone(), &mut |e| match &e.kind {
            ExprKind::StdCall { name, args, .. } if name == "#worker.new" => {
                if let Some(ExprKind::Var(q)) = args.first().map(|a| &a.kind) {
                    *started.entry(q.clone()).or_default() += 1;
                }
            }
            ExprKind::Var(q) => *named.entry(q.clone()).or_default() += 1,
            ExprKind::Call { name, .. } => {
                called.insert(name.clone());
            }
            _ => {}
        });
    }
    started.into_iter().filter(|(q, n)| named.get(q) == Some(n) && !called.contains(q)).map(|(q, _)| q).collect()
}
