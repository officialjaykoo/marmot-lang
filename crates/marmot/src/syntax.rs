//! Parsing (oxc) and lowering of the TS subset into Marmot IR.
//! Everything outside the subset is reported here (MARMOT-E1xx) with "in TS / in marmot / fix".

use oxc_allocator::Allocator;
use oxc_ast::ast::{self as a, Statement};
use oxc_parser::Parser;
use oxc_span::{GetSpan, SourceType};
use oxc_syntax::operator::{AssignmentOperator, BinaryOperator, LogicalOperator, UnaryOperator, UpdateOperator};
use std::collections::{BTreeMap, BTreeSet};

use crate::diag::{Diagnostic, Edit, Span};
use crate::ir::*;

mod classes;
mod expressions;
mod functions;
mod statements;
mod toplevel;
mod types;
mod workers;

/// Names that are TS/JS globals. They cannot be used or declared; each has its own advice.
pub const FORBIDDEN_GLOBALS: &[&str] = &[
    "Array",
    "BigInt",
    "Boolean",
    "Bun",
    "Date",
    "Error",
    "Infinity",
    "JSON",
    "Math",
    "NaN",
    "Number",
    "Object",
    "Promise",
    "Proxy",
    "Reflect",
    "RegExp",
    "String",
    "Symbol",
    "clearTimeout",
    "console",
    "fetch",
    "globalThis",
    "isFinite",
    "isNaN",
    "parseFloat",
    "parseInt",
    "process",
    "require",
    "setInterval",
    "setTimeout",
    "window",
];

pub fn global_diag(name: &str, span: Span) -> Diagnostic {
    match name {
        "console" | "process" | "fetch" | "Bun" | "require" | "globalThis" | "window" | "setTimeout"
        | "setInterval" | "clearTimeout" | "Date" => Diagnostic::new(
            "MARMOT-E300",
            span,
            format!("no global I/O: `{name}` does not exist"),
        )
        .ts("Globals such as console, process, fetch and Date talk to the outside world.")
        .hint("Side effects go only through capability parameters the function receives (fs: Fs, db: Db, net: Net, clock: Clock, rand: Rand, log: Log, env: Env for process.env, proc: Proc to run programs, io: Io for standard input and output). Output is the stdout of the Exit that main returns; logs are log.info(\"...\"), log.warn and log.error (stderr).")
        .fix("function main(cli: Cli, fs: Fs): Exit { ... return { code: 0, stdout: \"...\\n\", stderr: \"\" }; }"),
        "parseInt" | "parseFloat" | "Number" | "isNaN" | "isFinite" | "NaN" | "Infinity" => {
            Diagnostic::new("MARMOT-E108", span, format!("the TS global `{name}` does not exist"))
                .ts("parseInt returns NaN when it fails.")
                .hint("toInt(s) returns Option<int>. int to float is toFloat(n), float to int is floatToInt(x).")
                .fix("const n = toInt(text);  if (n.kind === \"none\") { ... }")
        }
        "JSON" => Diagnostic::new("MARMOT-E108", span, "the TS global `JSON` does not exist")
            .ts("JSON.parse throws when it fails.")
            .hint("json.fromStr(text) returns Result<Json, string>; json.toString(v) turns a Json into text; json.encode(value) turns a record into Json.")
            .fix("const parsed = json.fromStr(text);  if (parsed.kind === \"err\") { ... }"),
        "Math" => Diagnostic::new("MARMOT-E108", span, "`Math` is a namespace, not a value")
            .ts("Math can be stored in a variable or passed around.")
            .hint("Call it directly, like Math.max(a, b) or Math.PI. Random numbers come only from the rand: Rand capability.")
            .fix("const bigger = Math.max(a, b);"),
        "String" | "Boolean" | "Symbol" | "BigInt" | "Object" | "Array" | "RegExp" => {
            Diagnostic::new("MARMOT-E108", span, format!("the TS global `{name}` does not exist"))
                .ts("Global helpers such as String(x), Object.keys(o) and Array.from(...).")
                .hint("To make text use a template `${x}`; map keys are map.keys(m); a list of integers is range(a, b).")
                .fix("const text = `${count}`;")
        }
        "Promise" => Diagnostic::new("MARMOT-E109", span, "marmot is TS syntax but has no Promise")
            .ts("Asynchronous work uses Promise and async/await.")
            .hint("I/O is written synchronously: capability methods return their value directly.")
            .fix("const text = fs.readToString(path);"),
        _ => Diagnostic::new("MARMOT-E103", span, format!("`{name}` does not exist in marmot"))
            .ts("Objects such as Error, Proxy and Reflect.")
            .hint("Return errors as err(...) of a Result<T, E>.")
            .fix("return err(\"NOT_FOUND\");"),
    }
}

