use super::*;

impl<'s> Lower<'s> {
    // ---------- top level ----------

    pub(crate) fn top(&mut self, stmt: &Statement, items: &mut Vec<Item>) {
        self.top_item(stmt, items);
        items.extend(std::mem::take(&mut self.hoisted).into_iter().map(Item::Fn));
    }

    pub(crate) fn top_item(&mut self, stmt: &Statement, items: &mut Vec<Item>) {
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
    pub(crate) fn import(&mut self, d: &a::ImportDeclaration) -> Option<Import> {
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
        Some(Import { names, from, span, worker: false })
    }

    pub(crate) fn decl(&mut self, d: &a::Declaration, exported: bool, items: &mut Vec<Item>) {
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

    /// `enum E { A = "a" }` (a string enum: E is the union of its strings) or `enum E { A, B = 5 }`
    /// (integers counting up from 0: E is int). Mixed and computed members are refused.
    pub(crate) fn enum_decl(&mut self, e: &a::TSEnumDeclaration, exported: bool) -> Option<TypeDef> {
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
}
