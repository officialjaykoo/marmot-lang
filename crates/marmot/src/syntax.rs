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
        .hint("Side effects go only through capability parameters the function receives (fs: Fs, db: Db, net: Net, clock: Clock, rand: Rand, log: Log). Output is the stdout of the Exit that main returns; logs are log.info(\"...\"), log.warn and log.error (stderr).")
        .fix("function main(cli: Cli, fs: Fs): Exit { ... return { code: 0, stdout: \"...\\n\", stderr: \"\" }; }"),
        "parseInt" | "parseFloat" | "Number" | "isNaN" | "isFinite" | "NaN" | "Infinity" => {
            Diagnostic::new("MARMOT-E108", span, format!("the TS global `{name}` does not exist"))
                .ts("parseInt returns NaN when it fails.")
                .hint("toInt(s) returns Option<int>. int to float is toFloat(n), float to int is floatToInt(x).")
                .fix("const n = toInt(text);  if (n.kind === \"none\") { ... }")
        }
        "JSON" => Diagnostic::new("MARMOT-E108", span, "the TS global `JSON` does not exist")
            .ts("JSON.parse throws when it fails.")
            .hint("json.parse(text) returns Result<Json, string>; json.stringify(v) turns a Json into text; json.encode(value) turns a record into Json.")
            .fix("const parsed = json.parse(text);  if (parsed.kind === \"err\") { ... }"),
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
            .fix("const text = fs.readText(path);"),
        _ => Diagnostic::new("MARMOT-E103", span, format!("`{name}` does not exist in marmot"))
            .ts("Objects such as Error, Proxy and Reflect.")
            .hint("Return errors as err(...) of a Result<T, E>.")
            .fix("return err(\"NOT_FOUND\");"),
    }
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
fn walk_exprs(b: &mut Block, f: &mut dyn FnMut(&mut Expr)) {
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

    // ---------- top level ----------

    fn top(&mut self, stmt: &Statement, items: &mut Vec<Item>) {
        self.top_item(stmt, items);
        items.extend(std::mem::take(&mut self.hoisted).into_iter().map(Item::Fn));
    }

    fn top_item(&mut self, stmt: &Statement, items: &mut Vec<Item>) {
        match stmt {
            Statement::ExportDeclaration(e) => self.decl(&e.declaration, true, items),
            Statement::ExportDefaultDeclaration(d) => self.err(
                Diagnostic::new("MARMOT-E111", sp(d.span), "`export default` is not supported")
                    .hint("Use named exports only.")
                    .fix("export function main(cli: Cli, fs: Fs): Exit { ... }"),
            ),
            Statement::ExportNamedDeclaration(d) => self.err(
                Diagnostic::new("MARMOT-E111", sp(d.span), "export lists `export { ... }` are not supported")
                    .hint("Put export in front of the declaration.")
                    .fix("export function name(...) { ... }"),
            ),
            Statement::ExportAllDeclaration(d) => self.err(
                Diagnostic::new("MARMOT-E111", sp(d.span), "`export *` is not supported")
                    .fix("Put export in front of the declaration."),
            ),
            Statement::ExportFromDeclaration(d) => self.err(
                Diagnostic::new("MARMOT-E111", sp(d.span), "`export ... from` is not supported")
                    .fix("Put export in front of the declaration."),
            ),
            Statement::TSExportAssignment(d) => {
                self.err(Diagnostic::new("MARMOT-E111", sp(d.span), "`export =` is not supported"))
            }
            Statement::TSNamespaceExportDeclaration(d) => {
                self.err(Diagnostic::new("MARMOT-E111", sp(d.span), "`export as namespace` is not supported"))
            }
            Statement::VariableDeclaration(_)
            | Statement::FunctionDeclaration(_)
            | Statement::ClassDeclaration(_)
            | Statement::TSTypeAliasDeclaration(_)
            | Statement::TSInterfaceDeclaration(_)
            | Statement::TSEnumDeclaration(_)
            | Statement::TSExternalModuleDeclaration(_)
            | Statement::TSNamespaceDeclaration(_)
            | Statement::TSGlobalDeclaration(_)
            | Statement::TSImportEqualsDeclaration(_) => {
                if let Some(d) = stmt.as_declaration() {
                    self.decl(d, false, items);
                }
            }
            Statement::EmptyStatement(_) => {}
            other => {
                let span = sp(other.span());
                self.err(
                    Diagnostic::new(
                        "MARMOT-E114",
                        span,
                        "only type, function, class and const declarations are allowed at module top level",
                    )
                    .ts("Top-level code runs when the module is loaded.")
                    .hint("Execution starts in the entry function (main and the like).")
                    .fix("Move this code into a function."),
                )
            }
        }
    }

    /// `import { a, type B } from "./x.marmot.ts";` — names only, no renaming, no default or `* as`.
    fn import(&mut self, d: &a::ImportDeclaration) -> Option<Import> {
        let span = sp(d.span);
        let from = d.source.value.as_str().unwrap_or("").to_string();
        let shape = |msg: &str| {
            Diagnostic::new("MARMOT-E111", span, msg.to_string())
                .hint(
                    "Import names from another file inside { } unchanged. Paths start with ./ or ../ and end in .marmot.ts.",
                )
                .fix("import { parseLine, Line } from \"./lines.marmot.ts\";")
        };
        // `./a.marmot.ts`, `../b.marmot.ts`, or a package from marmot.json: `name/file.marmot.ts`
        let package = from.split_once('/').is_some_and(|(name, rest)| {
            !name.is_empty()
                && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
                && !rest.is_empty()
        });
        if !(from.starts_with("./") || from.starts_with("../") || package) || !from.ends_with(".marmot.ts") {
            let npm = !from.starts_with('.') && !from.ends_with(".marmot.ts");
            let src_span = sp(d.source.span);
            let d = if npm {
                Diagnostic::new("MARMOT-E111", span, format!("marmot is TS syntax but has no npm packages (`{from}`)"))
                    .ts("Imports a package from node_modules.")
                    .hint("Packages are git repositories of .marmot.ts files: add one with `marmot add <git-url>@<tag>` and import `name/file.marmot.ts`. Much of what npm gives is in the standard library (docs/marmot-rules.md section 4).")
                    .fix("marmot add https://github.com/owner/repo@v1.0.0  then  import { f } from \"repo/lib.marmot.ts\";")
            } else {
                let mut d = shape(&format!("import path `{from}` is not supported"))
                    .ts("Imports paths without an extension.")
                    .hint("A path starts with ./ or ../, or with a package name from marmot.json (`name/file.marmot.ts`), and ends in .marmot.ts.");
                // `./lines` / `./lines.ts` → `./lines.marmot.ts`
                if from.starts_with('.') && !from.ends_with(".marmot.ts") {
                    let base = from.strip_suffix(".ts").or_else(|| from.strip_suffix(".js")).unwrap_or(&from);
                    d = d.edit(Edit::new(src_span).t(format!("\"{base}.marmot.ts\"")));
                }
                d
            };
            self.err(d);
            return None;
        }
        let Some(specs) = &d.specifiers else {
            self.err(shape("imports without names (side-effect imports) are not supported"));
            return None;
        };
        let mut names = Vec::new();
        for s in specs {
            match s {
                a::ImportDeclarationSpecifier::ImportSpecifier(x) => {
                    let imported = x.imported.name().as_str().to_string();
                    let local = x.local.name.as_str().to_string();
                    if imported != local {
                        self.err(shape(&format!("renaming imports (`{imported} as {local}`) is not supported")));
                        continue;
                    }
                    names.push((local, sp(x.span)));
                }
                a::ImportDeclarationSpecifier::ImportDefaultSpecifier(x) => {
                    self.err(
                        shape("default imports are not supported")
                            .ts("import x from \"...\" imports the default export."),
                    );
                    let _ = x;
                }
                a::ImportDeclarationSpecifier::ImportNamespaceSpecifier(x) => {
                    self.err(shape("`import * as` is not supported"));
                    let _ = x;
                }
            }
        }
        Some(Import { names, from, span })
    }

    fn decl(&mut self, d: &a::Declaration, exported: bool, items: &mut Vec<Item>) {
        match d {
            a::Declaration::VariableDeclaration(v) => {
                let span = sp(v.span);
                if v.kind != a::VariableDeclarationKind::Const {
                    let (code, msg) = if v.kind == a::VariableDeclarationKind::Var {
                        ("MARMOT-E112", "`var` does not exist in marmot")
                    } else {
                        ("MARMOT-E106", "module-level values must be const")
                    };
                    self.err(
                        Diagnostic::new(code, span, msg)
                            .ts("Functions share and change module-level variables.")
                            .hint("Module-level values are const and never change. Keep changing values in a let inside a function.")
                            .edit(Edit::new(Span::new(v.span.start, v.span.start + 3)).t("const")),
                    );
                    return;
                }
                for decl in &v.declarations {
                    let Some((name, nspan)) = self.binding_name(&decl.id) else { continue };
                    self.check_binding_name(&name, nspan);
                    // `const f = (x: T): R => …`: a function
                    if let Some(a::Expression::ArrowFunctionExpression(f)) = &decl.init {
                        let saved = self.outer_fn.replace(name.clone());
                        let def = self.arrow_fn(name, f, exported, sp(decl.span));
                        self.outer_fn = saved;
                        items.push(Item::Fn(self.finish_nested(def)));
                        continue;
                    }
                    let ty = decl.type_annotation.as_ref().map(|t| self.ty(&t.type_annotation));
                    let Some(init) = &decl.init else {
                        self.err(
                            Diagnostic::new("MARMOT-E101", sp(decl.span), "const without a value")
                                .fix("const NAME = value;"),
                        );
                        continue;
                    };
                    let value = self.expr(init);
                    items.push(Item::Const(ConstDef { name, exported, ty, value, span: sp(decl.span) }));
                }
            }
            a::Declaration::FunctionDeclaration(f) => {
                if let Some(def) = self.function(f, exported) {
                    items.push(Item::Fn(def));
                }
            }
            a::Declaration::TSTypeAliasDeclaration(t) => {
                let params = self.type_params(t.type_parameters.as_deref());
                if t.declare {
                    self.err(Diagnostic::new("MARMOT-E110", sp(t.span), "`declare` is not supported here"));
                }
                let name = t.id.name.as_str().to_string();
                self.check_binding_name(&name, sp(t.id.span));
                let outer = std::mem::replace(&mut self.tparams, params.clone());
                let ty = self.ty(&t.type_annotation);
                self.tparams = outer;
                items.push(Item::Type(TypeDef {
                    name,
                    params,
                    exported,
                    ty,
                    class: None,
                    extends: Vec::new(),
                    members: Vec::new(),
                    span: sp(t.span),
                }));
            }
            a::Declaration::ClassDeclaration(c) => self.class(c, exported, items),
            // `interface A extends B { ... }`: the record type of its members plus B's fields
            a::Declaration::TSInterfaceDeclaration(i) => {
                let params = self.type_params(i.type_parameters.as_deref());
                if i.declare {
                    self.err(Diagnostic::new("MARMOT-E110", sp(i.span), "`declare` is not supported here"));
                }
                let name = i.id.name.as_str().to_string();
                self.check_binding_name(&name, sp(i.id.span));
                let outer = std::mem::replace(&mut self.tparams, params.clone());
                let ty = self.members(&i.body.body);
                let mut extends = Vec::new();
                for h in &i.extends {
                    let hspan = sp(h.span);
                    let args: Vec<Ty> = match &h.type_arguments {
                        Some(ta) => ta.params.iter().map(|t| self.ty(t)).collect(),
                        None => Vec::new(),
                    };
                    match &h.type_name {
                        a::TSTypeName::IdentifierReference(id) => {
                            let t = self.named_ty(id.name.as_str(), args, hspan);
                            extends.push((t, hspan));
                        }
                        _ => self.err(unsupported(hspan, "extending this")),
                    }
                }
                self.tparams = outer;
                items.push(Item::Type(TypeDef {
                    name,
                    params,
                    exported,
                    ty,
                    class: None,
                    extends,
                    members: Vec::new(),
                    span: sp(i.span),
                }));
            }
            a::Declaration::TSEnumDeclaration(e) => {
                if let Some(t) = self.enum_decl(e, exported) {
                    items.push(Item::Type(t));
                }
            }
            a::Declaration::TSExternalModuleDeclaration(m) => self.err(
                Diagnostic::new("MARMOT-E110", sp(m.span), "`module` declarations do not exist")
                    .fix("Move the declarations to top level."),
            ),
            a::Declaration::TSNamespaceDeclaration(m) => self.err(
                Diagnostic::new("MARMOT-E110", sp(m.span), "`namespace` declarations do not exist")
                    .fix("Move the declarations to top level."),
            ),
            a::Declaration::TSGlobalDeclaration(m) => {
                self.err(Diagnostic::new("MARMOT-E110", sp(m.span), "`declare global` does not exist"))
            }
            a::Declaration::TSImportEqualsDeclaration(m) => {
                self.err(Diagnostic::new("MARMOT-E111", sp(m.span), "`import =` is not supported"))
            }
        }
    }

    /// `class P<T> implements I { fields; constructor; methods }` without inheritance:
    /// the fields become the record type `P`, the constructor the function `P.new` returning
    /// such a record, and each method `m` the function `P.m(this: P, …)`.
    fn class(&mut self, c: &a::Class, exported: bool, items: &mut Vec<Item>) {
        let span = sp(c.span);
        let Some(id) = &c.id else {
            self.err(Diagnostic::new("MARMOT-E113", span, "a class needs a name"));
            return;
        };
        let name = id.name.as_str().to_string();
        self.check_binding_name(&name, sp(id.span));
        // `class X extends Error` / `extends OtherError`: an error class
        let parent = match &c.heritage {
            None => None,
            Some(h) => {
                let hspan = sp(h.expression.span());
                if h.type_arguments.is_some() || c.type_parameters.is_some() {
                    self.err(class_diag(span, "an error class has no type parameters"));
                }
                match &h.expression {
                    a::Expression::Identifier(p) => Some((Ty::Named(p.name.as_str().to_string()), hspan)),
                    _ => {
                        self.err(class_diag(hspan, "a class extends only Error or a class that extends Error"));
                        None
                    }
                }
            }
        };
        if c.r#abstract {
            self.err(class_diag(span, "abstract classes do not exist"));
        }
        if c.declare || !c.decorators.is_empty() {
            self.err(Diagnostic::new("MARMOT-E110", span, "`declare` and decorators cannot be used on a class"));
        }
        let tparams = self.type_params(c.type_parameters.as_deref());
        let outer = std::mem::replace(&mut self.tparams, tparams.clone());
        let self_ty = if tparams.is_empty() {
            Ty::Named(name.clone())
        } else {
            Ty::App(name.clone(), tparams.iter().map(|p| Ty::Param(p.clone())).collect())
        };
        let mut implements = Vec::new();
        for i in &c.implements {
            let targs: Vec<Ty> = match &i.type_arguments {
                Some(ta) => ta.params.iter().map(|t| self.ty(t)).collect(),
                None => Vec::new(),
            };
            let iname = self.text(sp(i.expression.span())).to_string();
            implements.push((self.named_ty(&iname, targs, sp(i.span)), sp(i.span)));
        }
        // fields: (name, type, initializer, span)
        let mut fields: Vec<(String, Ty, Option<Expr>, Span)> = Vec::new();
        let mut ctor: Option<&a::Function> = None;
        let mut methods: Vec<(String, &a::Function, Span)> = Vec::new();
        for el in &c.body.body {
            let espan = sp(el.span());
            match el {
                a::ClassElement::PropertyDefinition(p) => {
                    if p.r#static {
                        self.err(class_diag(espan, "static fields do not exist").fix("Use a top-level const."));
                        continue;
                    }
                    if p.r#type == a::PropertyDefinitionType::TSAbstractPropertyDefinition
                        || p.r#override
                        || p.declare
                        || p.definite
                    {
                        self.err(class_diag(espan, "abstract, override, declare and `!` fields do not exist"));
                        continue;
                    }
                    if !matches!(p.accessibility, None | Some(a::TSAccessibility::Public)) {
                        self.err(class_diag(espan, "private and protected do not exist"));
                    }
                    if p.optional {
                        self.err(
                            Diagnostic::new("MARMOT-E101", espan, "optional fields (x?: T) do not exist")
                                .fix("x: Option<string>"),
                        );
                    }
                    if matches!(p.key, a::PropertyKey::PrivateIdentifier(_)) {
                        self.err(class_diag(espan, "#private fields do not exist"));
                        continue;
                    }
                    let Some(fname) = self.prop_key(&p.key) else { continue };
                    let ty = match &p.type_annotation {
                        Some(t) => self.ty(&t.type_annotation),
                        None => {
                            self.err(
                                Diagnostic::new("MARMOT-E211", espan, format!("field `{fname}` has no type"))
                                    .hint("Always write the type of a class field.")
                                    .fix(format!("{fname}: int = 0;")),
                            );
                            Ty::Unknown
                        }
                    };
                    // initializers see no constructor parameters and no `this`
                    let saved =
                        std::mem::replace(&mut self.this, This::Ctor { fields: Vec::new(), assigned: Vec::new() });
                    let init = p.value.as_ref().map(|v| self.expr(v));
                    self.this = saved;
                    fields.push((fname, ty, init, espan));
                }
                a::ClassElement::MethodDefinition(m) => {
                    if m.r#static {
                        self.err(class_diag(espan, "static methods do not exist").fix("Use a top-level function."));
                        continue;
                    }
                    if m.r#type == a::MethodDefinitionType::TSAbstractMethodDefinition || m.r#override {
                        self.err(class_diag(espan, "abstract and override methods do not exist"));
                        continue;
                    }
                    if !matches!(m.accessibility, None | Some(a::TSAccessibility::Public)) {
                        self.err(class_diag(espan, "private and protected do not exist"));
                    }
                    if !m.decorators.is_empty() || m.optional {
                        self.err(Diagnostic::new("MARMOT-E110", espan, "decorators and optional methods do not exist"));
                    }
                    match m.kind {
                        a::MethodDefinitionKind::Get | a::MethodDefinitionKind::Set => self.err(
                            class_diag(espan, "get and set accessors do not exist")
                                .fix("area(): float { ... }  // a plain method"),
                        ),
                        a::MethodDefinitionKind::Constructor => {
                            if ctor.is_some() {
                                self.err(class_diag(espan, "a class has two constructors"));
                            }
                            ctor = Some(&m.value);
                        }
                        a::MethodDefinitionKind::Method => {
                            if matches!(m.key, a::PropertyKey::PrivateIdentifier(_)) {
                                self.err(class_diag(espan, "#private methods do not exist"));
                                continue;
                            }
                            if let Some(mname) = self.prop_key(&m.key) {
                                methods.push((mname, &m.value, espan));
                            }
                        }
                    }
                }
                _ => self.err(class_diag(
                    espan,
                    "static blocks, accessor fields and index signatures do not exist in classes",
                )),
            }
        }
        // constructor parameters marked `readonly`/`public` are fields too
        let mut ctor_params = Vec::new();
        let mut prop_params: Vec<String> = Vec::new();
        if let Some(f) = ctor {
            self.param_props = true;
            ctor_params = self.params(&f.params, true);
            self.no_defaults();
            self.param_props = false;
            for (p, lp) in f.params.items.iter().zip(ctor_params.iter()) {
                if p.accessibility.is_some() || p.readonly {
                    prop_params.push(lp.name.clone());
                    fields.push((lp.name.clone(), lp.ty.clone().unwrap_or(Ty::Unknown), None, lp.span));
                }
            }
            if f.r#async || f.generator {
                self.err(Diagnostic::new("MARMOT-E109", sp(f.span), "async constructors do not exist"));
            }
        }
        // TS field initializers do not see constructor parameters: reject the name clash
        // instead of reading the parameter.
        for (_, _, init, fspan) in &fields {
            let Some(init) = init else { continue };
            let mut free = std::collections::BTreeSet::new();
            crate::check::free_vars(init, &mut free);
            if let Some(p) = ctor_params.iter().find(|p| free.contains(&p.name)) {
                self.err(class_diag(
                    *fspan,
                    &format!("a field initializer uses `{}`, which is also a constructor parameter name", p.name),
                ));
            }
        }
        let mut seen: Vec<&str> = Vec::new();
        for (f, _, _, fspan) in &fields {
            if seen.contains(&f.as_str()) {
                self.err(Diagnostic::new("MARMOT-E214", *fspan, format!("field `{f}` is declared twice")));
            }
            seen.push(f);
        }
        for (m, _, mspan) in &methods {
            if seen.contains(&m.as_str()) || m == "new" {
                self.err(
                    Diagnostic::new(
                        "MARMOT-E214",
                        *mspan,
                        format!("method name `{m}` clashes with a field or another method"),
                    )
                    .hint("`new` calls the constructor and cannot be a method name."),
                );
            }
            seen.push(m);
        }
        let field_names: Vec<String> = fields.iter().map(|f| f.0.clone()).collect();
        items.push(Item::Type(TypeDef {
            name: name.clone(),
            params: tparams.clone(),
            exported,
            ty: Ty::record(fields.iter().map(|(n, t, _, _)| (n.clone(), t.clone())).collect()),
            class: Some(ClassInfo { implements, parent: parent.clone() }),
            extends: Vec::new(),
            members: Vec::new(),
            span,
        }));

        // constructor: field initializers, parameter properties, then the body
        let mut body: Block = Vec::new();
        let mut assigned: Vec<String> = Vec::new();
        let set = |body: &mut Block, f: &str, ty: &Ty, value: Expr, span: Span| {
            body.push(Stmt {
                kind: StmtKind::Let { name: format!("this.{f}"), rebindable: false, ty: Some(ty.clone()), value },
                span,
            });
        };
        for (f, ty, init, fspan) in &fields {
            if let Some(v) = init {
                set(&mut body, f, ty, v.clone(), *fspan);
                assigned.push(f.clone());
            } else if prop_params.contains(f) {
                set(&mut body, f, ty, Expr::new(ExprKind::Var(f.clone()), *fspan), *fspan);
                assigned.push(f.clone());
            }
        }
        let mut parent_sets: Vec<(String, Span)> = Vec::new();
        let super_call = |name: &str, args: Vec<Expr>, at: Span| Stmt {
            kind: StmtKind::Let {
                name: SUPER.into(),
                rebindable: false,
                ty: None,
                value: Expr::new(ExprKind::Call { name: name.into(), args, targs: Vec::new() }, at),
            },
            span: at,
        };
        if parent.is_some() && ctor.is_none() {
            body.insert(0, super_call(SUPER_DEFAULT, Vec::new(), span));
        }
        if let Some(f) = ctor {
            let saved = std::mem::replace(&mut self.this, This::Ctor { fields: field_names.clone(), assigned });
            let stmts = f.body.as_ref().map(|b| &b.statements[..]).unwrap_or(&[]);
            let mut stmts = stmts.iter().peekable();
            if parent.is_some() {
                // `super(message)` first (TS: before `this` is used)
                let first = stmts.peek().and_then(|st| match st {
                    Statement::ExpressionStatement(es) => match &es.expression {
                        a::Expression::CallExpression(call) if matches!(call.callee, a::Expression::Super(_)) => {
                            Some((call, sp(st.span())))
                        }
                        _ => None,
                    },
                    _ => None,
                });
                match first {
                    Some((call, at)) => {
                        let args = self.args(&call.arguments);
                        body.insert(0, super_call(SUPER, args, at));
                        stmts.next();
                    }
                    None => self.err(
                        class_diag(sp(f.span), "the constructor of an error class starts with super(…)")
                            .fix("constructor(message: string) { super(message); this.name = \"MyError\"; }"),
                    ),
                }
            }
            for st in stmts {
                let sspan = sp(st.span());
                if let Statement::ExpressionStatement(es) = st {
                    if let a::Expression::AssignmentExpression(asg) = &es.expression {
                        if let a::AssignmentTarget::StaticMemberExpression(m) = &asg.left {
                            if matches!(m.object, a::Expression::ThisExpression(_))
                                && asg.operator == AssignmentOperator::Assign
                            {
                                let fname = m.property.name.as_str().to_string();
                                let value = self.expr(&asg.right);
                                let This::Ctor { assigned, .. } = &mut self.this else { unreachable!() };
                                let again = assigned.contains(&fname);
                                assigned.push(fname.clone());
                                match fields.iter().find(|x| x.0 == fname) {
                                    _ if again => self.err(
                                        Diagnostic::new("MARMOT-E106", sspan, format!("field `{fname}` is set twice"))
                                            .hint("Set each field once in the constructor."),
                                    ),
                                    // a field of the parent (`this.name = "MyError"`)
                                    None if parent.is_some() => {
                                        body.push(Stmt {
                                            kind: StmtKind::Let {
                                                name: format!("this.{fname}"),
                                                rebindable: false,
                                                ty: None,
                                                value,
                                            },
                                            span: sspan,
                                        });
                                        parent_sets.push((fname, sspan));
                                    }
                                    None => self.err(
                                        Diagnostic::new(
                                            "MARMOT-E201",
                                            sspan,
                                            format!("field `{fname}` is not declared in this class"),
                                        )
                                        .ts("A constructor adds new fields to this.")
                                        .hint("Declare every field with its type in the class body.")
                                        .fix(format!("{fname}: string;")),
                                    ),
                                    Some((_, ty, _, _)) => set(&mut body, &fname, &ty.clone(), value, sspan),
                                }
                                continue;
                            }
                        }
                    }
                }
                if let Statement::ReturnStatement(_) = st {
                    self.err(class_diag(sspan, "`return` is not allowed in a constructor"));
                    continue;
                }
                self.stmt(st, &mut body);
            }
            if body.iter().any(stmt_returns) {
                self.err(class_diag(sp(f.span), "`return` is not allowed in a constructor"));
            }
            let done = std::mem::replace(&mut self.this, saved);
            if let This::Ctor { assigned: a, .. } = done {
                assigned = a;
            } else {
                assigned = Vec::new();
            }
        }
        for (f, _, _, fspan) in &fields {
            if !assigned.contains(f) {
                self.err(
                    Diagnostic::new("MARMOT-E119", *fspan, format!("field `{f}` is not set in the constructor"))
                        .ts("A field that is never set is undefined.")
                        .hint("Give every field an initializer or set it in the constructor with this.field = value;.")
                        .fix(format!("this.{f} = ...;")),
                );
            }
        }
        let rec = fields
            .iter()
            .map(|(f, _, _, fspan)| (f, fspan))
            .chain(parent_sets.iter().map(|(f, s)| (f, s)))
            .map(|(f, fspan)| RecField::Field(f.clone(), Expr::new(ExprKind::Var(format!("this.{f}")), *fspan)))
            .collect();
        if parent.is_some() {
            for (m, _, mspan) in &methods {
                self.err(
                    class_diag(*mspan, &format!("an error class has no methods (`{m}`)"))
                        .hint("Write a function that takes the error.")
                        .fix(format!("function {m}(e: {name}): … {{ … }}")),
                );
            }
        }
        let end = Span::new(span.end.saturating_sub(1), span.end);
        body.push(Stmt { kind: StmtKind::Return(Expr::new(ExprKind::Record(rec), end)), span: end });
        let ctor_span = ctor.map(|f| sp(f.span)).unwrap_or(span);
        items.push(Item::Fn(FnDef {
            name: member_name(&name, "new"),
            tparams: tparams.clone(),
            exported,
            params: ctor_params
                .into_iter()
                .map(|p| Param { name: p.name, ty: p.ty.unwrap_or(Ty::Unknown), span: p.span })
                .collect(),
            ret: self_ty.clone(),
            body,
            external: false,
            span: ctor_span,
        }));

        // methods
        for (mname, f, mspan) in methods {
            if f.r#async || f.generator {
                self.err(Diagnostic::new("MARMOT-E109", mspan, "async methods and generators do not exist"));
            }
            let own = self.type_params(f.type_parameters.as_deref());
            let mut all = tparams.clone();
            for p in own {
                if all.contains(&p) {
                    self.err(Diagnostic::new(
                        "MARMOT-E214",
                        mspan,
                        format!("type parameter `{p}` is also a type parameter of the class"),
                    ));
                } else {
                    all.push(p);
                }
            }
            let outer_m = std::mem::replace(&mut self.tparams, all.clone());
            let params = self.params(&f.params, true);
            let defaults = std::mem::take(&mut self.defaults);
            let ret = match &f.return_type {
                Some(t) => self.ret_ty(&t.type_annotation),
                None => {
                    self.err(
                        Diagnostic::new("MARMOT-E211", mspan, format!("method `{mname}` has no return type"))
                            .hint("Always write the types at method boundaries.")
                            .fix(format!("{mname}(...): int {{ ... }}")),
                    );
                    Ty::Unknown
                }
            };
            let saved = std::mem::replace(&mut self.this, This::Method);
            let mut body = defaults;
            body.extend(f.body.as_ref().map(|b| self.block(&b.statements)).unwrap_or_default());
            self.this = saved;
            self.tparams = outer_m;
            let mut ps = vec![Param { name: "this".into(), ty: self_ty.clone(), span: mspan }];
            ps.extend(params.into_iter().map(|p| Param {
                name: p.name,
                ty: p.ty.unwrap_or(Ty::Unknown),
                span: p.span,
            }));
            items.push(Item::Fn(FnDef {
                name: member_name(&name, &mname),
                tparams: all,
                exported,
                params: ps,
                ret,
                body,
                external: false,
                span: mspan,
            }));
        }
        self.tparams = outer;
    }

    /// `<T, U>` of a generic function or alias: plain names only (E116 otherwise).
    fn type_params(&mut self, d: Option<&a::TSTypeParameterDeclaration>) -> Vec<String> {
        let Some(d) = d else { return Vec::new() };
        let mut out: Vec<String> = Vec::new();
        for p in &d.params {
            let name = p.name.name.as_str().to_string();
            if p.constraint.is_some() || p.default.is_some() || p.r#in || p.out || p.r#const {
                self.err(
                    Diagnostic::new("MARMOT-E116", sp(p.span), "type parameters cannot have constraints or defaults")
                        .ts("Constraints and defaults such as T extends Shape, T = string.")
                        .hint("Only plain type parameters without constraints. If you need a shape, take a concrete type.")
                        .fix("function first<T>(items: T[]): Option<T>"),
                );
            }
            if out.contains(&name) {
                self.err(Diagnostic::new(
                    "MARMOT-E214",
                    sp(p.span),
                    format!("type parameter `{name}` is declared twice"),
                ));
                continue;
            }
            out.push(name);
        }
        out
    }

    fn generics(&mut self, span: Span) {
        self.err(
            Diagnostic::new("MARMOT-E116", span, "arrow functions cannot have type parameters")
                .ts("Generic arrow functions such as <T>(x: T) => x.")
                .hint("Generics are only for top-level functions and types.")
                .fix("function id<T>(x: T): T { return x; }"),
        );
    }

    fn binding_name(&mut self, p: &a::BindingPattern) -> Option<(String, Span)> {
        match p {
            a::BindingPattern::BindingIdentifier(id) => Some((id.name.as_str().to_string(), sp(id.span))),
            other => {
                self.err(
                    Diagnostic::new("MARMOT-E114", sp(other.span()), "destructuring declarations are not supported")
                        .ts("Unpacks with const { a, b } = obj;.")
                        .hint("Read fields with a dot. Destructuring works only in for (const [k, v] of m) over a Map.")
                        .fix("const a = obj.a;"),
                );
                None
            }
        }
    }

    fn function(&mut self, f: &a::Function, exported: bool) -> Option<FnDef> {
        let span = sp(f.span);
        let Some(id) = &f.id else {
            self.err(Diagnostic::new("MARMOT-E113", span, "a function needs a name"));
            return None;
        };
        let name = id.name.as_str().to_string();
        self.check_binding_name(&name, sp(id.span));
        if f.generator {
            self.err(
                Diagnostic::new("MARMOT-E109", span, "marmot is TS syntax but has no generators")
                    .ts("function* yields values one by one.")
                    .hint("Build and return an array.")
                    .fix(format!("function {name}(...): T[] {{ ... }}")),
            );
        } else if f.r#async {
            let mut d = async_diag(span, &name);
            if self.src.get(span.start as usize..span.start as usize + 6) == Some("async ") {
                d = d.edit(Edit::new(Span::new(span.start, span.start + 6)));
            }
            self.err(d);
        }
        let tparams = self.type_params(f.type_parameters.as_deref());
        let outer = std::mem::replace(&mut self.tparams, tparams.clone());
        if let Some(t) = &f.this_param {
            self.err(Diagnostic::new("MARMOT-E103", sp(t.span), "`this` parameters do not exist"));
        }
        let params = self.params(&f.params, true);
        let defaults = std::mem::take(&mut self.defaults);
        let saved_outer = match &self.outer_fn {
            Some(_) => None,
            None => Some(self.outer_fn.replace(name.clone())),
        };
        let ret = match &f.return_type {
            Some(t) => self.ret_ty(&t.type_annotation),
            None => {
                self.err(
                    Diagnostic::new("MARMOT-E211", sp(id.span), format!("function `{name}` has no return type"))
                        .ts("A missing return type is inferred.")
                        .hint("Always write the types at function boundaries, so errors show up inside the function.")
                        .fix(format!("function {name}(...): Result<Out, Err> {{ ... }}")),
                );
                Ty::Unknown
            }
        };
        let body = match &f.body {
            Some(b) => {
                let mut body = defaults;
                body.extend(self.block(&b.statements));
                body
            }
            // `declare function`: a C function (checked as such by the checker)
            None if f.declare => Vec::new(),
            None => {
                self.err(Diagnostic::new(
                    "MARMOT-E110",
                    span,
                    "function declarations without a body (overloads) are not supported",
                ));
                Vec::new()
            }
        };
        self.tparams = outer;
        let def = FnDef {
            name,
            tparams,
            exported,
            params: params
                .into_iter()
                .map(|p| Param { name: p.name, ty: p.ty.unwrap_or(Ty::Unknown), span: p.span })
                .collect(),
            ret,
            body,
            external: f.declare,
            span,
        };
        match saved_outer {
            Some(saved) => {
                self.outer_fn = saved;
                Some(self.finish_nested(def))
            }
            None => Some(def),
        }
    }

    /// `const name = (x: T): R => body` as a function.
    fn arrow_fn(&mut self, name: String, f: &a::ArrowFunctionExpression, exported: bool, span: Span) -> FnDef {
        if f.r#async {
            self.err(async_diag(sp(f.span), &name));
        }
        let tparams = self.type_params(f.type_parameters.as_deref());
        let outer = std::mem::replace(&mut self.tparams, tparams.clone());
        let params = self.params(&f.params, true);
        let defaults = std::mem::take(&mut self.defaults);
        let ret = match &f.return_type {
            Some(t) => self.ret_ty(&t.type_annotation),
            None => {
                let at = Span::new(f.params.span.end, f.params.span.end);
                self.err(
                    Diagnostic::new("MARMOT-E211", span, format!("function `{name}` has no return type"))
                        .ts("A missing return type is inferred.")
                        .hint("Write the return type after the parameters, as for every function.")
                        .edit(Edit::new(at).t(": ReturnType")),
                );
                Ty::Unknown
            }
        };
        let mut body = defaults;
        match &f.body {
            a::ArrowFunctionBody::FunctionBody(b) => body.extend(self.block(&b.statements)),
            other => {
                if let Some(x) = other.as_expression() {
                    let x = self.value_of(x, &mut body);
                    let xspan = x.span;
                    body.push(Stmt { kind: StmtKind::Return(x), span: xspan });
                }
            }
        }
        self.tparams = outer;
        FnDef {
            name,
            tparams,
            exported,
            params: params
                .into_iter()
                .map(|p| Param { name: p.name, ty: p.ty.unwrap_or(Ty::Unknown), span: p.span })
                .collect(),
            ret,
            body,
            external: false,
            span,
        }
    }

    /// A function declared inside the function being lowered: hoisted to module level as
    /// `outer$name` (calls renamed). It may not use the outer function's variables.
    fn hoist(&mut self, def: FnDef) {
        let Some(outer) = self.outer_fn.clone() else { return };
        let local = def.name.clone();
        let name = format!("{outer}${local}");
        self.nested.push((local, name.clone()));
        self.hoisted.push(FnDef { name, exported: false, ..def });
    }

    /// After lowering top-level function `def`: a function declared inside it that uses the
    /// variables around it (or calls one that does) becomes `const name = (…): R => …` where it
    /// is written (a closure); the others stay hoisted to module level as `outer$name`.
    fn finish_nested(&mut self, mut def: FnDef) -> FnDef {
        let nested = std::mem::take(&mut self.nested);
        if nested.is_empty() {
            return def;
        }
        let mine = |h: &FnDef| nested.iter().any(|(_, n)| *n == h.name);
        let local_of = |hoisted: &str| nested.iter().find(|(_, n)| n == hoisted).map(|(l, _)| l.clone());
        // every name bound in this function, its nested functions and their arrow functions
        let mut tree: BTreeSet<String> = def.params.iter().map(|p| p.name.clone()).collect();
        crate::closures::bound_names(&def.body, &mut tree);
        for h in self.hoisted.iter().filter(|h| mine(h)) {
            tree.extend(h.params.iter().map(|p| p.name.clone()));
            crate::closures::bound_names(&h.body, &mut tree);
        }
        let mut capturing: BTreeSet<String> = BTreeSet::new(); // local names
        loop {
            let mut changed = false;
            for h in self.hoisted.iter_mut().filter(|h| mine(h)) {
                let Some(local) = local_of(&h.name) else { continue };
                if capturing.contains(&local) {
                    continue;
                }
                let mut own: BTreeSet<String> = h.params.iter().map(|p| p.name.clone()).collect();
                crate::closures::bound_names(&h.body, &mut own);
                let mut used = BTreeSet::new();
                walk_exprs(&mut h.body, &mut |e| match &e.kind {
                    ExprKind::Var(n) | ExprKind::Call { name: n, .. } => {
                        used.insert(n.clone());
                    }
                    _ => {}
                });
                if used.iter().any(|n| (tree.contains(n) && !own.contains(n)) || (capturing.contains(n) && *n != local))
                {
                    capturing.insert(local);
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        // the hoisted ones are called (and used as values) by their module-level name
        let renames: Vec<(String, String)> = nested.iter().filter(|(l, _)| !capturing.contains(l)).cloned().collect();
        let rename = |b: &mut Block| {
            walk_exprs(b, &mut |e| match &mut e.kind {
                ExprKind::Call { name, .. } | ExprKind::Var(name) => {
                    if let Some((_, h)) = renames.iter().find(|(l, _)| l == name) {
                        *name = h.clone();
                    }
                }
                _ => {}
            })
        };
        rename(&mut def.body);
        // innermost functions were hoisted first, so their closures exist before they are placed
        let mut made: BTreeMap<String, Stmt> = BTreeMap::new();
        let mut kept = Vec::new();
        for mut h in std::mem::take(&mut self.hoisted) {
            if !mine(&h) {
                kept.push(h);
                continue;
            }
            rename(&mut h.body);
            place_nested(&mut h.body, &made);
            let local = local_of(&h.name).unwrap_or_default();
            if !capturing.contains(&local) {
                kept.push(h);
                continue;
            }
            let params = h
                .params
                .iter()
                .map(|p| LambdaParam { name: p.name.clone(), ty: Some(p.ty.clone()), span: p.span })
                .collect();
            let lambda = Expr::new(
                ExprKind::Lambda { params, ret: Some(h.ret.clone()), body: LambdaBody::Block(h.body) },
                h.span,
            );
            if !h.tparams.is_empty() {
                self.generics(h.span);
            }
            made.insert(
                local.clone(),
                Stmt { kind: StmtKind::Let { name: local, rebindable: false, ty: None, value: lambda }, span: h.span },
            );
        }
        self.hoisted = kept;
        place_nested(&mut def.body, &made);
        def
    }

    /// `require_types`: function declarations need annotations; lambdas may infer them.
    fn params(&mut self, ps: &a::FormalParameters, require_types: bool) -> Vec<LambdaParam> {
        let mut out = Vec::new();
        if let Some(r) = &ps.rest {
            self.err(
                Diagnostic::new("MARMOT-E113", sp(r.span), "rest parameters (...args) are not supported")
                    .hint("Take an array parameter.")
                    .fix("function f(items: string[]): ..."),
            );
        }
        for p in &ps.items {
            let span = sp(p.span);
            let prop = p.accessibility.is_some() || p.readonly;
            if !p.decorators.is_empty() || p.r#override || (prop && !self.param_props) {
                self.err(Diagnostic::new(
                    "MARMOT-E110",
                    span,
                    "parameter modifiers (decorators, accessibility) do not exist",
                ));
            } else if prop && !matches!(p.accessibility, None | Some(a::TSAccessibility::Public)) {
                self.err(class_diag(span, "private and protected do not exist"));
            }
            let (name, nspan) = match &p.pattern {
                a::BindingPattern::BindingIdentifier(id) => (id.name.as_str().to_string(), sp(id.span)),
                // `f({ a, b }: P)`: a parameter `#dN`, unpacked at the top of the body
                other => {
                    let tmp = format!("#d{}", self.chain_n);
                    self.chain_n += 1;
                    let at = sp(other.span());
                    let mut prefix = Vec::new();
                    self.destructure(other, Expr::new(ExprKind::Var(tmp.clone()), at), false, None, at, &mut prefix);
                    self.defaults.extend(prefix);
                    (tmp, at)
                }
            };
            self.check_binding_name(&name, nspan);
            let ty = match &p.type_annotation {
                Some(t) => Some(self.ty(&t.type_annotation)),
                // `x = 10`: the default's type
                None if p.initializer.as_ref().is_some_and(|i| default_ty(i).is_some()) => {
                    p.initializer.as_ref().and_then(|i| default_ty(i))
                }
                None => {
                    if require_types {
                        self.err(
                            Diagnostic::new("MARMOT-E211", nspan, format!("parameter `{name}` has no type"))
                                .hint("Always write the types of function parameters.")
                                .fix(format!("{name}: string")),
                        );
                    }
                    None
                }
            };
            // `x?: T` may be left out (undefined); `x: T = v` too, and the body starts with
            // `const x = #x ?? v;`
            let ty = match (&p.initializer, ty) {
                (Some(init), Some(t)) => {
                    let inner = name.clone();
                    let name = format!("#{inner}");
                    let v = self.expr(init);
                    let vspan = v.span;
                    let lam = Expr::new(
                        ExprKind::Lambda { params: Vec::new(), ret: None, body: LambdaBody::Expr(Box::new(v)) },
                        vspan,
                    );
                    let value = nil(span, "#nil.or", vec![Expr::new(ExprKind::Var(name.clone()), nspan), lam]);
                    self.defaults.push(Stmt {
                        kind: StmtKind::Let { name: inner, rebindable: false, ty: Some(t.clone()), value },
                        span,
                    });
                    out.push(LambdaParam { name, ty: Some(Ty::opt(t)), span: nspan });
                    continue;
                }
                (None, Some(t)) if p.optional && !matches!(t, Ty::Option(_)) => Some(Ty::opt(t)),
                (_, t) => t,
            };
            out.push(LambdaParam { name, ty, span: nspan });
        }
        out
    }

    // ---------- types ----------

    /// A return type: `void` (a function that returns nothing) is allowed only here.
    fn ret_ty(&mut self, t: &a::TSType) -> Ty {
        match t {
            a::TSType::TSVoidKeyword(_) => Ty::void(),
            _ => self.ty(t),
        }
    }

    fn ty(&mut self, t: &a::TSType) -> Ty {
        let span = sp(t.span());
        match t {
            a::TSType::TSBooleanKeyword(_) => Ty::Bool,
            a::TSType::TSStringKeyword(_) => Ty::Str,
            // a TS number is a double: marmot's `float` (an `int` is a number that is an integer)
            a::TSType::TSNumberKeyword(_) => Ty::Float,
            a::TSType::TSAnyKeyword(_)
            | a::TSType::TSUnknownKeyword(_)
            | a::TSType::TSNeverKeyword(_)
            | a::TSType::TSObjectKeyword(_) => {
                self.err(
                    Diagnostic::new("MARMOT-E100", span, format!("the `{}` type does not exist", self.text(span)))
                        .ts("any and unknown switch type checking off or postpone it.")
                        .hint("Write the exact type. Unchecked JSON has the type Json.")
                        .fix("value: Json"),
                );
                Ty::Unknown
            }
            a::TSType::TSNullKeyword(_) | a::TSType::TSUndefinedKeyword(_) | a::TSType::TSVoidKeyword(_) => {
                self.err(
                    Diagnostic::new("MARMOT-E101", span, format!("the `{}` type alone does not exist", self.text(span)))
                        .ts("void or a bare null/undefined type.")
                        .hint("Write `T | null` or `T | undefined` for a value that may be missing; `void` is only a return type.")
                        .fix("string | undefined"),
                );
                Ty::Unknown
            }
            a::TSType::TSArrayType(arr) => Ty::arr(self.ty(&arr.element_type)),
            a::TSType::TSTypeOperatorType(op) if op.operator == a::TSTypeOperatorOperator::Readonly => {
                match &op.type_annotation {
                    a::TSType::TSArrayType(_) => self.ty(&op.type_annotation),
                    _ => {
                        self.err(Diagnostic::new("MARMOT-E110", span, "readonly goes only before an array type"));
                        Ty::Unknown
                    }
                }
            }
            a::TSType::TSParenthesizedType(p) => self.ty(&p.type_annotation),
            a::TSType::TSUnionType(u) => {
                let is_null = |t: &a::TSType| matches!(t, a::TSType::TSNullKeyword(_));
                let is_undef = |t: &a::TSType| matches!(t, a::TSType::TSUndefinedKeyword(_));
                let (nulls, undefs) = (u.types.iter().any(is_null), u.types.iter().any(is_undef));
                let rest: Vec<&a::TSType> = u.types.iter().filter(|t| !is_null(t) && !is_undef(t)).collect();
                if (nulls || undefs) && !rest.is_empty() {
                    let items: Vec<Ty> = rest.iter().map(|t| self.ty(t)).collect();
                    let inner = Ty::union(items);
                    if nulls && undefs {
                        // one way to be missing: `T | undefined` (what Map.get and a?: T give)
                        let mut e = Edit::new(span);
                        for (i, t) in rest.iter().enumerate() {
                            if i > 0 {
                                e = e.t(" | ");
                            }
                            e = e.s(sp(t.span()));
                        }
                        self.err(
                            Diagnostic::new("MARMOT-E101", span, "a type cannot be both `| null` and `| undefined`")
                                .ts("null and undefined are two different missing values.")
                                .hint("Pick one. `T | undefined` is what Map.get, find and optional properties give.")
                                .edit(e.t(" | undefined")),
                        );
                    }
                    return if nulls && !undefs { Ty::Null(Box::new(inner)) } else { Ty::opt(inner) };
                }
                let items: Vec<Ty> = u.types.iter().map(|t| self.ty(t)).collect();
                Ty::union(items)
            }
            a::TSType::TSLiteralType(l) => match &l.literal {
                a::TSLiteral::StringLiteral(s) => match s.value.as_str() {
                    Some(v) => Ty::lit(v),
                    None => {
                        self.err(Diagnostic::new(
                            "MARMOT-E213",
                            span,
                            "strings with unpaired surrogates are not supported",
                        ));
                        Ty::Unknown
                    }
                },
                _ => {
                    self.err(
                        Diagnostic::new("MARMOT-E110", span, "literal types other than strings are not supported")
                            .hint("Literal types are strings only (\"A\" | \"B\").")
                            .fix("type Mode = \"on\" | \"off\";"),
                    );
                    Ty::Unknown
                }
            },
            a::TSType::TSTypeLiteral(lit) => self.members(&lit.members),
            a::TSType::TSTypeReference(r) => {
                let name = match &r.type_name {
                    a::TSTypeName::IdentifierReference(id) => id.name.as_str().to_string(),
                    _ => {
                        self.err(Diagnostic::new("MARMOT-E110", span, "dotted type names are not supported"));
                        return Ty::Unknown;
                    }
                };
                let args: Vec<Ty> = match &r.type_arguments {
                    Some(ta) => ta.params.iter().map(|t| self.ty(t)).collect(),
                    None => Vec::new(),
                };
                self.named_ty(&name, args, span)
            }
            // `(x: A, y: B) => R`
            a::TSType::TSFunctionType(ft) => {
                if ft.type_parameters.is_some() {
                    self.generics(span);
                }
                if ft.params.rest.is_some() {
                    self.err(
                        Diagnostic::new("MARMOT-E113", span, "rest parameters (...args) are not supported")
                            .hint("Take an array parameter.")
                            .fix("(items: string[]) => void"),
                    );
                }
                let mut ps = Vec::new();
                for p in &ft.params.items {
                    let pspan = sp(p.span);
                    if p.optional {
                        self.err(
                            Diagnostic::new("MARMOT-E113", pspan, "optional parameters in a function type are not supported")
                                .ts("A caller may leave the parameter out.")
                                .hint("A function value is always called with all its arguments. Take `T | undefined` and pass undefined.")
                                .fix("(x: T | undefined) => R"),
                        );
                    }
                    match &p.type_annotation {
                        Some(t) => ps.push(self.ty(&t.type_annotation)),
                        None => {
                            self.err(Diagnostic::new(
                                "MARMOT-E211",
                                pspan,
                                "a parameter of a function type has no type",
                            ));
                            ps.push(Ty::Unknown);
                        }
                    }
                }
                let r = self.ret_ty(&ft.return_type.type_annotation);
                Ty::fun(ps, r)
            }
            // `[A, B]`: a record with fields `0`, `1` (TS arrays of fixed length)
            a::TSType::TSTupleType(tt) => {
                let mut items = Vec::new();
                for el in &tt.element_types {
                    match el.as_ts_type() {
                        Some(t) => items.push(self.ty(t)),
                        None => {
                            self.err(unsupported(sp(el.span()), "optional, rest and named tuple elements"));
                            items.push(Ty::Unknown);
                        }
                    }
                }
                if items.is_empty() {
                    self.err(unsupported(span, "the empty tuple type"));
                    return Ty::Unknown;
                }
                Ty::tuple(items)
            }
            a::TSType::TSIntersectionType(_) => {
                self.err(
                    Diagnostic::new("MARMOT-E110", span, "intersection types (A & B) do not exist")
                        .hint("Write a new record type with all the fields.")
                        .fix("type Both = { a: int; b: int };"),
                );
                Ty::Unknown
            }
            _ => {
                self.err(
                    Diagnostic::new("MARMOT-E110", span, format!("unsupported type syntax: {}", self.text(span)))
                        .ts("Types are computed with conditional, mapped, keyof, typeof and indexed access types.")
                        .hint("Types are int, float, decimal, boolean, string, literals, arrays, Map, records, unions, Option, Result and Json.")
                        .fix("Write the shape you need directly as a record or a union."),
                );
                Ty::Unknown
            }
        }
    }

    /// The record type of `{ a: T; b?: U }` members (a type literal or an interface body).
    fn members(&mut self, members: &[a::TSSignature]) -> Ty {
        let mut fields: Vec<(String, Ty)> = Vec::new();
        for m in members {
            match m {
                a::TSSignature::TSPropertySignature(p) => {
                    let fspan = sp(p.span);
                    let Some(name) = self.prop_key(&p.key) else { continue };
                    let ty = match &p.type_annotation {
                        Some(t) => self.ty(&t.type_annotation),
                        None => {
                            self.err(Diagnostic::new("MARMOT-E211", fspan, format!("property `{name}` has no type")));
                            Ty::Unknown
                        }
                    };
                    if fields.iter().any(|(n, _)| *n == name) {
                        self.err(Diagnostic::new("MARMOT-E214", fspan, format!("property `{name}` is declared twice")));
                        continue;
                    }
                    // `a?: T`: may be left out of a literal (undefined)
                    let ty = if p.optional && !matches!(ty, Ty::Option(_)) { Ty::opt(ty) } else { ty };
                    fields.push((name, ty));
                }
                other => self.err(
                    Diagnostic::new(
                        "MARMOT-E110",
                        sp(other.span()),
                        "record types contain only `name: type` properties",
                    )
                    .ts("Methods and index signatures ([k: string]: T).")
                    .hint("A collection with open-ended keys is a Map<string, T>.")
                    .fix("Map<string, int>"),
                ),
            }
        }
        Ty::record(fields)
    }

    fn named_ty(&mut self, name: &str, args: Vec<Ty>, span: Span) -> Ty {
        if self.tparams.iter().any(|p| p == name) {
            if !args.is_empty() {
                self.err(Diagnostic::new(
                    "MARMOT-E212",
                    span,
                    format!("type parameter `{name}` cannot take type arguments"),
                ));
            }
            return Ty::Param(name.to_string());
        }
        let want = |n: usize| n;
        let arity = match name {
            // `Promise<T>` (an async result) is T: I/O is synchronous
            "Promise" if args.len() == 1 => {
                let mut d = Diagnostic::new("MARMOT-E109", span, "marmot is TS syntax but has no Promise")
                    .ts("An async function returns a Promise<T> that is awaited later.")
                    .hint("I/O is synchronous: the function returns T itself.");
                let text = self.text(span).to_string();
                if let Some(inner) = text.strip_prefix("Promise<").and_then(|x| x.strip_suffix('>')) {
                    d = d.edit(Edit::new(span).t(inner.trim()));
                }
                self.err(d);
                return args.into_iter().next().unwrap_or(Ty::Unknown);
            }
            "Option" | "Array" | "ReadonlyArray" | "Table" => want(1),
            "Result" | "Map" | "ReadonlyMap" | "Worker" => want(2),
            "Set" | "ReadonlySet" => want(1),
            "Record" | "Partial" | "Required" | "Pick" | "Omit" | "Readonly" | "Promise" => {
                self.err(
                    Diagnostic::new("MARMOT-E110", span, format!("the `{name}<...>` type does not exist"))
                        .hint("A collection with open-ended keys is a Map<K, V>; a value with a fixed shape is a record type.")
                        .fix("Map<string, int>"),
                );
                return Ty::Unknown;
            }
            _ => 0,
        };
        if arity == 0 && !args.is_empty() {
            if matches!(name, "int" | "float" | "decimal" | "RegExp") || Cap::from_name(name).is_some() {
                self.err(Diagnostic::new("MARMOT-E212", span, format!("`{name}` takes no type arguments")));
                return Ty::Unknown;
            }
            // a generic user alias; the checker verifies the name and the count
            return Ty::App(name.to_string(), args);
        }
        if args.len() != arity {
            {
                self.err(Diagnostic::new("MARMOT-E212", span, format!("`{name}` needs {arity} type arguments")));
            }
            return Ty::Unknown;
        }
        let mut it = args.into_iter();
        let mut next = || it.next().unwrap_or(Ty::Unknown);
        match name {
            "int" => Ty::Int,
            "float" => Ty::Float,
            "decimal" => Ty::Decimal,
            "RegExp" => Ty::Regex,
            "Option" => Ty::opt(next()),
            "Array" | "ReadonlyArray" => Ty::arr(next()),
            "Table" => Ty::Table(Box::new(next())),
            "Result" => {
                let t = next();
                Ty::res(t, next())
            }
            "Map" | "ReadonlyMap" => {
                let k = next();
                Ty::map(k, next())
            }
            "Set" | "ReadonlySet" => Ty::map(next(), Ty::Never),
            "Worker" => {
                let a = next();
                Ty::Worker(Box::new(a), Box::new(next()))
            }
            n => match Cap::from_name(n) {
                Some(c) => Ty::Cap(c),
                None => Ty::named(n),
            },
        }
    }

    fn prop_key(&mut self, k: &a::PropertyKey) -> Option<String> {
        match k {
            a::PropertyKey::StaticIdentifier(id) => Some(id.name.as_str().to_string()),
            a::PropertyKey::StringLiteral(s) => s.value.as_str().map(|v| v.to_string()),
            other => {
                self.err(
                    Diagnostic::new("MARMOT-E114", sp(other.span()), "computed property names are not supported")
                        .hint("A collection with open-ended keys is a Map.")
                        .fix("map.set(m, key, value)"),
                );
                None
            }
        }
    }

    // ---------- statements ----------

    fn block(&mut self, stmts: &[Statement]) -> Block {
        let mut out = Vec::new();
        for s in stmts {
            self.stmt(s, &mut out);
        }
        out
    }

    fn body(&mut self, s: &Statement) -> Block {
        match s {
            Statement::BlockStatement(b) => self.block(&b.body),
            other => {
                let mut out = Vec::new();
                self.stmt(other, &mut out);
                out
            }
        }
    }

    fn stmt(&mut self, s: &Statement, out: &mut Block) {
        let span = sp(s.span());
        let push = |out: &mut Block, kind: StmtKind| out.push(Stmt { kind, span });
        match s {
            Statement::VariableDeclaration(v) => self.var_decl(v, out),
            Statement::ExpressionStatement(es) => self.expr_stmt(&es.expression, span, out),
            Statement::IfStatement(i) => {
                let cond = self.expr(&i.test);
                let then = self.body(&i.consequent);
                let els = i.alternate.as_ref().map(|e| self.body(e));
                push(out, StmtKind::If { cond, then, els });
            }
            Statement::SwitchStatement(sw) => {
                let kind = self.switch(sw);
                push(out, kind);
            }
            Statement::ForOfStatement(f) => {
                if f.r#await {
                    self.err(Diagnostic::new("MARMOT-E109", span, "`for await` does not exist"));
                }
                let pat = self.for_of_pat(&f.left);
                let prefix = std::mem::take(&mut self.loop_prefix);
                let iter = self.expr(&f.right);
                let mut body = prefix;
                body.extend(self.body(&f.body));
                if let Some(pat) = pat {
                    push(out, StmtKind::ForOf { pat, iter, body });
                }
            }
            Statement::ForStatement(f) => {
                if let Some(kind) = self.for_range(f, span) {
                    push(out, kind);
                }
            }
            Statement::ForInStatement(_) => self.err(
                Diagnostic::new("MARMOT-E402", span, "`for...in` does not exist")
                    .ts("for (const key in obj) loops over object keys.")
                    .hint("Loop over a Map with for (const [k, v] of m) and over an array with for (const x of items).")
                    .fix("for (const key of map.keys(m)) { ... }"),
            ),
            Statement::WhileStatement(w) => {
                let cond = self.expr(&w.test);
                let body = self.body(&w.body);
                push(out, StmtKind::While { cond, body, do_while: false });
            }
            Statement::DoWhileStatement(w) => {
                let body = self.body(&w.body);
                let cond = self.expr(&w.test);
                push(out, StmtKind::While { cond, body, do_while: true });
            }
            Statement::ReturnStatement(r) => match &r.argument {
                Some(e) => {
                    let e = self.value_of(e, out);
                    push(out, StmtKind::Return(e));
                }
                // `return;` returns undefined (a `void` function)
                None => push(out, StmtKind::Return(nil(span, "#nil.undefined", Vec::new()))),
            },
            Statement::BreakStatement(b) => {
                if b.label.is_some() {
                    self.err(Diagnostic::new("MARMOT-E114", span, "labeled `break` is not supported"));
                }
                push(out, StmtKind::Break);
            }
            Statement::ContinueStatement(c) => {
                if c.label.is_some() {
                    self.err(Diagnostic::new("MARMOT-E114", span, "labeled `continue` is not supported"));
                }
                push(out, StmtKind::Continue);
            }
            Statement::ThrowStatement(t) => {
                let v = self.expr(&t.argument);
                push(out, StmtKind::Throw(v));
            }
            Statement::TryStatement(t) => self.try_stmt(t, span, out),
            Statement::BlockStatement(b) => self.err(
                Diagnostic::new("MARMOT-E114", sp(b.span), "standalone blocks { } are not supported")
                    .hint("Blocks belong only to if, for, switch and function bodies.")
                    .fix("Remove the braces or split the code into a function."),
            ),
            Statement::EmptyStatement(_) => {}
            Statement::LabeledStatement(_) => self.err(unsupported(span, "a label (label:)")),
            Statement::WithStatement(_) => self.err(unsupported(span, "with")),
            Statement::DebuggerStatement(_) => self.err(unsupported(span, "debugger")),
            Statement::FunctionDeclaration(f) if self.outer_fn.is_some() && self.this == This::Outside => {
                if let Some(def) = self.function(f, false) {
                    let local = def.name.clone();
                    self.hoist(def);
                    push(out, StmtKind::Expr(nil(span, FN_DECL, vec![Expr::new(ExprKind::Str(local), span)])));
                }
            }
            Statement::FunctionDeclaration(_) => self.err(
                Diagnostic::new("MARMOT-E113", span, "functions cannot be declared here")
                    .hint("Functions go at module top level or directly inside a top-level function.")
                    .fix("Move this function to module top level."),
            ),
            Statement::ClassDeclaration(_) => self.err(
                Diagnostic::new("MARMOT-E119", span, "classes go only at module top level")
                    .fix("Move this class to module top level."),
            ),
            Statement::TSInterfaceDeclaration(_) => self.err(
                Diagnostic::new("MARMOT-E114", span, "interfaces go only at module top level")
                    .fix("Write a type alias at module top level."),
            ),
            Statement::TSTypeAliasDeclaration(_) => self.err(
                Diagnostic::new("MARMOT-E114", span, "type declarations go only at module top level")
                    .fix("Move this type to module top level."),
            ),
            _ => self.err(unsupported(span, "this statement")),
        }
    }

    fn var_decl(&mut self, v: &a::VariableDeclaration, out: &mut Block) {
        let rebindable = match v.kind {
            a::VariableDeclarationKind::Const => false,
            a::VariableDeclarationKind::Let => true,
            a::VariableDeclarationKind::Var => {
                self.err(
                    Diagnostic::new("MARMOT-E112", sp(v.span), "`var` does not exist in marmot")
                        .ts("var is visible in the whole function.")
                        .hint("Use const for a value that never changes, let for one that is reassigned.")
                        .edit(Edit::new(Span::new(v.span.start, v.span.start + 3)).t("let")),
                );
                true
            }
            _ => {
                self.err(unsupported(sp(v.span), "using"));
                return;
            }
        };
        for d in &v.declarations {
            // `const f = (x: T): R => …` inside a function: a hoisted function
            if let (
                Some(a::Expression::ArrowFunctionExpression(f)),
                a::BindingPattern::BindingIdentifier(id),
                false,
                true,
            ) = (&d.init, &d.id, rebindable, self.outer_fn.is_some() && self.this == This::Outside)
            {
                if f.type_parameters.is_none() {
                    let name = id.name.as_str().to_string();
                    self.check_binding_name(&name, sp(id.span));
                    let ty = d.type_annotation.as_ref().map(|t| self.ty(&t.type_annotation));
                    let value = self.lambda(f);
                    out.push(Stmt { kind: StmtKind::Let { name, rebindable, ty, value }, span: sp(d.span) });
                    continue;
                }
                let name = id.name.as_str().to_string();
                self.check_binding_name(&name, sp(id.span));
                let def = self.arrow_fn(name, f, false, sp(d.span));
                self.hoist(def);
                continue;
            }
            // `const { a, b } = e;` / `const [x, y] = e;`
            if !matches!(d.id, a::BindingPattern::BindingIdentifier(_)) {
                let ty = d.type_annotation.as_ref().map(|t| self.ty(&t.type_annotation));
                match &d.init {
                    Some(init) => {
                        let value = self.expr(init);
                        self.destructure(&d.id, value, rebindable, ty, sp(d.span), out);
                    }
                    None => self.err(Diagnostic::new("MARMOT-E101", sp(d.span), "destructuring without a value")),
                }
                continue;
            }
            let Some((name, nspan)) = self.binding_name(&d.id) else { continue };
            self.check_binding_name(&name, nspan);
            let ty = d.type_annotation.as_ref().map(|t| self.ty(&t.type_annotation));
            let Some(init) = &d.init else {
                self.err(
                    Diagnostic::new("MARMOT-E101", sp(d.span), format!("`{name}` has no initial value"))
                        .ts("let x; starts as undefined.")
                        .hint("Give every variable a value when it is declared.")
                        .fix(format!("let {name} = 0;")),
                );
                continue;
            };
            let value = self.value_of(init, out);
            out.push(Stmt { kind: StmtKind::Let { name, rebindable, ty, value }, span: sp(d.span) });
        }
    }

    /// The value of `e` where statements may go before it (a `return`, an initializer, an
    /// arrow function's body): `x++` is `const #old = x; x = x + 1;` and then `#old`, `++x`
    /// is `x = x + 1;` and then `x`, and `x += v` is `x = x + v;` and then `x`, as TS
    /// evaluates them.
    fn value_of(&mut self, e: &a::Expression, out: &mut Block) -> Expr {
        match e.without_parentheses() {
            a::Expression::UpdateExpression(u) => {
                let a::SimpleAssignmentTarget::AssignmentTargetIdentifier(id) = &u.argument else {
                    return self.expr(e);
                };
                let span = sp(u.span);
                let name = id.name.as_str().to_string();
                let var = |n: &str| Expr::new(ExprKind::Var(n.to_string()), span);
                let mut result = var(&name);
                if !u.prefix {
                    let old = format!("#old{}", span.start);
                    out.push(Stmt {
                        kind: StmtKind::Let { name: old.clone(), rebindable: false, ty: None, value: var(&name) },
                        span,
                    });
                    result = var(&old);
                }
                let op = if u.operator == UpdateOperator::Increment { BinOp::Add } else { BinOp::Sub };
                let target = Target::Var(name, sp(id.span));
                if let Some(st) = self.assign_to(target, Some(CompOp::Bin(op)), Expr::new(ExprKind::Int(1), span), span)
                {
                    out.push(st);
                }
                result
            }
            a::Expression::AssignmentExpression(asg)
                if matches!(&asg.left, a::AssignmentTarget::AssignmentTargetIdentifier(_)) =>
            {
                let a::AssignmentTarget::AssignmentTargetIdentifier(id) = &asg.left else { return self.expr(e) };
                let span = sp(asg.span);
                let name = id.name.as_str().to_string();
                self.expr_stmt(e.without_parentheses(), span, out);
                Expr::new(ExprKind::Var(name), sp(id.span))
            }
            _ => self.expr(e),
        }
    }

    fn expr_stmt(&mut self, e: &a::Expression, span: Span, out: &mut Block) {
        match e {
            // `[a, b] = [b, a]`: every value is read first, then assigned
            a::Expression::AssignmentExpression(asg)
                if asg.operator == AssignmentOperator::Assign
                    && matches!(&asg.left, a::AssignmentTarget::ArrayAssignmentTarget(t)
                        if t.rest.is_none()
                            && matches!(&asg.right, a::Expression::ArrayExpression(r) if r.elements.len() == t.elements.len())) =>
            {
                let (a::AssignmentTarget::ArrayAssignmentTarget(t), a::Expression::ArrayExpression(r)) =
                    (&asg.left, &asg.right)
                else {
                    return;
                };
                let mut temps = Vec::new();
                for el in &r.elements {
                    let Some(x) = el.as_expression() else {
                        self.err(unsupported(sp(el.span()), "this element"));
                        return;
                    };
                    let tmp = format!("#d{}", self.chain_n);
                    self.chain_n += 1;
                    let value = self.expr(x);
                    out.push(Stmt {
                        kind: StmtKind::Let { name: tmp.clone(), rebindable: false, ty: None, value },
                        span,
                    });
                    temps.push(tmp);
                }
                for (el, tmp) in t.elements.iter().zip(temps) {
                    let Some(target) = el.as_assignment_target() else {
                        self.err(unsupported(sp(el.span()), "this assignment target"));
                        continue;
                    };
                    let Some(target) = self.assign_target(target) else { continue };
                    if let Some(st) = self.assign_to(target, None, Expr::new(ExprKind::Var(tmp), span), span) {
                        out.push(st);
                    }
                }
            }
            a::Expression::AssignmentExpression(asg) => {
                let Some(target) = self.assign_target(&asg.left) else {
                    // `q.p.x = v`: one level up, `q.p = { ...q.p, x: v }` (repeat for deeper paths)
                    if let (AssignmentOperator::Assign, a::AssignmentTarget::StaticMemberExpression(m)) =
                        (asg.operator, &asg.left)
                    {
                        if let a::Expression::StaticMemberExpression(inner) = &m.object {
                            let left = sp(asg.left.span());
                            let outer = sp(inner.span);
                            if let Some(d) = self.diags.last_mut().filter(|d| d.code == "MARMOT-E106" && d.span == left)
                            {
                                let e = Edit::new(sp(asg.span))
                                    .s(outer)
                                    .t(" = { ...")
                                    .s(outer)
                                    .t(format!(", {}: ", m.property.name))
                                    .s(sp(asg.right.span()))
                                    .t(" }")
                                    .changing_ts("it builds a new inner record, so other places holding the old one no longer change (as always in marmot)");
                                d.edit = Some(e);
                            }
                        }
                    }
                    return;
                };
                let rhs = self.expr(&asg.right);
                let op = match asg.operator {
                    AssignmentOperator::Assign => None,
                    AssignmentOperator::Addition => Some(CompOp::Bin(BinOp::Add)),
                    AssignmentOperator::Subtraction => Some(CompOp::Bin(BinOp::Sub)),
                    AssignmentOperator::Multiplication => Some(CompOp::Bin(BinOp::Mul)),
                    AssignmentOperator::Remainder => Some(CompOp::Bin(BinOp::Rem)),
                    AssignmentOperator::Division => Some(CompOp::Bin(BinOp::Div)),
                    AssignmentOperator::LogicalAnd => Some(CompOp::Bin(BinOp::And)),
                    AssignmentOperator::LogicalOr => Some(CompOp::Bin(BinOp::Or)),
                    AssignmentOperator::LogicalNullish => Some(CompOp::Nullish),
                    AssignmentOperator::Exponential => Some(CompOp::Std("Math.pow")),
                    AssignmentOperator::BitwiseAnd => Some(CompOp::Std("#bit.and")),
                    AssignmentOperator::BitwiseOR => Some(CompOp::Std("#bit.or")),
                    AssignmentOperator::BitwiseXOR => Some(CompOp::Std("#bit.xor")),
                    AssignmentOperator::ShiftLeft => Some(CompOp::Std("#bit.shl")),
                    AssignmentOperator::ShiftRight => Some(CompOp::Std("#bit.shr")),
                    AssignmentOperator::ShiftRightZeroFill => Some(CompOp::Std("#bit.ushr")),
                };
                if let Some(st) = self.assign_to(target, op, rhs, span) {
                    out.push(st);
                }
            }
            a::Expression::UpdateExpression(u) => {
                let Some(target) = self.simple_target(&u.argument) else { return };
                let op = if u.operator == UpdateOperator::Increment { BinOp::Add } else { BinOp::Sub };
                if let Some(st) = self.assign_to(target, Some(CompOp::Bin(op)), Expr::new(ExprKind::Int(1), span), span)
                {
                    out.push(st);
                }
            }
            other => {
                let e = self.expr(other);
                out.push(Stmt { kind: StmtKind::Expr(e), span });
            }
        }
    }

    fn mutation_diag(&self, span: Span) -> Diagnostic {
        Diagnostic::new("MARMOT-E106", span, "this value cannot be changed here")
            .ts("obj.field = x; and arr[i] = x; change the value in place.")
            .hint("Build a new, changed value. A local variable can be rebound with let.")
            .fix("const updated = { ...note, title: \"new title\" };")
    }

    /// `name = v` / `name op= v`, or a change in place of a local: `p.f = v` becomes
    /// `p = { ...p, f: v }` and `xs[i] = v` becomes `xs = #arr.assign(xs, i, v)`, marked as
    /// mutations (the checker allows them on locals only; `mutation.rs` keeps them TS-equal).
    fn assign_to(&mut self, target: Target, op: Option<CompOp>, rhs: Expr, span: Span) -> Option<Stmt> {
        let var = |n: &str, at: Span| Expr::new(ExprKind::Var(n.to_string()), at);
        let with_op = |old: Expr, rhs: Expr| {
            // the old value is not written out (`x += v`): its span covers the statement, so
            // the checker does not offer edits built from the operands' source
            let old = Expr { span, ..old };
            match op {
                None => rhs,
                Some(CompOp::Bin(op)) => Expr::new(ExprKind::Binary(op, Box::new(old), Box::new(rhs)), span),
                Some(CompOp::Std(f)) => nil(span, f, vec![old, rhs]),
                // `x ??= v` is `x = x ?? v`
                Some(CompOp::Nullish) => {
                    let rspan = rhs.span;
                    let lam = Expr::new(
                        ExprKind::Lambda { params: Vec::new(), ret: None, body: LambdaBody::Expr(Box::new(rhs)) },
                        rspan,
                    );
                    nil(span, "#nil.or", vec![old, lam])
                }
            }
        };
        let (name, value, mutation) = match target {
            Target::Var(name, at) => {
                let value = with_op(var(&name, at), rhs);
                (name, value, false)
            }
            Target::Field(root, at, field) => {
                let old = Expr::new(ExprKind::Field(Box::new(var(&root, at)), field.clone()), span);
                let value = with_op(old, rhs);
                let rec = ExprKind::Record(vec![RecField::Spread(var(&root, at)), RecField::Field(field, value)]);
                (root, Expr::new(rec, span), true)
            }
            Target::Index(root, at, index) => {
                if op.is_some() {
                    self.err(
                        Diagnostic::new("MARMOT-E106", span, "`xs[i] += …` and `xs[i]++` are not supported")
                            .ts("If xs[i] is undefined, NaN is stored.")
                            .hint("Reading xs[i] gives an Option. Unwrap the value you read and store it with xs[i] = newValue;.")
                            .fix("xs[i] = unwrapOr(xs[i], 0) + 1;"),
                    );
                    return None;
                }
                let call = ExprKind::StdCall {
                    name: "#arr.assign".into(),
                    args: vec![var(&root, at), index, rhs],
                    targs: Vec::new(),
                };
                (root, Expr::new(call, span), true)
            }
        };
        Some(Stmt { kind: StmtKind::Assign { name, value, mutation }, span })
    }

    /// `p.f` / `xs[i]` on a plain name; deeper paths are refused with the one-level rewrite.
    fn member_target(
        &mut self,
        object: &a::Expression,
        field: Option<&str>,
        index: Option<&a::Expression>,
        span: Span,
    ) -> Option<Target> {
        match object {
            a::Expression::Identifier(id) => {
                let (root, at) = (id.name.as_str().to_string(), sp(id.span));
                match (field, index) {
                    (Some(f), _) => Some(Target::Field(root, at, f.to_string())),
                    (_, Some(i)) => Some(Target::Index(root, at, self.expr(i))),
                    _ => None,
                }
            }
            a::Expression::StaticMemberExpression(inner) if field.is_some() => {
                let outer = self.text(sp(inner.span)).to_string();
                let f = field.unwrap_or_default();
                self.err(
                    Diagnostic::new(
                        "MARMOT-E106",
                        span,
                        format!("cannot change a value two levels down (`{outer}.{f} = …`)"),
                    )
                    .ts("Changes the inner object in place (everything else holding that object changes too).")
                    .hint("Change one level at a time: set the outer field to a changed copy of the inner record.")
                    .fix(format!("{outer} = {{ ...{outer}, {f}: … }};")),
                );
                None
            }
            _ => {
                let d = self.mutation_diag(span);
                self.err(d);
                None
            }
        }
    }

    fn assign_target(&mut self, t: &a::AssignmentTarget) -> Option<Target> {
        match t {
            a::AssignmentTarget::AssignmentTargetIdentifier(id) => {
                Some(Target::Var(id.name.as_str().to_string(), sp(id.span)))
            }
            a::AssignmentTarget::StaticMemberExpression(m)
                if matches!(m.object, a::Expression::ThisExpression(_)) && self.this != This::Outside =>
            {
                let d = if self.this == This::Method {
                    Diagnostic::new("MARMOT-E106", sp(t.span()), "class fields are read-only")
                        .ts("A method changes a field in place with this.a = x;.")
                        .hint("Return the changed value as a new instance.")
                        .fix("return new Counter(this.count + 1);")
                } else {
                    Diagnostic::new(
                        "MARMOT-E119",
                        sp(t.span()),
                        "`this.field = value;` may appear only at the top level of the constructor body, once per field",
                    )
                    .hint("If the value depends on a condition, set it once with a conditional expression.")
                    .fix("this.label = ok ? \"yes\" : \"no\";")
                };
                self.err(d);
                None
            }
            a::AssignmentTarget::StaticMemberExpression(m) => {
                self.member_target(&m.object, Some(m.property.name.as_str()), None, sp(t.span()))
            }
            a::AssignmentTarget::ComputedMemberExpression(m) => {
                self.member_target(&m.object, None, Some(&m.expression), sp(t.span()))
            }
            a::AssignmentTarget::PrivateFieldExpression(_) => {
                let d = self.mutation_diag(sp(t.span()));
                self.err(d);
                None
            }
            other => {
                self.err(unsupported(sp(other.span()), "this assignment target"));
                None
            }
        }
    }

    fn simple_target(&mut self, t: &a::SimpleAssignmentTarget) -> Option<Target> {
        match t {
            a::SimpleAssignmentTarget::AssignmentTargetIdentifier(id) => {
                Some(Target::Var(id.name.as_str().to_string(), sp(id.span)))
            }
            a::SimpleAssignmentTarget::StaticMemberExpression(m)
                if !matches!(m.object, a::Expression::ThisExpression(_)) =>
            {
                self.member_target(&m.object, Some(m.property.name.as_str()), None, sp(t.span()))
            }
            a::SimpleAssignmentTarget::ComputedMemberExpression(m) => {
                self.member_target(&m.object, None, Some(&m.expression), sp(t.span()))
            }
            other => {
                let d = self.mutation_diag(sp(other.span()));
                self.err(d);
                None
            }
        }
    }

    /// `pat = value` as `const` statements: `const #d0 = value; const a = #d0.a; …` (array
    /// patterns read `#d0[i]`; `{ a = 1 }` reads `#d0.a ?? 1`).
    fn destructure(
        &mut self,
        pat: &a::BindingPattern,
        value: Expr,
        rebindable: bool,
        ty: Option<Ty>,
        span: Span,
        out: &mut Block,
    ) {
        let let_ = |name: String, ty: Option<Ty>, value: Expr, rebindable: bool| Stmt {
            kind: StmtKind::Let { name, rebindable, ty, value },
            span,
        };
        match pat {
            a::BindingPattern::BindingIdentifier(id) => {
                let name = id.name.as_str().to_string();
                self.check_binding_name(&name, sp(id.span));
                out.push(let_(name, ty, value, rebindable));
            }
            a::BindingPattern::AssignmentPattern(ap) => {
                let d = self.expr(&ap.right);
                let dspan = d.span;
                let lam = Expr::new(
                    ExprKind::Lambda { params: Vec::new(), ret: None, body: LambdaBody::Expr(Box::new(d)) },
                    dspan,
                );
                let v = nil(value.span, "#nil.or", vec![value, lam]);
                self.destructure(&ap.left, v, rebindable, ty, span, out);
            }
            a::BindingPattern::ObjectPattern(op) => {
                if let Some(r) = &op.rest {
                    self.err(unsupported(sp(r.span), "a rest element in destructuring"));
                }
                let tmp = format!("#d{}", self.chain_n);
                self.chain_n += 1;
                let vspan = value.span;
                out.push(let_(tmp.clone(), ty, value, false));
                for p in &op.properties {
                    let Some(key) = self.prop_key(&p.key) else { continue };
                    let field = Expr::new(
                        ExprKind::Field(Box::new(Expr::new(ExprKind::Var(tmp.clone()), vspan)), key),
                        sp(p.span),
                    );
                    self.destructure(&p.value, field, rebindable, None, span, out);
                }
            }
            a::BindingPattern::ArrayPattern(ap) => {
                if let Some(r) = &ap.rest {
                    self.err(unsupported(sp(r.span), "a rest element in destructuring"));
                }
                let tmp = format!("#d{}", self.chain_n);
                self.chain_n += 1;
                let vspan = value.span;
                out.push(let_(tmp.clone(), ty, value, false));
                for (i, el) in ap.elements.iter().enumerate() {
                    let Some(p) = el.as_binding_pattern() else { continue };
                    let at = sp(p.span());
                    let item = Expr::new(
                        ExprKind::Index(
                            Box::new(Expr::new(ExprKind::Var(tmp.clone()), vspan)),
                            Box::new(Expr::new(ExprKind::Int(i as i64), at)),
                        ),
                        at,
                    );
                    self.destructure(p, item, rebindable, None, span, out);
                }
            }
        }
    }

    fn for_of_pat(&mut self, left: &a::ForStatementLeft) -> Option<ForPat> {
        let a::ForStatementLeft::VariableDeclaration(v) = left else {
            self.err(unsupported(sp(left.span()), "a for...of variable without a declaration"));
            return None;
        };
        if v.kind != a::VariableDeclarationKind::Const {
            self.err(
                Diagnostic::new("MARMOT-E403", sp(v.span), "a for...of variable must be const")
                    .hint("Loop variables are not rebound.")
                    .fix("for (const item of items) { ... }"),
            );
        }
        let d = v.declarations.first()?;
        match &d.id {
            a::BindingPattern::BindingIdentifier(id) => {
                let name = id.name.as_str().to_string();
                self.check_binding_name(&name, sp(id.span));
                Some(ForPat::One(name))
            }
            a::BindingPattern::ArrayPattern(ap) if ap.rest.is_none() && ap.elements.len() == 2 => {
                let mut names = Vec::new();
                for el in ap.elements.iter() {
                    match el {
                        a::ArrayPatternElement::BindingIdentifier(id) => names.push(id.name.as_str().to_string()),
                        _ => {
                            self.err(unsupported(sp(ap.span), "this destructuring"));
                            return None;
                        }
                    }
                }
                Some(ForPat::Pair(names[0].clone(), names[1].clone()))
            }
            other => {
                // `for (const { a, b } of xs)`: one value, unpacked at the top of the body
                let tmp = format!("#d{}", self.chain_n);
                self.chain_n += 1;
                let at = sp(other.span());
                let mut prefix = Vec::new();
                self.destructure(other, Expr::new(ExprKind::Var(tmp.clone()), at), false, None, at, &mut prefix);
                self.loop_prefix = prefix;
                Some(ForPat::One(tmp))
            }
        }
    }

    fn for_range(&mut self, f: &a::ForStatement, span: Span) -> Option<StmtKind> {
        let bad = |l: &mut Self| {
            l.err(
                Diagnostic::new("MARMOT-E402", span, "this for loop form is not supported (every loop must end)")
                    .ts("for (init; condition; update) takes any expressions.")
                    .hint("Only for (let i = start; i < end; i++) and for...of.")
                    .fix("for (let i = 0; i < n; i++) { ... }  or  for (const i of range(0, n)) { ... }"),
            );
            None
        };
        let Some(a::ForStatementInit::VariableDeclaration(init)) = &f.init else { return bad(self) };
        if init.kind != a::VariableDeclarationKind::Let || init.declarations.len() != 1 {
            return bad(self);
        }
        let d = &init.declarations[0];
        let a::BindingPattern::BindingIdentifier(id) = &d.id else { return bad(self) };
        let var = id.name.as_str().to_string();
        let Some(start) = &d.init else { return bad(self) };
        let Some(a::Expression::BinaryExpression(test)) = &f.test else { return bad(self) };
        if test.operator != BinaryOperator::LessThan {
            return bad(self);
        }
        let a::Expression::Identifier(tl) = &test.left else { return bad(self) };
        if tl.name.as_str() != var {
            return bad(self);
        }
        let upd_ok = match &f.update {
            Some(a::Expression::UpdateExpression(u)) => {
                u.operator == UpdateOperator::Increment
                    && matches!(&u.argument, a::SimpleAssignmentTarget::AssignmentTargetIdentifier(i) if i.name.as_str() == var)
            }
            Some(a::Expression::AssignmentExpression(asg)) => {
                asg.operator == AssignmentOperator::Addition
                    && matches!(&asg.left, a::AssignmentTarget::AssignmentTargetIdentifier(i) if i.name.as_str() == var)
                    && matches!(&asg.right, a::Expression::NumericLiteral(n) if n.value == 1.0)
            }
            _ => false,
        };
        if !upd_ok {
            return bad(self);
        }
        if let Some(t) = &d.type_annotation {
            let ty = self.ty(&t.type_annotation);
            if ty != Ty::Int && ty != Ty::Unknown {
                self.err(
                    Diagnostic::new("MARMOT-E201", sp(t.span), "the loop variable is an int")
                        .fix(format!("let {var} = 0")),
                );
            }
        }
        self.check_binding_name(&var, sp(id.span));
        let start = self.expr(start);
        let end = self.expr(&test.right);
        let body = self.body(&f.body);
        Some(StmtKind::ForRange { var, start, end, body })
    }

    fn switch(&mut self, sw: &a::SwitchStatement) -> StmtKind {
        let on = self.expr(&sw.discriminant);
        let mut cases: Vec<Case> = Vec::new();
        let mut default: Option<Block> = None;
        let mut pending: Vec<(String, Span)> = Vec::new();
        let mut pending_default = false;
        let n = sw.cases.len();
        for (i, c) in sw.cases.iter().enumerate() {
            let cspan = sp(c.span);
            match &c.test {
                Some(a::Expression::StringLiteral(s)) => match s.value.as_str() {
                    Some(v) => pending.push((v.to_string(), sp(s.span))),
                    None => self.err(Diagnostic::new("MARMOT-E213", sp(s.span), "string with an unpaired surrogate")),
                },
                Some(a::Expression::NumericLiteral(x)) => pending.push((format!("{NUM_LABEL}{}", x.value), sp(x.span))),
                Some(a::Expression::UnaryExpression(u))
                    if u.operator == UnaryOperator::UnaryNegation
                        && matches!(&u.argument, a::Expression::NumericLiteral(_)) =>
                {
                    if let a::Expression::NumericLiteral(x) = &u.argument {
                        pending.push((format!("{NUM_LABEL}{}", -x.value), sp(u.span)));
                    }
                }
                // `case Dir.Up:`: an enum member (the checker puts in its string)
                Some(a::Expression::StaticMemberExpression(m)) if matches!(m.object, a::Expression::Identifier(_)) => {
                    let obj = self.text(sp(m.object.span())).to_string();
                    pending.push((format!("{ENUM_LABEL}{obj}.{}", m.property.name), sp(m.span)));
                }
                Some(other) => self.err(
                    Diagnostic::new("MARMOT-E208", sp(other.span()), "a case takes only a string literal")
                        .ts("A case takes any expression.")
                        .hint(
                            "switch splits a union of string literals or the kind of a discriminated union. Write other conditions with if.",
                        )
                        .fix("case \"paid\":"),
                ),
                None => pending_default = true,
            }
            if c.consequent.is_empty() {
                if i + 1 == n {
                    self.err(
                        Diagnostic::new("MARMOT-E208", cspan, "the last case has no body")
                            .fix("case \"x\": return ...;"),
                    );
                }
                continue;
            }
            let mut body =
                if c.consequent.len() == 1 || matches!(c.consequent.get(1), Some(Statement::BreakStatement(_))) {
                    match &c.consequent[0] {
                        Statement::BlockStatement(b) => {
                            let mut out = self.block(&b.body);
                            if c.consequent.len() == 2 {
                                out.push(Stmt { kind: StmtKind::Break, span: sp(c.consequent[1].span()) });
                            }
                            out
                        }
                        _ => self.block(&c.consequent),
                    }
                } else {
                    self.block(&c.consequent)
                };
            if matches!(body.last(), Some(Stmt { kind: StmtKind::Break, .. })) {
                body.pop();
            } else if !block_exits(&body) && i + 1 != n {
                self.err(
                    Diagnostic::new("MARMOT-E208", cspan, "this case falls through to the next one")
                        .ts("Without break, execution continues into the next case.")
                        .hint("End every case with return or break. Cases that do the same thing are stacked: case \"a\": case \"b\":.")
                        .fix("break;"),
                );
            }
            if pending_default {
                if !pending.is_empty() {
                    self.err(Diagnostic::new("MARMOT-E208", cspan, "default and a case cannot share one body"));
                }
                if default.is_some() {
                    self.err(Diagnostic::new("MARMOT-E208", cspan, "default appears twice"));
                }
                default = Some(body);
                pending.clear();
                pending_default = false;
            } else {
                cases.push(Case { labels: std::mem::take(&mut pending), body, span: cspan });
            }
        }
        StmtKind::Switch { on, cases, default }
    }

    // ---------- expressions ----------

    fn expr(&mut self, e: &a::Expression) -> Expr {
        let span = sp(e.span());
        let kind = match e {
            a::Expression::BooleanLiteral(b) => ExprKind::Bool(b.value),
            a::Expression::NumericLiteral(n) => {
                return self.number(n.value, n.raw.map(|r| r.as_str()).unwrap_or(""), span, false)
            }
            a::Expression::StringLiteral(s) => match s.value.as_str() {
                Some(v) => ExprKind::Str(v.to_string()),
                None => {
                    self.err(Diagnostic::new(
                        "MARMOT-E213",
                        span,
                        "strings with unpaired surrogates are not supported",
                    ));
                    ExprKind::Str(String::new())
                }
            },
            a::Expression::TemplateLiteral(t) => {
                let mut quasis = Vec::new();
                for q in &t.quasis {
                    match q.value.cooked.and_then(|c| c.as_str()) {
                        Some(c) => quasis.push(c.to_string()),
                        None => {
                            self.err(Diagnostic::new("MARMOT-E213", sp(q.span), "invalid escape in template string"));
                            quasis.push(String::new());
                        }
                    }
                }
                let exprs = t.expressions.iter().map(|x| self.expr(x)).collect();
                ExprKind::Template { quasis, exprs }
            }
            a::Expression::RegExpLiteral(r) => {
                if !r.regex.flags.is_empty() {
                    self.err(
                        Diagnostic::new("MARMOT-E115", span, "regular expression flags are not supported")
                            .ts("Flags such as /x/g and /x/i.")
                            .hint("Only regular expressions without flags. For case-insensitive matching call toLowerCase() first.")
                            .fix("/^[a-z]+$/.test(s.toLowerCase())"),
                    );
                }
                ExprKind::Regex { pattern: r.regex.pattern.text.as_str().to_string() }
            }
            a::Expression::Identifier(id) => {
                let name = id.name.as_str();
                if name == "undefined" {
                    return nil(span, "#nil.undefined", Vec::new());
                }
                if name == "NaN" || name == "Infinity" {
                    let v = if name == "NaN" { f64::NAN } else { f64::INFINITY };
                    return Expr::new(ExprKind::Float(v), span);
                }
                // `Math.floor(x)`, `Number.isInteger(x)`, `Math.PI`: namespaces (the checker reads them)
                if FORBIDDEN_GLOBALS.contains(&name) && name != "Math" && name != "Number" {
                    self.err(global_diag(name, span));
                }
                ExprKind::Var(name.to_string())
            }
            a::Expression::NullLiteral(_) => return nil(span, "#nil.null", Vec::new()),
            a::Expression::ThisExpression(_) if self.this == This::Method => ExprKind::Var("this".into()),
            a::Expression::ThisExpression(_) if self.this != This::Outside => {
                self.err(
                    Diagnostic::new("MARMOT-E119", span, "`this` cannot be used as a value in a constructor")
                        .ts("A constructor passes this around or calls methods.")
                        .hint("A constructor only sets fields; once set, read them as this.a. Move computations into functions and store their results in fields.")
                        .fix("this.total = sum(items);"),
                );
                ExprKind::Var("this".into())
            }
            a::Expression::ThisExpression(_) | a::Expression::Super(_) => {
                self.err(
                    Diagnostic::new("MARMOT-E103", span, "`this` and `super` do not exist here")
                        .hint("Take values as parameters.")
                        .fix("function rename(note: Note, title: string): Note { ... }"),
                );
                ExprKind::Var("this".into())
            }
            a::Expression::NewExpression(n)
                if matches!(&n.callee, a::Expression::Identifier(id)
                    if id.name.as_str() == "Error" || (!matches!(id.name.as_str(), "Map" | "Set" | "Date" | "RegExp")
                        && !FORBIDDEN_GLOBALS.contains(&id.name.as_str()))) =>
            {
                let callee = self.text(sp(n.callee.span())).to_string();
                let targs: Vec<Ty> = match &n.type_arguments {
                    Some(ta) => ta.params.iter().map(|t| self.ty(t)).collect(),
                    None => Vec::new(),
                };
                let args = self.args(&n.arguments);
                ExprKind::Call { name: member_name(&callee, "new"), args, targs }
            }
            // `new Map<K, V>()` is an empty Map, `new Map(m)` a copy (TS copies the entries; a
            // value is copied anyway when one side changes it)
            a::Expression::NewExpression(n)
                if matches!(&n.callee, a::Expression::Identifier(id) if id.name.as_str() == "Map")
                    && n.arguments.len() <= 1
                    && !n.arguments.iter().any(|x| matches!(x, a::Argument::SpreadElement(_))) =>
            {
                let targs: Vec<Ty> = match &n.type_arguments {
                    Some(ta) => ta.params.iter().map(|t| self.ty(t)).collect(),
                    None => Vec::new(),
                };
                let args = self.args(&n.arguments);
                let name = if args.is_empty() { "map.empty" } else { "#map.copy" };
                ExprKind::StdCall { name: name.into(), args, targs }
            }
            // `new Set<T>()`, `new Set(xs)` (an array), `new Set(s)` (a copy): the checker picks
            a::Expression::NewExpression(n)
                if matches!(&n.callee, a::Expression::Identifier(id) if id.name.as_str() == "Set")
                    && n.arguments.len() <= 1
                    && !n.arguments.iter().any(|x| matches!(x, a::Argument::SpreadElement(_))) =>
            {
                let targs: Vec<Ty> = match &n.type_arguments {
                    Some(ta) => ta.params.iter().map(|t| self.ty(t)).collect(),
                    None => Vec::new(),
                };
                let args = self.args(&n.arguments);
                ExprKind::StdCall { name: "#set.new".into(), args, targs }
            }
            a::Expression::NewExpression(n) => {
                let callee = self.text(sp(n.callee.span())).to_string();
                let (hint, fix) = match callee.as_str() {
                    "Map" => (
                        "new Map() is an empty Map and new Map(m) is a copy; building one from an array of pairs is not supported.",
                        "const counts = new Map<string, int>();",
                    ),
                    "Set" => ("new Set() is an empty Set, new Set(xs) holds the values of an array.", "const seen = new Set<string>();"),
                    "Date" => ("Get the time from the clock: Clock capability with clock.nowMs().", "const now = clock.nowMs();"),
                    "RegExp" => ("Write regular expressions as literals.", "/^[a-z]+$/.test(s)"),
                    _ => ("Build values as record literals.", "const p: Point = { x: 1, y: 2 };"),
                };
                self.err(
                    Diagnostic::new("MARMOT-E103", span, format!("`new {callee}(...)` is not supported"))
                        .ts("new creates objects.")
                        .hint(hint)
                        .fix(fix),
                );
                ExprKind::Var("new".into())
            }
            a::Expression::ArrayExpression(arr) => {
                let mut items = Vec::new();
                for el in &arr.elements {
                    match el {
                        a::ArrayExpressionElement::SpreadElement(s) => {
                            items.push(ArrElem::Spread(self.expr(&s.argument)))
                        }
                        a::ArrayExpressionElement::Elision(el) => {
                            self.err(unsupported(sp(el.span), "an array with holes ([1, , 2])"))
                        }
                        other => {
                            if let Some(x) = other.as_expression() {
                                items.push(ArrElem::Item(self.expr(x)));
                            }
                        }
                    }
                }
                ExprKind::Array(items)
            }
            a::Expression::ObjectExpression(o) => {
                let mut fields = Vec::new();
                for p in &o.properties {
                    match p {
                        a::ObjectPropertyKind::ObjectProperty(prop) => {
                            let Some(name) = self.prop_key(&prop.key) else { continue };
                            let value = self.expr(&prop.value);
                            fields.push(RecField::Field(name, value));
                        }
                        a::ObjectPropertyKind::SpreadProperty(s) => {
                            fields.push(RecField::Spread(self.expr(&s.argument)))
                        }
                        a::ObjectPropertyKind::MethodProperty(m) => self.err(
                            Diagnostic::new(
                                "MARMOT-E113",
                                sp(m.span),
                                "records cannot have methods, getters or setters",
                            )
                            .hint("Write behaviour as top-level functions.")
                            .fix("function area(s: Shape): float { ... }"),
                        ),
                    }
                }
                ExprKind::Record(fields)
            }
            a::Expression::StaticMemberExpression(m)
                if matches!(m.object, a::Expression::ThisExpression(_)) && matches!(self.this, This::Ctor { .. }) =>
            {
                let f = m.property.name.as_str().to_string();
                if let This::Ctor { fields, assigned } = &self.this {
                    if !assigned.contains(&f) {
                        let msg = if fields.contains(&f) {
                            format!("field `{f}` is read before it is set")
                        } else {
                            format!("field `{f}` is not declared in this class")
                        };
                        self.err(
                            Diagnostic::new("MARMOT-E119", span, msg)
                                .hint("In a constructor, first set the field with this.field = value; and read it after that.")
                                .fix(format!("this.{f} = ...;")),
                        );
                    }
                }
                ExprKind::Var(format!("this.{f}"))
            }
            a::Expression::StaticMemberExpression(m) => {
                let obj = self.expr(&m.object);
                ExprKind::Field(Box::new(obj), m.property.name.as_str().to_string())
            }
            a::Expression::ComputedMemberExpression(m) => {
                let obj = self.expr(&m.object);
                let idx = self.expr(&m.expression);
                ExprKind::Index(Box::new(obj), Box::new(idx))
            }
            a::Expression::PrivateFieldExpression(_) => {
                self.err(Diagnostic::new("MARMOT-E103", span, "#private fields do not exist"));
                ExprKind::Var("this".into())
            }
            a::Expression::CallExpression(c) => return self.call(c, span),
            a::Expression::ChainExpression(c) => return self.chain(&c.expression, span),
            // `e instanceof MyError`: the class of an error value
            a::Expression::BinaryExpression(b) if b.operator == BinaryOperator::Instanceof => {
                let x = self.expr(&b.left);
                let a::Expression::Identifier(id) = &b.right else {
                    self.err(Diagnostic::new("MARMOT-E114", sp(b.right.span()), "instanceof takes a class name"));
                    return x;
                };
                let class = Ty::Named(id.name.as_str().to_string());
                ExprKind::StdCall { name: INSTANCEOF.into(), args: vec![x], targs: vec![class] }
            }
            a::Expression::BinaryExpression(b) => {
                let op = match b.operator {
                    BinaryOperator::Addition => BinOp::Add,
                    BinaryOperator::Subtraction => BinOp::Sub,
                    BinaryOperator::Multiplication => BinOp::Mul,
                    BinaryOperator::Division => BinOp::Div,
                    BinaryOperator::Remainder => BinOp::Rem,
                    BinaryOperator::LessThan => BinOp::Lt,
                    BinaryOperator::LessEqualThan => BinOp::Le,
                    BinaryOperator::GreaterThan => BinOp::Gt,
                    BinaryOperator::GreaterEqualThan => BinOp::Ge,
                    BinaryOperator::StrictEquality => BinOp::Eq,
                    BinaryOperator::StrictInequality => BinOp::Ne,
                    // `x == null` / `x != undefined`: TS's one loose comparison that has a plain meaning
                    BinaryOperator::Equality | BinaryOperator::Inequality
                        if [&b.left, &b.right].iter().any(|x| is_nil_literal(x)) =>
                    {
                        let (l, r) = if is_nil_literal(&b.right) { (&b.left, &b.right) } else { (&b.right, &b.left) };
                        let l = self.expr(l);
                        let r = nil(sp(r.span()), "#nil.any", Vec::new());
                        let op = if b.operator == BinaryOperator::Equality { BinOp::Eq } else { BinOp::Ne };
                        return Expr::new(ExprKind::Binary(op, Box::new(l), Box::new(r)), span);
                    }
                    BinaryOperator::Equality | BinaryOperator::Inequality => {
                        let strict = if b.operator == BinaryOperator::Equality { "===" } else { "!==" };
                        let mut d = Diagnostic::new(
                            "MARMOT-E104",
                            span,
                            format!("`{}` does not exist in marmot", b.operator.as_str()),
                        )
                        .ts("== converts types while comparing (\"1\" == 1 is true).")
                        .hint(format!("Always use {strict}. Both sides must have the same type."))
                        .fix(format!("a {strict} b"));
                        // the operator itself, between the operands (comments aside)
                        let (from, to) = (b.left.span().end as usize, b.right.span().start as usize);
                        if let Some(at) = self.src.get(from..to).and_then(|t| t.find(b.operator.as_str())) {
                            let at = (from + at) as u32;
                            d = d.edit(Edit::new(Span::new(at, at + 2)).t(strict));
                        }
                        self.err(d);
                        if b.operator == BinaryOperator::Equality {
                            BinOp::Eq
                        } else {
                            BinOp::Ne
                        }
                    }
                    BinaryOperator::In | BinaryOperator::Instanceof => {
                        self.err(
                            Diagnostic::new("MARMOT-E114", span, format!("the `{}` operator does not exist", b.operator.as_str()))
                                .ts("Checks the kind of a value at run time.")
                                .hint("Types are already known. Split cases by the kind of a discriminated union; for map keys use m.has(k).")
                                .fix("if (shape.kind === \"circle\") { ... }"),
                        );
                        BinOp::Eq
                    }
                    BinaryOperator::Exponential
                    | BinaryOperator::BitwiseAnd
                    | BinaryOperator::BitwiseOR
                    | BinaryOperator::BitwiseXOR
                    | BinaryOperator::ShiftLeft
                    | BinaryOperator::ShiftRight
                    | BinaryOperator::ShiftRightZeroFill => {
                        let f = match b.operator {
                            BinaryOperator::Exponential => "Math.pow",
                            BinaryOperator::BitwiseAnd => "#bit.and",
                            BinaryOperator::BitwiseOR => "#bit.or",
                            BinaryOperator::BitwiseXOR => "#bit.xor",
                            BinaryOperator::ShiftLeft => "#bit.shl",
                            BinaryOperator::ShiftRight => "#bit.shr",
                            _ => "#bit.ushr",
                        };
                        let l = self.expr(&b.left);
                        let r = self.expr(&b.right);
                        return nil(span, f, vec![l, r]);
                    }
                };
                let l = self.expr(&b.left);
                let r = self.expr(&b.right);
                ExprKind::Binary(op, Box::new(l), Box::new(r))
            }
            a::Expression::LogicalExpression(lg) => {
                let op = match lg.operator {
                    LogicalOperator::And => BinOp::And,
                    LogicalOperator::Or => BinOp::Or,
                    LogicalOperator::Coalesce => {
                        // `a ?? b`: b is evaluated only when a is missing
                        let l = self.expr(&lg.left);
                        let r = self.expr(&lg.right);
                        let lam = Expr::new(
                            ExprKind::Lambda { params: Vec::new(), ret: None, body: LambdaBody::Expr(Box::new(r)) },
                            sp(lg.right.span()),
                        );
                        return nil(span, "#nil.or", vec![l, lam]);
                    }
                };
                let l = self.expr(&lg.left);
                let r = self.expr(&lg.right);
                ExprKind::Binary(op, Box::new(l), Box::new(r))
            }
            a::Expression::UnaryExpression(u) => match u.operator {
                UnaryOperator::UnaryNegation => {
                    if let a::Expression::NumericLiteral(n) = &u.argument {
                        return self.number(n.value, n.raw.map(|r| r.as_str()).unwrap_or(""), span, true);
                    }
                    ExprKind::Unary(UnOp::Neg, Box::new(self.expr(&u.argument)))
                }
                UnaryOperator::LogicalNot => ExprKind::Unary(UnOp::Not, Box::new(self.expr(&u.argument))),
                UnaryOperator::UnaryPlus => {
                    self.err(
                        Diagnostic::new("MARMOT-E204", span, "unary + cannot convert to a number")
                            .ts("+\"42\" becomes 42.")
                            .hint("To turn text into an integer use toInt(s); the result is an Option<int>.")
                            .fix("toInt(text)"),
                    );
                    return self.expr(&u.argument);
                }
                UnaryOperator::Typeof => {
                    self.err(
                        Diagnostic::new("MARMOT-E114", span, "`typeof` does not exist")
                            .ts("typeof x === \"string\" checks the kind of a value.")
                            .hint("Types are already known. Split unchecked JSON by the kind of the Json value.")
                            .fix("if (v.kind === \"string\") { ... }"),
                    );
                    ExprKind::Str(String::new())
                }
                UnaryOperator::Void => {
                    self.err(Diagnostic::new("MARMOT-E101", span, "the `void` operator does not exist"));
                    ExprKind::Var("undefined".into())
                }
                UnaryOperator::Delete => {
                    let d = self.mutation_diag(span);
                    self.err(d);
                    ExprKind::Bool(true)
                }
                UnaryOperator::BitwiseNot => return nil(span, "#bit.not", vec![self.expr(&u.argument)]),
            },
            a::Expression::UpdateExpression(_) => {
                self.err(
                    Diagnostic::new("MARMOT-E106", span, "`++` and `--` inside an expression are not supported")
                        .hint("Write the rebinding as its own statement.")
                        .fix("count = count + 1;"),
                );
                ExprKind::Int(0)
            }
            a::Expression::AssignmentExpression(_) => {
                self.err(
                    Diagnostic::new("MARMOT-E114", span, "assignment inside an expression is not supported")
                        .hint("Write each assignment as its own statement.")
                        .fix("x = 1;"),
                );
                ExprKind::Int(0)
            }
            a::Expression::ConditionalExpression(c) => {
                let t = self.expr(&c.test);
                let a1 = self.expr(&c.consequent);
                let b1 = self.expr(&c.alternate);
                ExprKind::Cond(Box::new(t), Box::new(a1), Box::new(b1))
            }
            a::Expression::ParenthesizedExpression(p) => return self.expr(&p.expression),
            a::Expression::ArrowFunctionExpression(f) => return self.lambda(f),
            a::Expression::FunctionExpression(f) => return self.fn_expr(f),
            a::Expression::ClassExpression(_) => {
                self.err(
                    Diagnostic::new("MARMOT-E119", span, "class expressions do not exist")
                        .fix("Write a class declaration at module top level."),
                );
                ExprKind::Int(0)
            }
            // `await x` is x: I/O is synchronous (one edit removes `await `)
            a::Expression::AwaitExpression(w) => {
                self.err(
                    Diagnostic::new("MARMOT-E109", span, "marmot is TS syntax but has no await")
                        .ts("await waits for a Promise.")
                        .hint("I/O is synchronous: capability methods return their value directly.")
                        .edit(Edit::new(Span::new(span.start, w.argument.span().start))),
                );
                return self.expr(&w.argument);
            }
            a::Expression::YieldExpression(_) => {
                self.err(
                    Diagnostic::new("MARMOT-E109", span, "marmot is TS syntax but has no generators (`yield`)")
                        .hint("Build and return an array.")
                        .fix("const out: T[] = []; ... out.push(x); ... return out;"),
                );
                ExprKind::Int(0)
            }
            // `x as T` only widens (checked); `as const` changes nothing at run time
            a::Expression::TSAsExpression(x) => {
                let inner = self.expr(&x.expression);
                if is_as_const(&x.type_annotation) {
                    return inner;
                }
                let t = self.ty(&x.type_annotation);
                return Expr::new(ExprKind::StdCall { name: "#as".into(), args: vec![inner], targs: vec![t] }, span);
            }
            a::Expression::TSTypeAssertion(x) => {
                let inner = self.expr(&x.expression);
                if is_as_const(&x.type_annotation) {
                    return inner;
                }
                let t = self.ty(&x.type_annotation);
                return Expr::new(ExprKind::StdCall { name: "#as".into(), args: vec![inner], targs: vec![t] }, span);
            }
            a::Expression::TSSatisfiesExpression(x) => {
                let inner = self.expr(&x.expression);
                let t = self.ty(&x.type_annotation);
                return Expr::new(
                    ExprKind::StdCall { name: "#satisfies".into(), args: vec![inner], targs: vec![t] },
                    span,
                );
            }
            a::Expression::TSNonNullExpression(x) => {
                self.err(non_null(span));
                return self.expr(&x.expression);
            }
            a::Expression::TSInstantiationExpression(_) => {
                self.err(unsupported(span, "an instantiation expression f<T>"));
                ExprKind::Int(0)
            }
            a::Expression::SequenceExpression(_) => {
                self.err(unsupported(span, "the comma operator"));
                ExprKind::Int(0)
            }
            a::Expression::TaggedTemplateExpression(_) => {
                self.err(unsupported(span, "a tagged template"));
                ExprKind::Int(0)
            }
            a::Expression::BigIntLiteral(_) => {
                self.err(
                    Diagnostic::new("MARMOT-E114", span, "BigInt literals do not exist")
                        .hint("Integers are int (64-bit); larger exact numbers are decimal.")
                        .fix("dec.lit(\"123456789012345678901\")"),
                );
                ExprKind::Int(0)
            }
            _ => {
                self.err(unsupported(span, "this expression"));
                ExprKind::Int(0)
            }
        };
        Expr::new(kind, span)
    }

    /// `enum E { A = "a" }` (a string enum: E is the union of its strings) or `enum E { A, B = 5 }`
    /// (integers counting up from 0: E is int). Mixed and computed members are refused.
    fn enum_decl(&mut self, e: &a::TSEnumDeclaration, exported: bool) -> Option<TypeDef> {
        let span = sp(e.span);
        if e.declare {
            self.err(Diagnostic::new("MARMOT-E110", span, "`declare enum` is not supported"));
            return None;
        }
        let name = e.id.name.as_str().to_string();
        self.check_binding_name(&name, sp(e.id.span));
        let mut members: Vec<(String, Expr)> = Vec::new();
        let (mut strs, mut next) = (0, 0i64);
        for m in &e.body.members {
            let mspan = sp(m.span);
            let mname = match &m.id {
                a::TSEnumMemberName::Identifier(id) => id.name.as_str().to_string(),
                a::TSEnumMemberName::String(s) => s.value.as_str().unwrap_or_default().to_string(),
                _ => {
                    self.err(unsupported(mspan, "a computed enum member name"));
                    continue;
                }
            };
            let value = match &m.initializer {
                Some(a::Expression::StringLiteral(s)) => {
                    strs += 1;
                    ExprKind::Str(s.value.as_str().unwrap_or_default().to_string())
                }
                Some(a::Expression::NumericLiteral(n)) if n.value.fract() == 0.0 && n.value.abs() < 9.0e15 => {
                    next = n.value as i64 + 1;
                    ExprKind::Int(n.value as i64)
                }
                None if strs == 0 => {
                    next += 1;
                    ExprKind::Int(next - 1)
                }
                _ => {
                    self.err(
                        Diagnostic::new("MARMOT-E110", mspan, "an enum member is a string literal or an integer")
                            .ts("Members may be computed (A = 1 << 2) or follow a string member.")
                            .hint("Write each member's value as a literal: all strings, or all integers.")
                            .fix("enum Dir { Up = \"UP\", Down = \"DOWN\" }"),
                    );
                    continue;
                }
            };
            members.push((mname, Expr::new(value, mspan)));
        }
        if strs != 0 && strs != members.len() {
            self.err(
                Diagnostic::new("MARMOT-E110", span, "an enum is all strings or all integers")
                    .fix("enum Dir { Up = \"UP\", Down = \"DOWN\" }"),
            );
            return None;
        }
        let ty = if strs > 0 {
            Ty::union(
                members
                    .iter()
                    .filter_map(|(_, v)| match &v.kind {
                        ExprKind::Str(s) => Some(Ty::lit(s)),
                        _ => None,
                    })
                    .collect(),
            )
        } else {
            Ty::Int
        };
        Some(TypeDef { name, params: Vec::new(), exported, ty, class: None, extends: Vec::new(), members, span })
    }

    /// Default values only on functions and methods.
    fn no_defaults(&mut self) {
        for d in std::mem::take(&mut self.defaults) {
            self.err(
                Diagnostic::new(
                    "MARMOT-E113",
                    d.span,
                    "default values are supported only on function and method parameters",
                )
                .hint("Take a value that may be undefined and use ??.")
                .fix("(x?: int) => (x ?? 10)"),
            );
        }
    }

    fn optional_call(&mut self, span: Span) {
        self.err(
            Diagnostic::new("MARMOT-E113", span, "marmot is TS syntax but has no optional calls `f?.()`")
                .ts("Calls a function value only when it is present.")
                .hint("Function values do not exist; `?.` works on values and method calls (`x?.trim()`).")
                .fix("x?.trim()"),
        );
    }

    /// `a?.b.c(d)?.[i]`: the chain is cut at each `?.`; what follows runs on the present value
    /// (`#nil.chain(a, (#q0) => #q0.b.c(d) ...)`), and a missing value gives `undefined`.
    fn chain(&mut self, e: &a::ChainElement, span: Span) -> Expr {
        let mut ops = Vec::new();
        let base = match e {
            a::ChainElement::CallExpression(c) => self.chain_call(c, &mut ops),
            a::ChainElement::TSNonNullExpression(x) => {
                self.err(non_null(sp(x.span)));
                self.expr(&x.expression)
            }
            other => match other.as_member_expression() {
                Some(m) => self.chain_member(m, &mut ops),
                None => {
                    self.err(unsupported(span, "this `?.` chain"));
                    Expr::new(ExprKind::Int(0), span)
                }
            },
        };
        self.build_chain(base, ops)
    }

    fn chain_expr(&mut self, e: &a::Expression, ops: &mut Vec<(bool, ChainOp, Span)>) -> Expr {
        match e {
            a::Expression::CallExpression(c) => self.chain_call(c, ops),
            a::Expression::ParenthesizedExpression(_) => self.expr(e),
            other => match other.as_member_expression() {
                Some(m) => self.chain_member(m, ops),
                None => self.expr(e),
            },
        }
    }

    fn chain_member(&mut self, m: &a::MemberExpression, ops: &mut Vec<(bool, ChainOp, Span)>) -> Expr {
        let span = sp(m.span());
        match m {
            a::MemberExpression::StaticMemberExpression(x) => {
                let base = self.chain_expr(&x.object, ops);
                ops.push((x.optional, ChainOp::Field(x.property.name.as_str().to_string()), span));
                base
            }
            a::MemberExpression::ComputedMemberExpression(x) => {
                let base = self.chain_expr(&x.object, ops);
                let i = self.expr(&x.expression);
                ops.push((x.optional, ChainOp::Index(i), span));
                base
            }
            a::MemberExpression::PrivateFieldExpression(_) => {
                self.err(Diagnostic::new("MARMOT-E103", span, "#private fields do not exist"));
                Expr::new(ExprKind::Int(0), span)
            }
        }
    }

    fn chain_call(&mut self, c: &a::CallExpression, ops: &mut Vec<(bool, ChainOp, Span)>) -> Expr {
        let span = sp(c.span);
        match &c.callee {
            a::Expression::StaticMemberExpression(m) => {
                if c.optional {
                    self.optional_call(span);
                }
                let base = self.chain_expr(&m.object, ops);
                let targs: Vec<Ty> = match &c.type_arguments {
                    Some(ta) => ta.params.iter().map(|t| self.ty(t)).collect(),
                    None => Vec::new(),
                };
                let args = self.args(&c.arguments);
                ops.push((m.optional, ChainOp::Method(m.property.name.as_str().to_string(), args, targs), span));
                base
            }
            _ => self.call(c, span),
        }
    }

    fn build_chain(&mut self, base: Expr, mut ops: Vec<(bool, ChainOp, Span)>) -> Expr {
        let k = ops.iter().position(|(opt, _, _)| *opt);
        let rest = match k {
            Some(k) => ops.split_off(k),
            None => Vec::new(),
        };
        let mut cur = base;
        for (_, op, span) in ops {
            cur = apply_chain_op(cur, op, span);
        }
        if rest.is_empty() {
            return cur;
        }
        let q = format!("#q{}", self.chain_n);
        self.chain_n += 1;
        let end = rest.last().map(|r| r.2).unwrap_or(cur.span);
        let mut rest = rest;
        rest[0].0 = false;
        let qspan = cur.span;
        let body = self.build_chain(Expr::new(ExprKind::Var(q.clone()), qspan), rest);
        let span = Span::new(cur.span.start, end.end);
        let lam = Expr::new(
            ExprKind::Lambda {
                params: vec![LambdaParam { name: q, ty: None, span: qspan }],
                ret: None,
                body: LambdaBody::Expr(Box::new(body)),
            },
            span,
        );
        nil(span, "#nil.chain", vec![cur, lam])
    }

    fn number(&mut self, value: f64, raw: &str, span: Span, neg: bool) -> Expr {
        let is_float = !raw.starts_with("0x")
            && !raw.starts_with("0X")
            && (raw.contains('.') || raw.contains('e') || raw.contains('E'));
        let v = if neg { -value } else { value };
        if is_float {
            return Expr::new(ExprKind::Float(v), span);
        }
        // exact from the source text (an f64 loses digits past 2^53)
        let text: String = raw.chars().filter(|c| *c != '_').collect();
        let lower = text.to_ascii_lowercase();
        let parsed = if let Some(h) = lower.strip_prefix("0x") {
            i128::from_str_radix(h, 16).ok()
        } else if let Some(o) = lower.strip_prefix("0o") {
            i128::from_str_radix(o, 8).ok()
        } else if let Some(b) = lower.strip_prefix("0b") {
            i128::from_str_radix(b, 2).ok()
        } else {
            lower.parse::<i128>().ok()
        };
        match parsed.map(|n| if neg { -n } else { n }).and_then(|n| i64::try_from(n).ok()) {
            // TS reads the literal as a double: beyond 2^53 it may round
            Some(n) if v.fract() == 0.0 && (n as f64) as i128 != i128::from(n) => {
                let rounded = n as f64;
                let mut d = Diagnostic::new(
                    "MARMOT-E213",
                    span,
                    format!(
                        "in TS {}{raw} becomes {rounded} (a double cannot hold integers beyond 2^53 exactly)",
                        if neg { "-" } else { "" }
                    ),
                )
                .ts("Numbers are doubles, so large integers are rounded silently.")
                .hint("An int holds only values a TS number holds exactly. Use decimal for larger exact numbers.");
                d = match i64::try_from(rounded as i128) {
                    // the value TS reads: same meaning, now written exactly
                    Ok(_) => d.edit(Edit::new(span).t(format!("{rounded}"))),
                    Err(_) => d.fix(format!("dec.lit(\"{n}\")")),
                };
                self.err(d);
                Expr::new(ExprKind::Int(0), span)
            }
            Some(n) if v.fract() == 0.0 => Expr::new(ExprKind::Int(n), span),
            _ => {
                self.err(
                    Diagnostic::new("MARMOT-E213", span, "int is a 64-bit integer (-2^63 to 2^63-1)")
                        .hint("Use decimal for larger exact numbers.")
                        .fix("dec.lit(\"123456789012345678901234567890\")"),
                );
                Expr::new(ExprKind::Int(0), span)
            }
        }
    }

    fn call(&mut self, c: &a::CallExpression, span: Span) -> Expr {
        if c.optional {
            self.optional_call(span);
        }
        let targs: Vec<Ty> = match &c.type_arguments {
            Some(ta) => ta.params.iter().map(|t| self.ty(t)).collect(),
            None => Vec::new(),
        };
        let args = self.args(&c.arguments);
        let kind = match &c.callee {
            a::Expression::Identifier(id) => {
                let name = id.name.as_str();
                // `String(x)` is the template `${x}` (both use ToString)
                if let (true, [arg], true) = (name == "String", args.as_slice(), targs.is_empty()) {
                    if !matches!(c.arguments[0], a::Argument::SpreadElement(_)) {
                        let kind =
                            ExprKind::Template { quasis: vec![String::new(), String::new()], exprs: vec![arg.clone()] };
                        return Expr::new(kind, span);
                    }
                }
                // `Number(s)`, `parseInt(s, radix?)`, `parseFloat(s)`: exact ECMAScript text-to-number
                let conv = match name {
                    "Number" => Some("str.parseNumber"),
                    "parseInt" => Some("str.parseInt"),
                    "parseFloat" => Some("str.parseFloat"),
                    _ => None,
                };
                if let (Some(f), true) = (conv, targs.is_empty()) {
                    if !c.arguments.iter().any(|a| matches!(a, a::Argument::SpreadElement(_))) {
                        return Expr::new(ExprKind::StdCall { name: f.into(), args, targs }, span);
                    }
                }
                // `isNaN(x)` / `isFinite(x)` on a number are `Number.isNaN` / `Number.isFinite`
                // (the globals convert their argument first; a non-number argument is E201)
                if let (true, [_], true, false) = (
                    matches!(name, "isNaN" | "isFinite"),
                    args.as_slice(),
                    targs.is_empty(),
                    c.arguments.first().is_some_and(|a| matches!(a, a::Argument::SpreadElement(_))),
                ) {
                    let recv = Expr::new(ExprKind::Var("Number".into()), sp(id.span));
                    return Expr::new(
                        ExprKind::Method { recv: Box::new(recv), name: name.to_string(), args, targs },
                        span,
                    );
                }
                if FORBIDDEN_GLOBALS.contains(&name) {
                    self.err(global_diag(name, sp(id.span)));
                }
                ExprKind::Call { name: name.to_string(), args, targs }
            }
            a::Expression::StaticMemberExpression(m) => {
                // `Number.parseInt` and `Number.parseFloat` are the globals
                if let (a::Expression::Identifier(o), "parseInt" | "parseFloat") = (&m.object, m.property.name.as_str())
                {
                    if o.name == "Number" && targs.is_empty() {
                        let f = format!("str.{}", m.property.name);
                        return Expr::new(ExprKind::StdCall { name: f, args, targs }, span);
                    }
                }
                let mut recv = self.expr(&m.object);
                // `xs.flat(2)` with a literal depth: `flat()` that many times (`flat(0)` is a copy)
                if let ("flat", [Expr { kind: ExprKind::Int(depth @ 0..=8), .. }]) =
                    (m.property.name.as_str(), args.as_slice())
                {
                    let call = |recv: Expr, name: &str, args: Vec<Expr>| {
                        Expr::new(
                            ExprKind::Method { recv: Box::new(recv), name: name.into(), args, targs: Vec::new() },
                            span,
                        )
                    };
                    if *depth == 0 {
                        return call(recv, "slice", vec![Expr::new(ExprKind::Int(0), span)]);
                    }
                    for _ in 0..*depth {
                        recv = call(recv, "flat", Vec::new());
                    }
                    return recv;
                }
                ExprKind::Method { recv: Box::new(recv), name: m.property.name.as_str().to_string(), args, targs }
            }
            a::Expression::Super(_) => {
                self.err(Diagnostic::new("MARMOT-E103", span, "`super` does not exist"));
                ExprKind::Int(0)
            }
            // `make()(x)`, `fs[0](x)`, `(f)(x)`: a function value
            other => {
                if !targs.is_empty() {
                    self.generics(span);
                }
                let callee = self.expr(other);
                ExprKind::Apply { callee: Box::new(callee), args }
            }
        };
        Expr::new(kind, span)
    }

    /// `try { … } catch (e) { … } finally { … }`. The catch variable is the thrown `Error`
    /// (marmot throws only errors). `return`, `break` and `continue` cannot leave a `try`
    /// that has `finally`.
    fn try_stmt(&mut self, t: &a::TryStatement, span: Span, out: &mut Block) {
        let body = self.block(&t.block.body);
        let catch = t.handler.as_ref().map(|h| {
            let hspan = sp(h.span);
            let name = match &h.param {
                None => format!("#caught{}", hspan.start),
                Some(p) => {
                    if let Some(ta) = &p.type_annotation {
                        self.err(
                            Diagnostic::new("MARMOT-E110", sp(ta.span), "a catch variable has no type annotation")
                                .ts("catch (e: unknown) declares what TS knows of the thrown value.")
                                .hint("Only errors are thrown in marmot, so the catch variable is an Error.")
                                .edit(Edit::new(sp(ta.span)).t("")),
                        );
                    }
                    match &p.pattern {
                        a::BindingPattern::BindingIdentifier(id) => {
                            let n = id.name.as_str().to_string();
                            self.check_binding_name(&n, sp(id.span));
                            n
                        }
                        other => {
                            self.err(
                                Diagnostic::new(
                                    "MARMOT-E114",
                                    sp(other.span()),
                                    "a catch variable cannot be destructured",
                                )
                                .fix("catch (e) { const m = e.message; }"),
                            );
                            format!("#caught{}", hspan.start)
                        }
                    }
                }
            };
            CatchClause { name, body: self.block(&h.body.body), span: hspan }
        });
        let finally = t.finalizer.as_ref().map(|f| self.block(&f.body));
        if let Some(f) = &finally {
            let parts = [Some(&body), catch.as_ref().map(|c| &c.body), Some(f)];
            for at in parts.into_iter().flatten().filter_map(|b| leaving_jump(b, false, false)) {
                self.err(
                    Diagnostic::new(
                        "MARMOT-E102",
                        at,
                        "return, break and continue cannot leave a try that has finally",
                    )
                    .ts("finally runs on the way out, then the jump continues.")
                    .hint("Set a variable and act on it after the try statement.")
                    .fix("let result = 0;  try { result = f(); } finally { … }  return result;"),
                );
            }
        }
        out.push(Stmt { kind: StmtKind::Try { body, catch, finally }, span });
    }

    /// `function (x: T): R { … }` as a value: an arrow function (it has no `this` of its own
    /// in marmot, so `this` inside is refused as outside a class).
    fn fn_expr(&mut self, f: &a::Function) -> Expr {
        let span = sp(f.span);
        if f.r#async {
            self.err(Diagnostic::new("MARMOT-E109", span, "async functions do not exist"));
        }
        if f.generator {
            self.err(unsupported(span, "a generator function"));
        }
        if let Some(id) = &f.id {
            let at = sp(id.span);
            self.err(
                Diagnostic::new("MARMOT-E113", at, "a function expression cannot have a name")
                    .ts("The name is visible inside the function, for recursion.")
                    .hint("Declare it with const and a function type to call it from inside.")
                    .edit(Edit::new(Span::new(at.start - 1, at.end)).t("")),
            );
        }
        if f.type_parameters.is_some() {
            self.generics(span);
        }
        let params = self.params(&f.params, false);
        let prefix = std::mem::take(&mut self.defaults);
        let ret = f.return_type.as_ref().map(|t| self.ret_ty(&t.type_annotation));
        let saved = std::mem::replace(&mut self.this, This::Outside);
        let mut body = prefix;
        if let Some(b) = &f.body {
            body.extend(self.block(&b.statements));
        }
        self.this = saved;
        Expr::new(ExprKind::Lambda { params, ret, body: LambdaBody::Block(body) }, span)
    }

    fn args(&mut self, arguments: &[a::Argument]) -> Vec<Expr> {
        let mut args = Vec::new();
        for arg in arguments {
            match arg {
                a::Argument::SpreadElement(s) => self.err(unsupported(sp(s.span), "spreading arguments (...args)")),
                a::Argument::ArrowFunctionExpression(f) => args.push(self.lambda(f)),
                other => {
                    if let Some(x) = other.as_expression() {
                        args.push(self.expr(x));
                    }
                }
            }
        }
        args
    }

    fn lambda(&mut self, f: &a::ArrowFunctionExpression) -> Expr {
        let span = sp(f.span);
        if f.r#async {
            self.err(Diagnostic::new("MARMOT-E109", span, "async arrow functions do not exist"));
        }
        if f.type_parameters.is_some() {
            self.generics(span);
        }
        let params = self.params(&f.params, false);
        // `({ a, b }) => …`: unpacked at the top of the body
        let prefix = std::mem::take(&mut self.defaults);
        let ret = f.return_type.as_ref().map(|t| self.ret_ty(&t.type_annotation));
        let mut body = match &f.body {
            a::ArrowFunctionBody::FunctionBody(b) => LambdaBody::Block(self.block(&b.statements)),
            other => match other.as_expression() {
                Some(x)
                    if matches!(
                        x.without_parentheses(),
                        a::Expression::UpdateExpression(_) | a::Expression::AssignmentExpression(_)
                    ) =>
                {
                    let mut b = Vec::new();
                    let v = self.value_of(x, &mut b);
                    let vspan = v.span;
                    b.push(Stmt { kind: StmtKind::Return(v), span: vspan });
                    LambdaBody::Block(b)
                }
                Some(x) => LambdaBody::Expr(Box::new(self.expr(x))),
                None => LambdaBody::Block(Vec::new()),
            },
        };
        if !prefix.is_empty() {
            let mut block = prefix;
            match body {
                LambdaBody::Block(b) => block.extend(b),
                LambdaBody::Expr(x) => {
                    let xspan = x.span;
                    block.push(Stmt { kind: StmtKind::Return(*x), span: xspan });
                }
            }
            body = LambdaBody::Block(block);
        }
        Expr::new(ExprKind::Lambda { params, ret, body }, span)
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
            ("function f(): boolean { return /a/g.test(\"a\"); }", "MARMOT-E115"),
            ("function f<T extends string>(x: T): T { return x; }", "MARMOT-E116"),
            ("function f(: int {", "MARMOT-E199"),
            ("function f(): int { console.log(1); return 1; }", "MARMOT-E300"),
            ("function f(): int { for (let i = 0; i < 3; i += 2) {} return 1; }", "MARMOT-E402"),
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