/// `Array.from(x)`, `Array.of(a, b)`, `Object.keys(o)`: a call on a TS global with a fix that
/// fits that member (the general advice of [`global_diag`] says nothing about it). `None` for
/// anything else, which gets the general advice.
pub fn member_global_diag(obj: &str, prop: &str, args: &[Expr], span: Span) -> Option<Diagnostic> {
    let ts = |p: &str| format!("{obj}.{p} is a TS global helper.");
    let d = |msg: String| Diagnostic::new("MARMOT-E108", span, msg);
    let plain = |a: &Expr| !matches!(a.kind, ExprKind::Lambda { .. });
    Some(match (obj, prop, args) {
        ("Array", "from", [x]) if plain(x) => d("`Array.from(x)` does not exist".into())
            .ts(ts("from"))
            .hint("`[...x]` copies an array and splits a string into its characters (code points, as in TS). `str.chars(s)` is the same list of characters, and `str.charCount(s)` is `Array.from(s).length`.")
            .fix("[...x]")
            .edit(Edit::new(span).t("[...").s(x.span).t("]")),
        ("Array", "from", [x, f]) if plain(x) && matches!(f.kind, ExprKind::Lambda { .. }) => {
            d("`Array.from(x, f)` does not exist".into())
                .ts(ts("from"))
                .hint("Spread first, then map: `[...x].map(f)`. A list of numbers is `range(a, b)`; `Array.from({ length: n }, f)` is `range(0, n).map(f)`.")
                .fix("[...x].map(f)")
                .edit(Edit::new(span).t("[...").s(x.span).t("].map(").s(f.span).t(")"))
        }
        ("Array", "from", _) => d("`Array.from(...)` does not exist".into())
            .ts(ts("from"))
            .hint("`[...x]` copies an array or splits a string into characters; `[...x].map(f)` maps; `range(0, n).map(f)` replaces `Array.from({ length: n }, f)`.")
            .fix("range(0, n).map((i) => i * 2)"),
        ("Array", "of", _) => d("`Array.of(...)` does not exist".into())
            .ts(ts("of"))
            .hint("Write the array literal.")
            .fix("[a, b, c]"),
        ("Array", "isArray", _) => d("`Array.isArray(x)` does not exist".into())
            .ts(ts("isArray"))
            .hint("Every value has a type the checker knows, so there is nothing to test at run time.")
            .fix("remove the test"),
        ("Object", "keys" | "values", [x]) => d(format!("`Object.{prop}(...)` does not exist"))
            .ts(ts(prop))
            .hint("A Map has `map.keys(m)` and `map.values(m)`; a record has fixed fields you write out.")
            .fix(format!("map.{prop}(m)"))
            .edit(Edit::new(span).t(format!("map.{prop}(")).s(x.span).t(")")),
        ("Object", "entries", _) => d("`Object.entries(...)` does not exist".into())
            .ts(ts("entries"))
            .hint("Loop over a Map directly: each step gives `[key, value]`.")
            .fix("for (const [k, v] of m) { }"),
        _ => return None,
    })
}

pub struct Lowered {
    pub module: Module,
    pub diags: Vec<Diagnostic>,
}

pub fn parse_and_lower(file: &str, src: &str) -> Lowered {
    let alloc = Allocator::default();
    let ret = Parser::new(&alloc, src, SourceType::ts()).parse();
    let mut l = Lower {
        src,
        diags: Vec::new(),
        tparams: Vec::new(),
        this: This::Outside,
        param_props: false,
        chain_n: 0,
        defaults: Vec::new(),
        loop_prefix: Vec::new(),
        outer_fn: None,
        nested: Vec::new(),
        hoisted: Vec::new(),
        worker_imports: Vec::new(),
    };
    if ret.fatal_error || !ret.diagnostics.is_empty() {
        for d in ret.diagnostics.iter() {
            let span = d.labels.first().map(|lab| sp(lab.span())).unwrap_or_default();
            l.diags.push(
                Diagnostic::new("MARMOT-E199", span, format!("TS syntax error: {}", d.message))
                    .hint("The file must be valid TypeScript syntax."),
            );
        }
        return Lowered {
            module: Module { file: file.to_string(), imports: Vec::new(), items: Vec::new() },
            diags: l.diags,
        };
    }
    let mut items = Vec::new();
    let mut imports = Vec::new();
    for stmt in &ret.program.body {
        if let Statement::ImportDeclaration(d) = stmt {
            if let Some(i) = l.import(d) {
                imports.push(i);
            }
            continue;
        }
        l.top(stmt, &mut items);
    }
    imports.append(&mut l.worker_imports);
    Lowered { module: Module { file: file.to_string(), imports, items }, diags: l.diags }
}

