//! A program is the entry file plus every file it imports (transitively).
//!
//! Loading reports import errors (cycles E117, missing files or names E118). Linking then gives
//! every user type and function a program-wide name `<module id>#<name>` (see `ir::QUAL`), so the
//! checker and backends see one namespace: same-named types in two files stay distinct, and the
//! call graph (recursion, E401) crosses file boundaries.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::diag::{Diagnostic, Span};
use crate::ir::*;
use crate::syntax;

#[derive(Clone)]
pub struct SourceFile {
    /// Path relative to the program root (common folder of all files), `/`-separated.
    pub id: String,
    /// Path as shown in diagnostics.
    pub path: String,
    pub src: String,
}

#[derive(Clone)]
pub struct Program {
    pub files: Vec<SourceFile>,
    pub modules: Vec<Module>,
    /// Diagnostics per module (same index as `files`).
    pub diags: Vec<Vec<Diagnostic>>,
    /// Module indexes, each after the modules it imports.
    pub order: Vec<usize>,
    pub entry: usize,
    /// Per module: imported local name → (module index, kind).
    pub imports: Vec<BTreeMap<String, (usize, NameKind)>>,
    /// The official features the program's packages provide (`db`, `http-server`, `tensor`;
    /// see [`Extensions`]). The checker refuses what needs a feature that is not here (E305).
    pub features: BTreeSet<String>,
    /// Of those, the features the checked code really uses (their native code is linked).
    pub used_features: BTreeSet<String>,
}

/// What the packages of a program give the compiler (`marmot.json` of each package: `provides`,
/// `prelude`). Without packages: nothing, and the standard library is the core's.
#[derive(Clone, Default, Debug)]
pub struct Extensions {
    /// Features: `db` (the `Db` capability and `table`), `http-server` (`handle`, `http.json`
    /// ...), `tensor` (`tensor.*`, `Tensor<[R, C]>`, `simd.matmulFast`).
    pub features: BTreeSet<String>,
    /// The source of the `tensor` module (a marmot file the `tensor` package provides).
    pub tensor_prelude: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameKind {
    Type,
    Fn,
    Const,
}

impl Program {
    pub fn qualify(&self, module: usize, name: &str) -> String {
        format!("{}{QUAL}{name}", self.files[module].id)
    }
    /// Diagnostics that stop `check` and `build` (warnings do not).
    pub fn error_count(&self) -> usize {
        self.diags.iter().flatten().filter(|d| !d.warning).count()
    }
    pub fn warning_count(&self) -> usize {
        self.diags.iter().flatten().filter(|d| d.warning).count()
    }
    /// `--strict`: every warning becomes an error.
    pub fn make_strict(&mut self) {
        for d in self.diags.iter_mut().flatten() {
            d.warning = false;
        }
    }
}

/// The function a worker module exports to handle its messages.
pub const ONMESSAGE: &str = "onmessage";

/// Lexically normalized `/` path (`a/./b/../c` → `a/c`).
pub fn normalize(p: &str) -> String {
    let p = p.replace('\\', "/");
    let absolute = p.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for c in p.split('/') {
        match c {
            "" | "." => {}
            ".." => {
                if parts.last().is_some_and(|l| *l != "..") {
                    parts.pop();
                } else if !absolute {
                    parts.push("..");
                }
            }
            c => parts.push(c),
        }
    }
    let joined = parts.join("/");
    if absolute {
        format!("/{joined}")
    } else {
        joined
    }
}

fn dir_of(p: &str) -> &str {
    match p.rfind('/') {
        Some(i) => &p[..i],
        None => "",
    }
}

/// Files of a package (`import … from "name/file.marmot.ts"`) are read as `marmot:name/file.marmot.ts`;
/// the reader maps that to the package's folder (from `marmot.json` and `marmot.lock`).
pub const PACKAGE_PREFIX: &str = "marmot:";

/// The package of a `marmot:name/…` path: `marmot:name/`.
fn package_root(p: &str) -> Option<&str> {
    let rest = p.strip_prefix(PACKAGE_PREFIX)?;
    rest.find('/').map(|i| &p[..PACKAGE_PREFIX.len() + i + 1])
}

/// Where `from` (written in the file `path`) points: relative to `path`'s folder, or a package.
fn import_target(path: &str, from: &str) -> Result<String, String> {
    if from.starts_with("./") || from.starts_with("../") {
        let target = join(dir_of(path), from);
        match package_root(path) {
            Some(root) if !target.starts_with(root) => Err(format!("{from}: points outside the package")),
            _ => Ok(target),
        }
    } else {
        Ok(format!("{PACKAGE_PREFIX}{}", normalize(from)))
    }
}

fn join(dir: &str, rel: &str) -> String {
    if dir.is_empty() {
        normalize(rel)
    } else {
        normalize(&format!("{dir}/{rel}"))
    }
}

struct Loader<'r> {
    read: &'r dyn Fn(&str) -> Result<String, String>,
    paths: Vec<String>,
    srcs: Vec<String>,
    modules: Vec<Module>,
    diags: Vec<Vec<Diagnostic>>,
    by_path: HashMap<String, usize>,
    stack: Vec<usize>,
    order: Vec<usize>,
    /// (module, import index) → target module
    targets: HashMap<(usize, usize), usize>,
}

