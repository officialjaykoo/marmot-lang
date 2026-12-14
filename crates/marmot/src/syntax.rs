//! Parsing (oxc) and lowering of the TS subset into Marmot IR.
//! Everything outside the subset is reported here (MARMOT-E1xx) with "in TS / in marmot / fix".

use oxc_allocator::Allocator;
use oxc_ast::ast::{self as a, Statement};
use oxc_parser::Parser;
use oxc_span::{GetSpan, SourceType};
use oxc_syntax::operator::{AssignmentOperator, BinaryOperator, LogicalOperator, UnaryOperator, UpdateOperator};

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
    "undefined",
    "window",
];

pub fn global_diag(name: &str, span: Span) -> Diagnostic {
    match name {
        "undefined" => Diagnostic::new("MARMOT-E101", span, "`undefined` does not exist in marmot")
            .ts("undefined marks a missing value.")
            .hint("A value that may be missing is an Option<T>.")
            .fix("none()  or  some(value)"),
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
        "Promise" => Diagnostic::new("MARMOT-E109", span, "`Promise` does not exist in marmot")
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
    let mut l = Lower { src, diags: Vec::new(), tparams: Vec::new(), this: This::Outside, param_props: false };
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
            self.err(
                shape(&format!("import path `{from}` is not supported"))
                    .ts("Imports npm packages or paths without an extension.")
                    .hint("A path starts with ./ or ../, or with a package name from marmot.json (`name/file.marmot.ts`), and ends in .marmot.ts."),
            );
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
                items.push(Item::Type(TypeDef { name, params, exported, ty, class: None, span: sp(t.span) }));
            }
            a::Declaration::ClassDeclaration(c) => self.class(c, exported, items),
            a::Declaration::TSInterfaceDeclaration(i) => self.err(
                Diagnostic::new("MARMOT-E103", sp(i.span), "`interface` does not exist in marmot")
                    .ts("An interface describes an object shape and extends widens it.")
                    .hint("Write record shapes as type aliases.")
                    .fix(format!("type {} = {{ ... }};", i.id.name.as_str())),
            ),
            a::Declaration::TSEnumDeclaration(e) => self.err(
                Diagnostic::new("MARMOT-E110", sp(e.span), "`enum` does not exist in marmot")
                    .ts("enum makes a set of named constants.")
                    .hint("Use a union of string literals; switch then reports missing cases.")
                    .fix(format!("type {} = \"A\" | \"B\";", e.id.name.as_str())),
            ),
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
        if c.heritage.is_some() {
            self.err(class_diag(span, "`extends` (inheritance) does not exist"));
        }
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
            class: Some(ClassInfo { implements }),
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
        if let Some(f) = ctor {
            let saved = std::mem::replace(&mut self.this, This::Ctor { fields: field_names.clone(), assigned });
            for st in f.body.as_ref().map(|b| &b.statements[..]).unwrap_or(&[]) {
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
            .map(|(f, _, _, fspan)| RecField::Field(f.clone(), Expr::new(ExprKind::Var(format!("this.{f}")), *fspan)))
            .collect();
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
            let ret = match &f.return_type {
                Some(t) => self.ty(&t.type_annotation),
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
            let body = f.body.as_ref().map(|b| self.block(&b.statements)).unwrap_or_default();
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
        if f.r#async || f.generator {
            self.err(
                Diagnostic::new("MARMOT-E109", span, "async functions and generators do not exist")
                    .ts("Waits for I/O with async/await.")
                    .hint("I/O is written synchronously: capability methods return their value directly.")
                    .fix(format!("function {name}(...) {{ ... }}")),
            );
        }
        let tparams = self.type_params(f.type_parameters.as_deref());
        let outer = std::mem::replace(&mut self.tparams, tparams.clone());
        if let Some(t) = &f.this_param {
            self.err(Diagnostic::new("MARMOT-E103", sp(t.span), "`this` parameters do not exist"));
        }
        let params = self.params(&f.params, true);
        let ret = match &f.return_type {
            Some(t) => self.ty(&t.type_annotation),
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
            Some(b) => self.block(&b.statements),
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
        Some(FnDef {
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
        })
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
            if p.optional {
                self.err(
                    Diagnostic::new("MARMOT-E101", span, "optional parameters (x?: T) do not exist")
                        .ts("An argument that is not passed is undefined.")
                        .hint("Take a value that may be missing as an Option<T>.")
                        .fix("x: Option<string>"),
                );
            }
            if p.initializer.is_some() {
                self.err(
                    Diagnostic::new("MARMOT-E113", span, "default parameter values are not supported")
                        .hint("Pass the value at the call, or take an Option<T>.")
                        .fix("x: Option<int>  →  const n = unwrapOr(x, 10);"),
                );
            }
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
                other => {
                    self.err(
                        Diagnostic::new("MARMOT-E113", sp(other.span()), "destructuring parameters are not supported")
                            .fix("function f(input: Input) { const a = input.a; ... }"),
                    );
                    continue;
                }
            };
            self.check_binding_name(&name, nspan);
            let ty = match &p.type_annotation {
                Some(t) => Some(self.ty(&t.type_annotation)),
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
            out.push(LambdaParam { name, ty, span: nspan });
        }
        out
    }

    // ---------- types ----------

    fn ty(&mut self, t: &a::TSType) -> Ty {
        let span = sp(t.span());
        match t {
            a::TSType::TSBooleanKeyword(_) => Ty::Bool,
            a::TSType::TSStringKeyword(_) => Ty::Str,
            a::TSType::TSNumberKeyword(_) => {
                self.err(
                    Diagnostic::new("MARMOT-E105", span, "the `number` type does not exist")
                        .ts("Integers, floats and money are all number.")
                        .hint("Integers are int, floats are float, money and exact decimals are decimal.")
                        .fix("count: int"),
                );
                Ty::Unknown
            }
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
                    Diagnostic::new("MARMOT-E101", span, format!("the `{}` type does not exist", self.text(span)))
                        .ts("T | null or void mark a missing value.")
                        .hint("A value that may be missing is an Option<T>; work that may fail is a Result<T, E>. Every function returns a value.")
                        .fix("Option<string>"),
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
                let is_none =
                    |t: &a::TSType| matches!(t, a::TSType::TSNullKeyword(_) | a::TSType::TSUndefinedKeyword(_));
                let rest: Vec<&a::TSType> = u.types.iter().filter(|t| !is_none(t)).collect();
                if rest.len() < u.types.len() && !rest.is_empty() {
                    // `T | null` is `Option<T>`: one error with the exact type to write
                    let mut e = Edit::new(span).t("Option<");
                    for (i, t) in rest.iter().enumerate() {
                        if i > 0 {
                            e = e.t(" | ");
                        }
                        e = e.s(sp(t.span()));
                    }
                    self.err(
                        Diagnostic::new("MARMOT-E101", span, format!("the `{}` type does not exist", self.text(span)))
                            .ts("T | null or T | undefined mark a missing value.")
                            .hint("A value that may be missing is an Option<T>: none() or some(value); to read it check o.kind or use unwrapOr(o, fallback).")
                            .edit(e.t(">")),
                    );
                    let items: Vec<Ty> = rest.iter().map(|t| self.ty(t)).collect();
                    return Ty::opt(Ty::union(items));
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
            a::TSType::TSTypeLiteral(lit) => {
                let mut fields: Vec<(String, Ty)> = Vec::new();
                for m in &lit.members {
                    match m {
                        a::TSSignature::TSPropertySignature(p) => {
                            let fspan = sp(p.span);
                            if p.optional {
                                self.err(
                                    Diagnostic::new("MARMOT-E101", fspan, "optional properties (a?: T) do not exist")
                                        .ts("A missing property is undefined.")
                                        .hint("Give a property that may be missing the type Option<T> and always fill it.")
                                        .fix("note: Option<string>"),
                                );
                            }
                            let Some(name) = self.prop_key(&p.key) else { continue };
                            let ty = match &p.type_annotation {
                                Some(t) => self.ty(&t.type_annotation),
                                None => {
                                    self.err(Diagnostic::new(
                                        "MARMOT-E211",
                                        fspan,
                                        format!("property `{name}` has no type"),
                                    ));
                                    Ty::Unknown
                                }
                            };
                            if fields.iter().any(|(n, _)| *n == name) {
                                self.err(Diagnostic::new(
                                    "MARMOT-E214",
                                    fspan,
                                    format!("property `{name}` is declared twice"),
                                ));
                                continue;
                            }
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
            a::TSType::TSFunctionType(_) => {
                self.err(
                    Diagnostic::new("MARMOT-E113", span, "function types are not supported")
                        .ts("Callbacks are taken as parameters.")
                        .hint("Function values are only arrow functions passed to standard functions (map, filter, toSorted ...).")
                        .fix("items.map((x) => x.id)"),
                );
                Ty::Unknown
            }
            a::TSType::TSTupleType(_) => {
                self.err(
                    Diagnostic::new("MARMOT-E110", span, "tuple types do not exist")
                        .hint("Use a record with named fields.")
                        .fix("{ word: string; count: int }"),
                );
                Ty::Unknown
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
            "Option" | "Array" | "ReadonlyArray" | "Table" => want(1),
            "Result" | "Map" | "ReadonlyMap" | "Worker" => want(2),
            "Record" | "Partial" | "Required" | "Pick" | "Omit" | "Readonly" | "Set" | "Promise" => {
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
                let iter = self.expr(&f.right);
                let body = self.body(&f.body);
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
            Statement::WhileStatement(_) | Statement::DoWhileStatement(_) => self.err(
                Diagnostic::new("MARMOT-E400", span, "`while` and `do...while` do not exist (every loop must end)")
                    .ts("Loops until the condition is false.")
                    .hint("Loops are for...of or for (let i = a; i < b; i++), whose end is fixed.")
                    .fix("for (const i of range(0, n)) { ... }"),
            ),
            Statement::ReturnStatement(r) => match &r.argument {
                Some(e) => {
                    let e = self.expr(e);
                    push(out, StmtKind::Return(e));
                }
                None => self.err(
                    Diagnostic::new("MARMOT-E201", span, "`return` without a value does not exist")
                        .hint("Every function returns a value.")
                        .fix("return ok(value);"),
                ),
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
            Statement::ThrowStatement(_) | Statement::TryStatement(_) => self.err(
                Diagnostic::new("MARMOT-E102", span, "`throw` and `try` do not exist")
                    .ts("Errors are thrown and caught with try/catch.")
                    .hint("Return failure as a Result<T, E> value; the caller checks r.kind.")
                    .fix("return err(\"INVALID_INPUT\");"),
            ),
            Statement::BlockStatement(b) => self.err(
                Diagnostic::new("MARMOT-E114", sp(b.span), "standalone blocks { } are not supported")
                    .hint("Blocks belong only to if, for, switch and function bodies.")
                    .fix("Remove the braces or split the code into a function."),
            ),
            Statement::EmptyStatement(_) => {}
            Statement::LabeledStatement(_) => self.err(unsupported(span, "a label (label:)")),
            Statement::WithStatement(_) => self.err(unsupported(span, "with")),
            Statement::DebuggerStatement(_) => self.err(unsupported(span, "debugger")),
            Statement::FunctionDeclaration(_) => self.err(
                Diagnostic::new("MARMOT-E113", span, "functions cannot be declared inside functions")
                    .hint("Functions go at module top level.")
                    .fix("Move this function to module top level."),
            ),
            Statement::ClassDeclaration(_) => self.err(
                Diagnostic::new("MARMOT-E119", span, "classes go only at module top level")
                    .fix("Move this class to module top level."),
            ),
            Statement::TSInterfaceDeclaration(_) => self.err(
                Diagnostic::new("MARMOT-E103", span, "`interface` does not exist in marmot")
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
            let value = self.expr(init);
            out.push(Stmt { kind: StmtKind::Let { name, rebindable, ty, value }, span: sp(d.span) });
        }
    }

    fn expr_stmt(&mut self, e: &a::Expression, span: Span, out: &mut Block) {
        match e {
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
                    AssignmentOperator::Addition => Some(BinOp::Add),
                    AssignmentOperator::Subtraction => Some(BinOp::Sub),
                    AssignmentOperator::Multiplication => Some(BinOp::Mul),
                    AssignmentOperator::Remainder => Some(BinOp::Rem),
                    AssignmentOperator::Division => Some(BinOp::Div),
                    AssignmentOperator::LogicalAnd => Some(BinOp::And),
                    AssignmentOperator::LogicalOr => Some(BinOp::Or),
                    AssignmentOperator::LogicalNullish => {
                        self.err(Diagnostic::new("MARMOT-E101", span, "`??=` does not exist").fix("Use an Option."));
                        return;
                    }
                    _ => {
                        self.err(unsupported(span, "this assignment operator"));
                        return;
                    }
                };
                if let Some(st) = self.assign_to(target, op, rhs, span) {
                    out.push(st);
                }
            }
            a::Expression::UpdateExpression(u) => {
                let Some(target) = self.simple_target(&u.argument) else { return };
                let op = if u.operator == UpdateOperator::Increment { BinOp::Add } else { BinOp::Sub };
                if let Some(st) = self.assign_to(target, Some(op), Expr::new(ExprKind::Int(1), span), span) {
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
    fn assign_to(&mut self, target: Target, op: Option<BinOp>, rhs: Expr, span: Span) -> Option<Stmt> {
        let var = |n: &str, at: Span| Expr::new(ExprKind::Var(n.to_string()), at);
        let with_op = |old: Expr, rhs: Expr| match op {
            None => rhs,
            Some(op) => {
                // the old value is not written out (`x += v`): its span covers the statement, so
                // the checker does not offer edits built from the operands' source
                let old = Expr { span, ..old };
                Expr::new(ExprKind::Binary(op, Box::new(old), Box::new(rhs)), span)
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
                self.err(
                    Diagnostic::new(
                        "MARMOT-E114",
                        sp(other.span()),
                        "destructuring in for...of takes exactly two names, [key, value]",
                    )
                    .fix("for (const [word, count] of counts) { ... }"),
                );
                None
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
                // `Math.floor(x)`, `Number.isInteger(x)`, `Math.PI`: namespaces (the checker reads them)
                if FORBIDDEN_GLOBALS.contains(&name) && name != "Math" && name != "Number" {
                    self.err(global_diag(name, span));
                }
                ExprKind::Var(name.to_string())
            }
            a::Expression::NullLiteral(_) => {
                self.err(
                    Diagnostic::new("MARMOT-E101", span, "`null` does not exist in marmot")
                        .ts("null marks a missing value.")
                        .hint("A value that may be missing is an Option<T>: none() when missing, some(value) when present.")
                        .fix("return none();"),
                );
                ExprKind::Var("null".into())
            }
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
                    if !matches!(id.name.as_str(), "Map" | "Set" | "Date" | "RegExp" | "Error")
                        && !FORBIDDEN_GLOBALS.contains(&id.name.as_str())) =>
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
            a::Expression::NewExpression(n) => {
                let callee = self.text(sp(n.callee.span())).to_string();
                let (hint, fix) = match callee.as_str() {
                    "Map" => (
                        "new Map() is an empty Map and new Map(m) is a copy; building one from an array of pairs is not supported.",
                        "const counts = new Map<string, int>();",
                    ),
                    "Set" => (
                        "Instead of a Set use a Map<string, boolean> or includes on an array.",
                        "const seen: Map<string, boolean> = map.empty();",
                    ),
                    "Date" => ("Get the time from the clock: Clock capability with clock.nowMs().", "const now = clock.nowMs();"),
                    "RegExp" => ("Write regular expressions as literals.", "/^[a-z]+$/.test(s)"),
                    "Error" => ("Return errors as err(...) of a Result.", "return err(\"INVALID\");"),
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
                if m.optional {
                    self.optional_chain(span);
                }
                let obj = self.expr(&m.object);
                ExprKind::Field(Box::new(obj), m.property.name.as_str().to_string())
            }
            a::Expression::ComputedMemberExpression(m) => {
                if m.optional {
                    self.optional_chain(span);
                }
                let obj = self.expr(&m.object);
                let idx = self.expr(&m.expression);
                ExprKind::Index(Box::new(obj), Box::new(idx))
            }
            a::Expression::PrivateFieldExpression(_) => {
                self.err(Diagnostic::new("MARMOT-E103", span, "#private fields do not exist"));
                ExprKind::Var("this".into())
            }
            a::Expression::CallExpression(c) => return self.call(c, span),
            a::Expression::ChainExpression(_) => {
                self.optional_chain(span);
                ExprKind::Var("undefined".into())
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
                    other => {
                        self.err(unsupported(span, &format!("the `{}` operator", other.as_str())));
                        BinOp::Add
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
                        self.err(
                            Diagnostic::new("MARMOT-E101", span, "`??` does not exist in marmot")
                                .ts("Uses the right side when the left is null or undefined.")
                                .hint("Open an Option<T> with unwrapOr(o, fallback).")
                                .fix("unwrapOr(counts.get(word), 0)"),
                        );
                        BinOp::Or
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
                UnaryOperator::BitwiseNot => {
                    self.err(unsupported(span, "the `~` operator"));
                    ExprKind::Int(0)
                }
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
            a::Expression::ArrowFunctionExpression(_) | a::Expression::FunctionExpression(_) => {
                self.err(
                    Diagnostic::new("MARMOT-E113", span, "function values may only be arguments of standard functions")
                        .ts("Functions are stored in variables or returned.")
                        .hint("Declare named functions at module top level with function. Arrow functions are only arguments of calls such as items.map(...).")
                        .fix("function double(x: int): int { return x * 2; }"),
                );
                ExprKind::Int(0)
            }
            a::Expression::ClassExpression(_) => {
                self.err(
                    Diagnostic::new("MARMOT-E119", span, "class expressions do not exist")
                        .fix("Write a class declaration at module top level."),
                );
                ExprKind::Int(0)
            }
            a::Expression::AwaitExpression(_) | a::Expression::YieldExpression(_) => {
                self.err(
                    Diagnostic::new("MARMOT-E109", span, "`await` and `yield` do not exist")
                        .hint("I/O is written synchronously.")
                        .fix("const text = fs.readText(path);"),
                );
                ExprKind::Int(0)
            }
            a::Expression::TSAsExpression(_)
            | a::Expression::TSSatisfiesExpression(_)
            | a::Expression::TSTypeAssertion(_)
            | a::Expression::TSNonNullExpression(_)
            | a::Expression::TSInstantiationExpression(_) => {
                self.err(
                    Diagnostic::new("MARMOT-E110", span, "type assertions (as, !, satisfies, <T>x) do not exist")
                        .ts("as talks the type checker into a type.")
                        .hint("Types cannot be changed. Write the type on the variable, or open an Option or Json by its kind.")
                        .fix("const n: int = 0;"),
                );
                return match e {
                    a::Expression::TSAsExpression(x) => self.expr(&x.expression),
                    a::Expression::TSSatisfiesExpression(x) => self.expr(&x.expression),
                    a::Expression::TSNonNullExpression(x) => self.expr(&x.expression),
                    a::Expression::TSTypeAssertion(x) => self.expr(&x.expression),
                    _ => Expr::new(ExprKind::Int(0), span),
                };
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

    fn optional_chain(&mut self, span: Span) {
        self.err(
            Diagnostic::new("MARMOT-E101", span, "`?.` does not exist in marmot")
                .ts("Gives undefined when the value is null or undefined.")
                .hint("Values are always present. A value that may be missing is an Option<T>; open it by its kind.")
                .fix("if (found.kind === \"some\") { use(found.value); }"),
        );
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
            self.optional_chain(span);
        }
        let targs: Vec<Ty> = match &c.type_arguments {
            Some(ta) => ta.params.iter().map(|t| self.ty(t)).collect(),
            None => Vec::new(),
        };
        let args = self.args(&c.arguments);
        let kind = match &c.callee {
            a::Expression::Identifier(id) => {
                let name = id.name.as_str();
                if FORBIDDEN_GLOBALS.contains(&name) {
                    let mut d = global_diag(name, sp(id.span));
                    // `String(x)` is the template `${x}` (both use ToString)
                    if let (true, [arg]) = (name == "String", c.arguments.as_slice()) {
                        if !matches!(arg, a::Argument::SpreadElement(_)) {
                            d = d.edit(Edit::new(span).t("`${").s(sp(arg.span())).t("}`"));
                        }
                    }
                    self.err(d);
                }
                ExprKind::Call { name: name.to_string(), args, targs }
            }
            a::Expression::StaticMemberExpression(m) => {
                if m.optional {
                    self.optional_chain(span);
                }
                let recv = self.expr(&m.object);
                ExprKind::Method { recv: Box::new(recv), name: m.property.name.as_str().to_string(), args, targs }
            }
            a::Expression::Super(_) => {
                self.err(Diagnostic::new("MARMOT-E103", span, "`super` does not exist"));
                ExprKind::Int(0)
            }
            other => {
                self.err(
                    Diagnostic::new("MARMOT-E113", sp(other.span()), "function values cannot be called")
                        .hint("Call only top-level functions and standard functions.")
                        .fix("doThing(x)"),
                );
                ExprKind::Int(0)
            }
        };
        Expr::new(kind, span)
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
        let ret = f.return_type.as_ref().map(|t| self.ty(&t.type_annotation));
        let body = match &f.body {
            a::ArrowFunctionBody::FunctionBody(b) => LambdaBody::Block(self.block(&b.statements)),
            other => match other.as_expression() {
                Some(x) => LambdaBody::Expr(Box::new(self.expr(x))),
                None => LambdaBody::Block(Vec::new()),
            },
        };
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
        StmtKind::ForOf { body, .. } | StmtKind::ForRange { body, .. } => body.iter().any(stmt_returns),
        _ => false,
    }
}

pub fn block_exits(b: &Block) -> bool {
    b.iter().any(stmt_exits)
}

fn stmt_exits(s: &Stmt) -> bool {
    match &s.kind {
        StmtKind::Return(_) | StmtKind::Continue => true,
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
"#;
        assert_eq!(codes(src), Vec::<&str>::new());
    }

    #[test]
    fn rejects_forbidden_syntax_with_codes() {
        let cases: &[(&str, &str)] = &[
            ("function f(x: any): int { return 1; }", "MARMOT-E100"),
            ("function f(): int { const x = null; return 1; }", "MARMOT-E101"),
            ("function f(x: Option<int>): int { return x?.value; }", "MARMOT-E101"),
            ("function f(): int { throw 1; }", "MARMOT-E102"),
            ("class A extends B {}", "MARMOT-E119"),
            ("interface A { x: int }", "MARMOT-E103"),
            ("function f(a: int): boolean { return a == 1; }", "MARMOT-E104"),
            ("function f(a: number): int { return 1; }", "MARMOT-E105"),
            ("function f(a: int[]): int { a.push(1); return 1; }", ""),
            ("type P = { x: int }; type Q = { p: P }; function f(q: Q): int { q.p.x = 1; return 1; }", "MARMOT-E106"),
            ("function f(): int { return parseInt(\"1\"); }", "MARMOT-E108"),
            ("async function f(): int { return 1; }", "MARMOT-E109"),
            ("enum E { A }", "MARMOT-E110"),
            ("function f(a: int): int { return a as int; }", "MARMOT-E110"),
            ("import { x } from \"y\";", "MARMOT-E111"),
            ("function f(): int { var x = 1; return x; }", "MARMOT-E112"),
            ("const g = (x: int) => x;", "MARMOT-E113"),
            ("function f(): boolean { return /a/g.test(\"a\"); }", "MARMOT-E115"),
            ("function f<T extends string>(x: T): T { return x; }", "MARMOT-E116"),
            ("function f(: int {", "MARMOT-E199"),
            ("function f(): int { console.log(1); return 1; }", "MARMOT-E300"),
            ("function f(): int { while (true) {} return 1; }", "MARMOT-E400"),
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