/// What an assignment writes to.
enum Target {
    Var(String, Span),
    /// `root.field` (root's span)
    Field(String, Span, String),
    /// `root[index]`
    Index(String, Span, Expr),
}

fn sp(s: oxc_span::Span) -> Span {
    Span::new(s.start, s.end)
}

struct Lower<'s> {
    src: &'s str,
    diags: Vec<Diagnostic>,
    /// Type parameters in scope (of the generic function or alias being lowered).
    tparams: Vec<String>,
    /// What `this` means where we are.
    this: This,
    /// Constructor parameters may be properties (`constructor(readonly x: int)`).
    param_props: bool,
    /// Numbers the values `?.` names (`#q0`, `#q1` …).
    chain_n: usize,
    /// `const x = #x ?? v;` for each parameter with a default value (taken by the function).
    defaults: Vec<Stmt>,
    /// Statements that start a `for...of` body (the destructuring of its variable).
    loop_prefix: Vec<Stmt>,
    /// The top-level function being lowered (functions declared inside it are hoisted).
    outer_fn: Option<String>,
    /// Functions declared inside `outer_fn`: (local name, hoisted name `outer$local`).
    nested: Vec<(String, String)>,
    /// Hoisted functions, put after the item being lowered.
    hoisted: Vec<FnDef>,
    /// Modules started as workers (`new Worker(new URL(…))`), loaded like imports.
    worker_imports: Vec<Import>,
}

/// Starts a switch label that names an enum member (`case Dir.Up:` is `\u{2}Dir.Up`).
pub const ENUM_LABEL: char = '\u{2}';
/// Marks a `case` label that is a number (`case 1:`, `case -2.5:`): the checker runs such a
/// `switch` on a number as an `if` chain of `===`.
pub const NUM_LABEL: char = '\u{3}';