impl Loader<'_> {
    fn visit(&mut self, path: &str) -> Result<usize, String> {
        if let Some(&i) = self.by_path.get(path) {
            return Ok(i);
        }
        let src = (self.read)(path)?;
        let lowered = syntax::parse_and_lower(path, &src);
        let idx = self.modules.len();
        self.paths.push(path.to_string());
        self.srcs.push(src);
        self.modules.push(lowered.module);
        self.diags.push(lowered.diags);
        self.by_path.insert(path.to_string(), idx);
        self.stack.push(idx);
        let imports: Vec<(usize, String, Span, bool)> =
            self.modules[idx].imports.iter().enumerate().map(|(k, i)| (k, i.from.clone(), i.span, i.worker)).collect();
        for (k, from, span, worker) in imports {
            let target = match import_target(path, &from) {
                Ok(t) => t,
                Err(e) => {
                    self.diags[idx].push(Diagnostic::new("MARMOT-E118", span, format!("cannot import: {e}")));
                    continue;
                }
            };
            if let Some(&t) = self.by_path.get(&target) {
                // a worker module runs on its own thread: starting one is not an import cycle
                // (a worker that starts its own module is recursion, E401)
                if let Some(pos) = self.stack.iter().position(|&s| s == t).filter(|_| !worker) {
                    let mut cycle: Vec<String> = self.stack[pos..].iter().map(|&m| self.paths[m].clone()).collect();
                    cycle.push(target.clone());
                    self.diags[idx].push(
                        Diagnostic::new("MARMOT-E117", span, format!("circular import: {}", cycle.join(" -> ")))
                            .ts("Files may import each other.")
                            .hint("Imports flow in one direction. Move the shared types and functions to a new file that both sides import.")
                            .fix("// put the shared part in shared.marmot.ts and import { ... } from \"./shared.marmot.ts\"; on both sides"),
                    );
                    continue;
                }
                self.targets.insert((idx, k), t);
                continue;
            }
            match self.visit(&target) {
                Ok(t) => {
                    self.targets.insert((idx, k), t);
                }
                Err(e) => self.diags[idx].push(
                    Diagnostic::new("MARMOT-E118", span, format!("cannot read the imported file: {target} ({e})"))
                        .hint("Paths are relative to the folder of this file."),
                ),
            }
        }
        self.stack.pop();
        self.order.push(idx);
        Ok(idx)
    }
}

/// Loads `entry` and its imports through `read`, then links names. `Err` if `entry` itself
/// cannot be read.
pub fn load(entry: &str, read: &dyn Fn(&str) -> Result<String, String>) -> Result<Program, String> {
    load_with(entry, read, &Extensions::default())
}

/// [`load`] with what the program's packages provide.
pub fn load_with(
    entry: &str,
    read: &dyn Fn(&str) -> Result<String, String>,
    ext: &Extensions,
) -> Result<Program, String> {
    let mut l = Loader {
        read,
        paths: Vec::new(),
        srcs: Vec::new(),
        modules: Vec::new(),
        diags: Vec::new(),
        by_path: HashMap::new(),
        stack: Vec::new(),
        order: Vec::new(),
        targets: HashMap::new(),
    };
    let entry_path = normalize(entry);
    l.visit(&entry_path)?;
    // program root: the deepest folder containing every file
    let dirs: Vec<Vec<&str>> =
        l.paths.iter().map(|p| dir_of(p).split('/').filter(|c| !c.is_empty()).collect()).collect();
    let mut root: Vec<&str> = dirs[0].clone();
    for d in &dirs[1..] {
        let n = root.iter().zip(d.iter()).take_while(|(a, b)| a == b).count();
        root.truncate(n);
    }
    let prefix = root.join("/");
    let files: Vec<SourceFile> = l
        .paths
        .iter()
        .zip(l.srcs)
        .map(|(p, src)| {
            let rel = p.trim_start_matches('/');
            let id = if prefix.is_empty() {
                rel.to_string()
            } else {
                rel.strip_prefix(&format!("{}/", prefix.trim_start_matches('/'))).unwrap_or(rel).to_string()
            };
            SourceFile { id, path: p.clone(), src }
        })
        .collect();
    let mut prog = Program {
        files,
        modules: l.modules,
        diags: l.diags,
        order: l.order,
        entry: 0,
        imports: Vec::new(),
        features: ext.features.clone(),
        used_features: BTreeSet::new(),
    };
    // the built-in `tensor` namespace (it throws, so before the test for `Error`)
    if let Some(src) = ext.tensor_prelude.as_deref().filter(|_| crate::tensor::needed(&prog)) {
        prog.files.push(SourceFile {
            id: crate::tensor::STD_ID.into(),
            path: format!("<{}>", crate::tensor::STD_ID),
            src: String::new(),
        });
        prog.modules.push(crate::tensor::std_module(src));
        prog.diags.push(Vec::new());
        prog.order.insert(0, prog.modules.len() - 1);
    }
    // the built-in `Error`, declared first
    if crate::errors::needed(&prog) {
        prog.files.push(SourceFile {
            id: crate::errors::STD_ID.into(),
            path: format!("<{}>", crate::errors::STD_ID),
            src: String::new(),
        });
        prog.modules.push(crate::errors::std_module());
        prog.diags.push(Vec::new());
        prog.order.insert(0, prog.modules.len() - 1);
    }
    link(&mut prog, &l.targets);
    crate::errors::prepare(&mut prog);
    Ok(prog)
}

fn item_names(m: &Module) -> BTreeMap<String, (NameKind, bool)> {
    let mut out = BTreeMap::new();
    for it in &m.items {
        let (n, k, e) = match it {
            Item::Type(t) => (&t.name, NameKind::Type, t.exported),
            Item::Fn(f) => (&f.name, NameKind::Fn, f.exported),
            Item::Const(c) => (&c.name, NameKind::Const, c.exported),
        };
        out.entry(n.clone()).or_insert((k, e));
    }
    out
}