/// The operator of `x op= v`.
#[derive(Clone, Copy)]
enum CompOp {
    Bin(BinOp),
    /// `x **= v`, `x |= v` …: a standard call.
    Std(&'static str),
    /// `x ??= v`
    Nullish,
}

/// One step of a `?.` chain.
enum ChainOp {
    Field(String),
    Index(Expr),
    Method(String, Vec<Expr>, Vec<Ty>),
}

fn apply_chain_op(base: Expr, op: ChainOp, span: Span) -> Expr {
    let span = Span::new(base.span.start, span.end);
    let kind = match op {
        ChainOp::Field(f) => ExprKind::Field(Box::new(base), f),
        ChainOp::Index(i) => ExprKind::Index(Box::new(base), Box::new(i)),
        ChainOp::Method(name, args, targs) => ExprKind::Method { recv: Box::new(base), name, args, targs },
    };
    Expr::new(kind, span)
}

/// A `#nil.*` call: `null`, `undefined`, `??` and `?.` (the checker types them).
fn nil(span: Span, name: &str, args: Vec<Expr>) -> Expr {
    Expr::new(ExprKind::StdCall { name: name.into(), args, targs: Vec::new() }, span)
}

/// `x instanceof C` (the checker reads the class from the type argument).
pub const INSTANCEOF: &str = "#instanceof";
/// The constructor of an error class: `const #super = #super(…)` calls the parent's.
pub const SUPER: &str = "#super";
pub const SUPER_DEFAULT: &str = "#super.default";

/// Where a function was declared inside a function (`#fn.decl("name")`): replaced by its
/// closure, or removed when it was hoisted to module level.
const FN_DECL: &str = "#fn.decl";

fn place_nested(b: &mut Block, made: &BTreeMap<String, Stmt>) {
    let mut out = Vec::with_capacity(b.len());
    for mut s in std::mem::take(b) {
        if let StmtKind::Expr(Expr { kind: ExprKind::StdCall { name, args, .. }, .. }) = &s.kind {
            if name == FN_DECL {
                if let Some(Expr { kind: ExprKind::Str(local), .. }) = args.first() {
                    if let Some(def) = made.get(local) {
                        out.push(def.clone());
                    }
                }
                continue;
            }
        }
        match &mut s.kind {
            StmtKind::If { then, els, .. } => {
                place_nested(then, made);
                if let Some(e) = els {
                    place_nested(e, made);
                }
            }
            StmtKind::Switch { cases, default, .. } => {
                for c in cases.iter_mut() {
                    place_nested(&mut c.body, made);
                }
                if let Some(d) = default {
                    place_nested(d, made);
                }
            }
            StmtKind::ForOf { body, .. } | StmtKind::ForRange { body, .. } | StmtKind::While { body, .. } => {
                place_nested(body, made)
            }
            StmtKind::Try { body, catch, finally } => {
                place_nested(body, made);
                if let Some(c) = catch {
                    place_nested(&mut c.body, made);
                }
                if let Some(f) = finally {
                    place_nested(f, made);
                }
            }
            _ => {}
        }
        // inside arrow functions
        let mut one = vec![s];
        walk_exprs(&mut one, &mut |e| {
            if let ExprKind::Lambda { body: LambdaBody::Block(lb), .. } = &mut e.kind {
                place_nested(lb, made);
            }
        });
        out.extend(one);
    }
    *b = out;
}

/// A `return`, or a `break`/`continue` of no loop (or `switch`) inside `b`.
fn leaving_jump(b: &Block, in_loop: bool, in_switch: bool) -> Option<Span> {
    b.iter().find_map(|s| match &s.kind {
        StmtKind::Return(_) => Some(s.span),
        StmtKind::Break if !in_loop && !in_switch => Some(s.span),
        StmtKind::Continue if !in_loop => Some(s.span),
        StmtKind::If { then, els, .. } => leaving_jump(then, in_loop, in_switch)
            .or_else(|| els.as_ref().and_then(|e| leaving_jump(e, in_loop, in_switch))),
        StmtKind::Switch { cases, default, .. } => {
            cases.iter().map(|c| &c.body).chain(default.iter()).find_map(|b| leaving_jump(b, in_loop, true))
        }
        StmtKind::ForOf { body, .. } | StmtKind::ForRange { body, .. } | StmtKind::While { body, .. } => {
            leaving_jump(body, true, in_switch)
        }
        StmtKind::Try { body, catch, finally } => leaving_jump(body, in_loop, in_switch)
            .or_else(|| catch.as_ref().and_then(|c| leaving_jump(&c.body, in_loop, in_switch)))
            .or_else(|| finally.as_ref().and_then(|f| leaving_jump(f, in_loop, in_switch))),
        _ => None,
    })
}

/// The type of a literal default value (`x = 10` is a number).
fn default_ty(e: &a::Expression) -> Option<Ty> {
    match e {
        a::Expression::NumericLiteral(_) => Some(Ty::Float),
        a::Expression::StringLiteral(_) | a::Expression::TemplateLiteral(_) => Some(Ty::Str),
        a::Expression::BooleanLiteral(_) => Some(Ty::Bool),
        a::Expression::UnaryExpression(u) if u.operator == UnaryOperator::UnaryNegation => default_ty(&u.argument),
        _ => None,
    }
}

fn async_diag(span: Span, name: &str) -> Diagnostic {
    Diagnostic::new("MARMOT-E109", span, "marmot is TS syntax but has no async functions")
        .ts("Waits for I/O with async/await.")
        .hint("I/O is written synchronously: capability methods return their value directly.")
        .fix(format!("function {name}(...) {{ ... }}"))
}

/// Every expression in `b`, outer before inner, lambda bodies included.
pub(crate) fn walk_exprs(b: &mut Block, f: &mut dyn FnMut(&mut Expr)) {
    fn expr(e: &mut Expr, f: &mut dyn FnMut(&mut Expr)) {
        f(e);
        if let ExprKind::Lambda { body: LambdaBody::Block(b), .. } = &mut e.kind {
            walk_exprs(b, f);
            return;
        }
        crate::check::for_each_child(e, &mut |c| expr(c, f));
    }
    for s in b.iter_mut() {
        match &mut s.kind {
            StmtKind::Let { value, .. }
            | StmtKind::Assign { value, .. }
            | StmtKind::Return(value)
            | StmtKind::Throw(value)
            | StmtKind::Expr(value) => expr(value, f),
            StmtKind::Try { body, catch, finally } => {
                walk_exprs(body, f);
                if let Some(c) = catch {
                    walk_exprs(&mut c.body, f);
                }
                if let Some(fin) = finally {
                    walk_exprs(fin, f);
                }
            }
            StmtKind::If { cond, then, els } => {
                expr(cond, f);
                walk_exprs(then, f);
                if let Some(e) = els {
                    walk_exprs(e, f);
                }
            }
            StmtKind::Switch { on, cases, default } => {
                expr(on, f);
                for c in cases.iter_mut() {
                    walk_exprs(&mut c.body, f);
                }
                if let Some(d) = default {
                    walk_exprs(d, f);
                }
            }
            StmtKind::ForOf { iter, body, .. } => {
                expr(iter, f);
                walk_exprs(body, f);
            }
            StmtKind::ForRange { start, end, body, .. } => {
                expr(start, f);
                expr(end, f);
                walk_exprs(body, f);
            }
            StmtKind::While { cond, body, .. } => {
                expr(cond, f);
                walk_exprs(body, f);
            }
            StmtKind::Break | StmtKind::Continue => {}
        }
    }
}

/// `as const`
fn is_as_const(t: &a::TSType) -> bool {
    matches!(t, a::TSType::TSTypeReference(r) if matches!(&r.type_name, a::TSTypeName::IdentifierReference(id) if id.name == "const"))
}

fn is_nil_literal(e: &a::Expression) -> bool {
    match e {
        a::Expression::NullLiteral(_) => true,
        a::Expression::Identifier(id) => id.name == "undefined",
        a::Expression::ParenthesizedExpression(p) => is_nil_literal(&p.expression),
        _ => false,
    }
}

fn non_null(span: Span) -> Diagnostic {
    Diagnostic::new("MARMOT-E110", span, "marmot is TS syntax but has no non-null assertion `x!`")
        .ts("x! tells the type checker a value is present without checking.")
        .hint("Check it: `if (x !== undefined)` narrows x, `x ?? fallback` gives a value either way.")
        .fix("x ?? fallback")
}

#[derive(Clone, PartialEq)]
enum This {
    Outside,
    /// In a method: `this` is the first parameter.
    Method,
    /// In a constructor: `this.f = v;` at the top of the body sets a field once; `this.f` then
    /// reads that local value (named `this.f`). The whole `this` is not a value yet.
    Ctor {
        fields: Vec<String>,
        assigned: Vec<String>,
    },
}

fn class_diag(span: Span, msg: &str) -> Diagnostic {
    Diagnostic::new("MARMOT-E119", span, msg.to_string())
        .ts("Classes inherit and override methods.")
        .hint("A class has only fields (read-only) and methods. Instead of inheritance use composition (another class as a field) or a discriminated union.")
        .fix("class Account { constructor(readonly owner: Person, readonly balance: decimal) {} }")
}

fn unsupported(span: Span, what: &str) -> Diagnostic {
    Diagnostic::new("MARMOT-E114", span, format!("{what} is not supported"))
}

impl<'s> Lower<'s> {
    fn err(&mut self, d: Diagnostic) {
        self.diags.push(d);
    }