fn link(p: &mut Program, targets: &HashMap<(usize, usize), usize>) {
    let own: Vec<BTreeMap<String, (NameKind, bool)>> = p.modules.iter().map(item_names).collect();
    for m in 0..p.modules.len() {
        let mut imported: BTreeMap<String, (usize, NameKind)> = BTreeMap::new();
        let imports = p.modules[m].imports.clone();
        for (k, imp) in imports.iter().enumerate() {
            let Some(&t) = targets.get(&(m, k)) else { continue };
            if imp.worker && !matches!(own[t].get(ONMESSAGE), Some((NameKind::Fn, true))) {
                p.diags[m].push(
                    Diagnostic::new("MARMOT-E118", imp.span, format!("the worker module {} does not export function onmessage", imp.from))
                        .ts("A worker module sets onmessage to handle the messages it gets.")
                        .fix("export function onmessage(e: MessageEvent<int>, self: DedicatedWorkerGlobalScope<int>): void { self.postMessage(e.data * 2); }"),
                );
            }
            for (name, span) in &imp.names {
                let d = match own[t].get(name) {
                    None => Some(
                        Diagnostic::new("MARMOT-E118", *span, format!("`{name}` is not declared in {}", imp.from))
                            .hint(
                                "Only the exported top-level types, functions and consts of that file can be imported.",
                            ),
                    ),
                    Some((_, false)) => Some(
                        Diagnostic::new("MARMOT-E118", *span, format!("`{name}` is not exported from {}", imp.from))
                            .ts("Same as TS: only exported names can be imported.")
                            .fix(format!("Put export in front of the declaration of {name}.")),
                    ),
                    Some((kind, true)) => {
                        if own[m].contains_key(name) || imported.contains_key(name) {
                            Some(
                                Diagnostic::new(
                                    "MARMOT-E214",
                                    *span,
                                    format!("`{name}` is already declared in this file"),
                                )
                                .fix("Rename one of them."),
                            )
                        } else {
                            imported.insert(name.clone(), (t, *kind));
                            None
                        }
                    }
                };
                if let Some(d) = d {
                    p.diags[m].push(d);
                }
            }
        }
        p.imports.push(imported);
    }
    for (m, own_names) in own.iter().enumerate() {
        let mut map: HashMap<String, String> = HashMap::new();
        let mut fns: HashMap<String, String> = HashMap::new();
        for (n, (k, _)) in own_names {
            let q = p.qualify(m, n);
            match k {
                NameKind::Type => {
                    map.insert(n.clone(), q);
                }
                NameKind::Fn => {
                    fns.insert(n.clone(), q);
                }
                NameKind::Const => {}
            }
        }
        for (n, (t, k)) in &p.imports[m] {
            let q = p.qualify(*t, n);
            match k {
                NameKind::Type => {
                    map.insert(n.clone(), q);
                }
                NameKind::Fn => {
                    fns.insert(n.clone(), q);
                }
                NameKind::Const => {}
            }
        }
        // built-in names, unless the file declares or imports its own
        if let Some(sm) = p.files.iter().position(|f| f.id == crate::errors::STD_ID) {
            if sm != m {
                let e = crate::errors::ERROR;
                map.entry(e.to_string()).or_insert_with(|| p.qualify(sm, e));
                let new = member_name(e, "new");
                fns.entry(new.clone()).or_insert_with(|| p.qualify(sm, &new));
            }
        }
        if let Some(tm) = p.files.iter().position(|f| f.id == crate::tensor::STD_ID) {
            if tm != m {
                map.entry(crate::tensor::TENSOR.to_string()).or_insert_with(|| p.qualify(tm, crate::tensor::TENSOR));
            }
        }
        // `new Worker(new URL("./w.marmot.ts", …))`: that module's `onmessage`
        let workers: HashMap<String, String> = p.modules[m]
            .imports
            .iter()
            .enumerate()
            .filter(|(_, i)| i.worker)
            .filter_map(|(k, i)| targets.get(&(m, k)).map(|t| (i.from.clone(), p.qualify(*t, ONMESSAGE))))
            .collect();
        let mut rw = Rewriter { types: &map, fns: &fns, workers: &workers, locals: BTreeSet::new() };
        rw.module(&mut p.modules[m]);
    }
}

/// Rewrites user type names and user function calls to program-wide names.
struct Rewriter<'a> {
    types: &'a HashMap<String, String>,
    fns: &'a HashMap<String, String>,
    /// Worker module paths (as written) → their `onmessage`.
    workers: &'a HashMap<String, String>,
    /// Names bound anywhere in the function being rewritten: they hide functions of the same
    /// name (a local function value `f` is called as `f(x)` too).
    locals: BTreeSet<String>,
}