    fn text(&self, s: Span) -> &'s str {
        self.src.get(s.start as usize..s.end as usize).unwrap_or("")
    }

    fn check_binding_name(&mut self, name: &str, span: Span) {
        if FORBIDDEN_GLOBALS.contains(&name) {
            self.err(
                Diagnostic::new("MARMOT-E214", span, format!("`{name}` is a TS global name and cannot be declared"))
                    .fix("Choose another name."),
            );
        }
    }
}

/// Does this block always leave by `return` or `continue` (syntactically)?
/// Whether a statement (outside arrow functions) contains `return`.
fn stmt_returns(s: &Stmt) -> bool {
    match &s.kind {
        StmtKind::Return(_) => true,
        StmtKind::If { then, els, .. } => then.iter().any(stmt_returns) || els.iter().flatten().any(stmt_returns),
        StmtKind::Switch { cases, default, .. } => {
            cases.iter().flat_map(|c| c.body.iter()).any(stmt_returns) || default.iter().flatten().any(stmt_returns)
        }
        StmtKind::ForOf { body, .. } | StmtKind::ForRange { body, .. } | StmtKind::While { body, .. } => {
            body.iter().any(stmt_returns)
        }
        StmtKind::Try { body, catch, finally } => {
            body.iter().any(stmt_returns)
                || catch.iter().flat_map(|c| c.body.iter()).any(stmt_returns)
                || finally.iter().flatten().any(stmt_returns)
        }
        _ => false,
    }
}