impl Rewriter<'_> {
    fn ty(&self, t: &mut Ty) {
        match t {
            Ty::Named(n) => {
                if let Some(q) = self.types.get(n.as_str()) {
                    *n = q.clone();
                }
            }
            Ty::App(n, args) => {
                if let Some(q) = self.types.get(n.as_str()) {
                    *n = q.clone();
                }
                args.iter_mut().for_each(|a| self.ty(a));
            }
            Ty::Array(x) | Ty::Option(x) | Ty::Null(x) | Ty::Table(x) | Ty::WorkerScope(x) => self.ty(x),
            Ty::Map(a, b) | Ty::Result(a, b) | Ty::Worker(a, b) | Ty::Coll(_, a, b) => {
                self.ty(a);
                self.ty(b);
            }
            Ty::Record(fs) => fs.iter_mut().for_each(|(_, t)| self.ty(t)),
            Ty::Union(ts) => ts.iter_mut().for_each(|t| self.ty(t)),
            Ty::Fn(ps, r) => {
                ps.iter_mut().for_each(|t| self.ty(t));
                self.ty(r);
            }
            _ => {}
        }
    }

    fn module(&mut self, m: &mut Module) {
        for it in &mut m.items {
            match it {
                Item::Type(t) => {
                    self.ty(&mut t.ty);
                    for (i, _) in t.class.iter_mut().flat_map(|c| c.implements.iter_mut().chain(c.parent.iter_mut())) {
                        self.ty(i);
                    }
                    for (i, _) in t.extends.iter_mut() {
                        self.ty(i);
                    }
                }
                Item::Fn(f) => {
                    f.params.iter_mut().for_each(|p| self.ty(&mut p.ty));
                    self.ty(&mut f.ret);
                    self.locals = f.params.iter().map(|p| p.name.clone()).collect();
                    crate::closures::bound_names(&f.body, &mut self.locals);
                    self.block(&mut f.body);
                    self.locals.clear();
                }
                Item::Const(c) => {
                    if let Some(t) = &mut c.ty {
                        self.ty(t);
                    }
                    self.expr(&mut c.value);
                }
            }
        }
    }

    fn block(&mut self, b: &mut Block) {
        for s in b {
            match &mut s.kind {
                StmtKind::Let { ty, value, .. } => {
                    if let Some(t) = ty {
                        self.ty(t);
                    }
                    self.expr(value);
                }
                StmtKind::Assign { value, .. }
                | StmtKind::Return(value)
                | StmtKind::Expr(value)
                | StmtKind::Throw(value) => self.expr(value),
                StmtKind::Try { body, catch, finally } => {
                    self.block(body);
                    if let Some(c) = catch {
                        self.block(&mut c.body);
                    }
                    if let Some(f) = finally {
                        self.block(f);
                    }
                }
                StmtKind::If { cond, then, els } => {
                    self.expr(cond);
                    self.block(then);
                    if let Some(e) = els {
                        self.block(e);
                    }
                }
                StmtKind::Switch { on, cases, default } => {
                    self.expr(on);
                    // `case Dir.Up:` names the enum type program-wide
                    for c in cases.iter_mut() {
                        for (l, _) in c.labels.iter_mut() {
                            let named = l.strip_prefix(crate::syntax::ENUM_LABEL).and_then(|x| x.split_once('.'));
                            if let Some(q) = named.and_then(|(ty, _)| self.types.get(ty)) {
                                let m = named.map(|(_, m)| m).unwrap_or_default();
                                *l = format!("{}{q}.{m}", crate::syntax::ENUM_LABEL);
                            }
                        }
                    }
                    cases.iter_mut().for_each(|c| self.block(&mut c.body));
                    if let Some(d) = default {
                        self.block(d);
                    }
                }
                StmtKind::ForOf { iter, body, .. } => {
                    self.expr(iter);
                    self.block(body);
                }
                StmtKind::ForRange { start, end, body, .. } => {
                    self.expr(start);
                    self.expr(end);
                    self.block(body);
                }
                StmtKind::While { cond, body, .. } => {
                    self.expr(cond);
                    self.block(body);
                }
                StmtKind::Break | StmtKind::Continue => {}
            }
        }
    }

    fn expr(&mut self, e: &mut Expr) {
        match &mut e.kind {
            ExprKind::Call { name, args, targs } => {
                if self.locals.contains(name.as_str()) {
                    // a local function value: `f(x)`
                } else if let Some(q) = self.fns.get(name.as_str()) {
                    *name = q.clone();
                } else if let Some((class, member)) = name.split_once('.') {
                    // `new P(…)` → `P.new`: P is a type name (own or imported)
                    if let Some(q) = self.types.get(class) {
                        *name = member_name(q, member);
                    }
                }
                targs.iter_mut().for_each(|t| self.ty(t));
                args.iter_mut().for_each(|a| self.expr(a));
            }
            ExprKind::Method { recv, args, targs, .. } => {
                self.expr(recv);
                targs.iter_mut().for_each(|t| self.ty(t));
                args.iter_mut().for_each(|a| self.expr(a));
            }
            ExprKind::StdCall { name, args, targs } => {
                if name == "#worker.new" {
                    if let Some(first) = args.first_mut() {
                        if let ExprKind::Str(from) = &first.kind {
                            if let Some(q) = self.workers.get(from) {
                                first.kind = ExprKind::Var(q.clone());
                            }
                        }
                    }
                }
                targs.iter_mut().for_each(|t| self.ty(t));
                args.iter_mut().for_each(|a| self.expr(a));
            }
            ExprKind::Template { exprs, .. } => exprs.iter_mut().for_each(|x| self.expr(x)),
            // `Dir.Up`: a member of the enum type `Dir`
            ExprKind::Field(x, m) if matches!(&x.kind, ExprKind::Var(n) if self.types.contains_key(n.as_str())) => {
                let ExprKind::Var(n) = &x.kind else { return };
                let q = self.types[n.as_str()].clone();
                let arg = Expr::new(ExprKind::Str(m.clone()), x.span);
                e.kind = ExprKind::StdCall { name: "#enum".into(), args: vec![arg], targs: vec![Ty::Named(q)] };
            }
            // `Level[x]`: the name of a numeric enum's member (TS reverse mapping)
            ExprKind::Index(x, i) if matches!(&x.kind, ExprKind::Var(n) if self.types.contains_key(n.as_str())) => {
                let ExprKind::Var(n) = &x.kind else { return };
                let q = self.types[n.as_str()].clone();
                let mut i = (**i).clone();
                self.expr(&mut i);
                e.kind = ExprKind::StdCall { name: "#enum.at".into(), args: vec![i], targs: vec![Ty::Named(q)] };
            }
            ExprKind::Field(x, _) | ExprKind::Unary(_, x) => self.expr(x),
            ExprKind::Index(a, b) | ExprKind::Binary(_, a, b) => {
                self.expr(a);
                self.expr(b);
            }
            ExprKind::Cond(a, b, c) => {
                self.expr(a);
                self.expr(b);
                self.expr(c);
            }
            ExprKind::Record(fs) => {
                for f in fs {
                    match f {
                        RecField::Field(_, v) | RecField::Spread(v) => self.expr(v),
                    }
                }
            }
            ExprKind::Array(xs) => {
                for x in xs {
                    match x {
                        ArrElem::Item(v) | ArrElem::Spread(v) => self.expr(v),
                    }
                }
            }
            ExprKind::Lambda { params, ret, body } => {
                for p in params {
                    if let Some(t) = &mut p.ty {
                        self.ty(t);
                    }
                }
                if let Some(t) = ret {
                    self.ty(t);
                }
                match body {
                    LambdaBody::Expr(x) => self.expr(x),
                    LambdaBody::Block(b) => self.block(b),
                }
            }
            ExprKind::Apply { callee, args } => {
                self.expr(callee);
                args.iter_mut().for_each(|a| self.expr(a));
            }
            ExprKind::FnValue { lambda, .. } => self.expr(lambda),
            ExprKind::Closure { captures, targs, .. } => {
                targs.iter_mut().for_each(|t| self.ty(t));
                captures.iter_mut().for_each(|a| self.expr(a));
            }
            // a function used as a value
            ExprKind::Var(n) => {
                if !self.locals.contains(n.as_str()) {
                    if let Some(q) = self.fns.get(n.as_str()) {
                        *n = q.clone();
                    }
                }
            }
            ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Str(_) | ExprKind::Bool(_) | ExprKind::Regex { .. } => {}
        }
    }
}

impl Extensions {
    /// Every official feature on, without any package's files: for tests of the checker's own
    /// hooks (entry shapes, effects, capability rules) that do not build programs.
    pub fn all_official() -> Self {
        Extensions {
            features: crate::official::PACKAGES.iter().map(|p| p.0.to_string()).collect(),
            tensor_prelude: None,
        }
    }
}