/// `for (let i = a; i < b; i++)` (or `i += 1`) as a counted loop.
fn range_shape(init: &Block, cond: &Option<Expr>, update: &Block, body: &Block) -> Option<StmtKind> {
    let [Stmt { kind: StmtKind::Let { name, rebindable: true, ty: None, value: start }, .. }] = &init[..] else {
        return None;
    };
    let Some(Expr { kind: ExprKind::Binary(BinOp::Lt, l, end), .. }) = cond else { return None };
    if !matches!(&l.kind, ExprKind::Var(v) if v == name) {
        return None;
    }
    let [Stmt { kind: StmtKind::Assign { name: u, value, mutation: false }, .. }] = &update[..] else { return None };
    let ExprKind::Binary(BinOp::Add, a, b) = &value.kind else { return None };
    if u != name || !matches!(&a.kind, ExprKind::Var(v) if v == name) || !matches!(b.kind, ExprKind::Int(1)) {
        return None;
    }
    Some(StmtKind::ForRange { var: name.clone(), start: start.clone(), end: (**end).clone(), body: body.clone() })
}

/// `for (init; cond; update) body` written out: `if (true) { init; while (cond) { body; update } }`
/// (the `if` is the scope of what `init` declares). TS runs `update` after a `continue` too, so
/// it is put before each `continue` of this loop. `Err(span)`: a `continue` inside a `try` with
/// `finally` (TS runs the `finally` before the update; not reproduced).
pub(crate) fn for_as_while(
    init: Block,
    cond: Option<Expr>,
    update: Block,
    mut body: Block,
    span: Span,
) -> Result<Stmt, Span> {
    continue_runs_update(&mut body, &update, false)?;
    if !matches!(
        body.last().map(|s| &s.kind),
        Some(StmtKind::Return(_) | StmtKind::Break | StmtKind::Continue | StmtKind::Throw(_))
    ) {
        body.extend(update);
    }
    let cond = cond.unwrap_or_else(|| Expr::new(ExprKind::Bool(true), span));
    let mut then = init;
    then.push(Stmt { kind: StmtKind::While { cond, body, do_while: false }, span });
    Ok(Stmt { kind: StmtKind::If { cond: Expr::new(ExprKind::Bool(true), span), then, els: None }, span })
}

fn continue_runs_update(b: &mut Block, update: &Block, in_finally: bool) -> Result<(), Span> {
    let mut i = 0;
    while i < b.len() {
        let span = b[i].span;
        match &mut b[i].kind {
            StmtKind::Continue => {
                if in_finally {
                    return Err(span);
                }
                let n = update.len();
                for (k, u) in update.iter().enumerate() {
                    b.insert(i + k, u.clone());
                }
                i += n;
            }
            StmtKind::If { then, els, .. } => {
                continue_runs_update(then, update, in_finally)?;
                if let Some(e) = els {
                    continue_runs_update(e, update, in_finally)?;
                }
            }
            StmtKind::Switch { cases, default, .. } => {
                for c in cases.iter_mut() {
                    continue_runs_update(&mut c.body, update, in_finally)?;
                }
                if let Some(d) = default {
                    continue_runs_update(d, update, in_finally)?;
                }
            }
            StmtKind::Try { body, catch, finally } => {
                let fin = in_finally || finally.is_some();
                continue_runs_update(body, update, fin)?;
                if let Some(c) = catch {
                    continue_runs_update(&mut c.body, update, fin)?;
                }
                if let Some(f) = finally {
                    continue_runs_update(f, update, in_finally)?;
                }
            }
            _ => {}
        }
        i += 1;
    }
    Ok(())
}

pub(crate) fn continue_in_finally(at: Span) -> Diagnostic {
    Diagnostic::new("MARMOT-E402", at, "`continue` inside `try … finally` in a `for` loop")
        .ts("The finally block runs before the loop's update expression.")
        .hint("Move the update into the body, or use a while loop.")
        .fix("while (cond) { try { … } finally { … } i++; }")
}

pub fn block_exits(b: &Block) -> bool {
    b.iter().any(stmt_exits)
}

fn stmt_exits(s: &Stmt) -> bool {
    match &s.kind {
        StmtKind::Return(_) | StmtKind::Continue | StmtKind::Throw(_) => true,
        StmtKind::If { then, els: Some(e), .. } => block_exits(then) && block_exits(e),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codes(src: &str) -> Vec<&'static str> {
        parse_and_lower("t.marmot.ts", src).diags.iter().map(|d| d.code).collect()
    }

    #[test]
    fn accepts_plain_subset() {
        let src = r#"
type State = "A" | "B";
type Line = { sku: string; qty: int };
export function f(lines: Line[], s: State): Result<int, "EMPTY"> {
  let total = 0;
  for (const l of lines) { total = total + l.qty; }
  for (let i = 0; i < 3; i++) { total += i; }
  switch (s) { case "A": return ok(total); case "B": { return err("EMPTY"); } }
}
interface Named { name: string; nick?: string }
interface Pet extends Named { legs: number }
enum Dir { Up = "UP", Down = "DOWN" }
enum Level { Low, High = 10 }
type Pair = [string, number];
const twice = (x: number): number => x * 2;
export function g(p: Pet | null, pair: Pair, { name }: Named, n = 1): string {
  const [a, b] = pair;
  function inner(x: number): number { return x | 0; }
  const s = p?.nick ?? (p === null ? "none" : `${a}${b ** 2}${~inner(n)}${name}`);
  return s as string;
}
"#;
        assert_eq!(codes(src), Vec::<&str>::new());
    }

    #[test]
    fn rejects_forbidden_syntax_with_codes() {
        let cases: &[(&str, &str)] = &[
            ("function f(x: any): int { return 1; }", "MARMOT-E100"),
            ("function f(x: string | null | undefined): int { return 1; }", "MARMOT-E101"),
            ("function f(x: void): int { return 1; }", "MARMOT-E101"),
            ("function f(): int { try { return 1; } finally { } }", "MARMOT-E102"),
            ("class A<T> extends Error {}", "MARMOT-E119"),
            ("class A extends Error { m(): int { return 1; } }", "MARMOT-E119"),
            ("function f(): int { try { return 1; } catch (e: unknown) { return 2; } }", "MARMOT-E110"),
            ("function f(): int { interface A { x: int } return 1; }", "MARMOT-E114"),
            ("function f(a: int): boolean { return a == 1; }", "MARMOT-E104"),
            ("function f(a: int[]): int { a.push(1); return 1; }", ""),
            ("type P = { x: int }; type Q = { p: P }; function f(q: Q): int { q.p.x = 1; return 1; }", "MARMOT-E106"),
            ("function f(): int { return isNaN(1, 2); }", "MARMOT-E108"),
            ("async function f(): int { return 1; }", "MARMOT-E109"),
            ("function f(): Promise<int> { return 1; }", "MARMOT-E109"),
            ("function f(): int { return 1; } async function g(): Promise<int> { return await f(); }", "MARMOT-E109"),
            ("enum E { A = \"a\", B }", "MARMOT-E110"),
            ("function f(a: int | undefined): int { return a!; }", "MARMOT-E110"),
            ("import { x } from \"y\";", "MARMOT-E111"),
            ("function f(): int { var x = 1; return x; }", "MARMOT-E112"),
            ("const g = (x: int) => x;", "MARMOT-E211"),
            ("function f(): int { const g = function h(): int { return 1; }; return 1; }", "MARMOT-E113"),
            ("function f(): boolean { return /a/i.test(\"a\"); }", "MARMOT-E115"),
            ("function f<T extends string>(x: T): T { return x; }", "MARMOT-E116"),
            ("function f(: int {", "MARMOT-E199"),
            ("function f(): int { console.log(1); return 1; }", "MARMOT-E300"),
        ];
        for (src, want) in cases {
            let got = codes(src);
            if want.is_empty() {
                continue;
            }
            assert!(got.contains(want), "{src}: want {want}, got {got:?}");
        }
    }

    #[test]
    fn switch_fallthrough_is_reported() {
        let src = r#"type S = "a" | "b";
function f(s: S): int { let n = 0; switch (s) { case "a": n = 1; case "b": return 2; } return n; }"#;
        assert!(codes(src).contains(&"MARMOT-E208"));
    }
}
