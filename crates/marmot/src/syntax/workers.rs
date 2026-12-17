//! `new Worker(new URL("./w.marmot.ts", import.meta.url), { type: "module" }, …capabilities)`.
//!
//! The worker module is loaded like an import (an `Import` with no names, marked `worker`) and
//! the expression becomes `#worker.new` whose first argument names the module (the linker turns
//! it into that module's `onmessage`). The URL must be the module form TS bundlers and Deno use
//! (`new URL(…, import.meta.url)`, `.href` allowed): a plain string is resolved against the page,
//! not this file, so it is refused with the fix. `{ type: "module" }` is required: a classic
//! worker cannot `export`, and Deno refuses classic workers too. Capabilities the worker's
//! `onmessage` takes follow the options (the parent must hold them; a marmot rule, as for every
//! capability).

use super::*;

impl Lower<'_> {
    pub(crate) fn new_worker(&mut self, n: &a::NewExpression, span: Span) -> ExprKind {
        let shape = |d: Diagnostic| {
            d.ts("new Worker(url, { type: \"module\" }) runs a module file on its own thread.")
                .hint("The module exports function onmessage(e: MessageEvent<In>, self: DedicatedWorkerGlobalScope<Out>, …capabilities). Pass those capabilities after the options.")
                .fix("const w = new Worker(new URL(\"./square.marmot.ts\", import.meta.url), { type: \"module\" });")
        };
        let fail = |l: &mut Self, d: Diagnostic| {
            l.err(shape(d));
            ExprKind::Var("new".into())
        };
        let args: Vec<&a::Argument> = n.arguments.iter().collect();
        if args.iter().any(|x| matches!(x, a::Argument::SpreadElement(_))) || args.is_empty() {
            return fail(
                self,
                Diagnostic::new("MARMOT-E113", span, "new Worker takes a module URL and { type: \"module\" }"),
            );
        }
        let Some(url) = args[0].as_expression() else {
            return fail(self, Diagnostic::new("MARMOT-E113", span, "new Worker takes a module URL"));
        };
        let from = match self.worker_url(url) {
            Ok(f) => f,
            Err(d) => return fail(self, *d),
        };
        match args.get(1).and_then(|x| x.as_expression()) {
            Some(a::Expression::ObjectExpression(o)) if self.module_options(o) => {}
            Some(other) => {
                let at = sp(other.span());
                return fail(
                    self,
                    Diagnostic::new("MARMOT-E113", at, "the worker options must be { type: \"module\" }")
                        .edit(Edit::new(at).t("{ type: \"module\" }")),
                );
            }
            None => {
                let end = sp(url.span()).end;
                return fail(
                    self,
                    Diagnostic::new(
                        "MARMOT-E113",
                        span,
                        "new Worker needs { type: \"module\" } (a classic worker cannot import or export)",
                    )
                    .edit(Edit::new(Span::new(end, end)).t(", { type: \"module\" }")),
                );
            }
        }
        let path = Expr::new(ExprKind::Str(from.clone()), sp(url.span()));
        let mut all = vec![path];
        for x in &args[2..] {
            if let Some(e) = x.as_expression() {
                all.push(self.expr(e));
            }
        }
        self.worker_imports.push(Import { names: Vec::new(), from, span: sp(url.span()), worker: true });
        ExprKind::StdCall { name: "#worker.new".into(), args: all, targs: Vec::new() }
    }

    /// `new URL("./w.marmot.ts", import.meta.url)` (or its `.href`): the module path.
    fn worker_url(&mut self, url: &a::Expression) -> Result<String, Box<Diagnostic>> {
        let at = sp(url.span());
        let inner = match url {
            a::Expression::StaticMemberExpression(m) if m.property.name.as_str() == "href" => &m.object,
            other => other,
        };
        let lit = |e: &a::Expression| match e {
            a::Expression::StringLiteral(s) => s.value.as_str().map(str::to_string),
            _ => None,
        };
        let path = match inner {
            a::Expression::NewExpression(u)
                if matches!(&u.callee, a::Expression::Identifier(id) if id.name.as_str() == "URL")
                    && u.arguments.len() == 2 =>
            {
                let p = u.arguments[0].as_expression().and_then(lit);
                let meta = matches!(u.arguments[1].as_expression(), Some(a::Expression::StaticMemberExpression(m))
                    if m.property.name.as_str() == "url"
                        && matches!(&m.object, a::Expression::ImportMeta(_)));
                match (p, meta) {
                    (Some(p), true) => p,
                    _ => {
                        return Err(Box::new(Diagnostic::new(
                            "MARMOT-E113",
                            at,
                            "the worker URL must be new URL(\"./file.marmot.ts\", import.meta.url)",
                        )))
                    }
                }
            }
            a::Expression::StringLiteral(_) => {
                let p = lit(inner).unwrap_or_default();
                return Err(Box::new(Diagnostic::new(
                    "MARMOT-E113",
                    at,
                    "a worker URL string is resolved against the page, not this file: use new URL(…, import.meta.url)",
                )
                .edit(Edit::new(at).t(format!("new URL({}, import.meta.url)", crate::json::quote(&p))))));
            }
            _ => {
                return Err(Box::new(Diagnostic::new(
                    "MARMOT-E113",
                    at,
                    "the worker URL must be new URL(\"./file.marmot.ts\", import.meta.url) with a string literal",
                )))
            }
        };
        if !(path.starts_with("./") || path.starts_with("../")) || !path.ends_with(".marmot.ts") {
            let mut d = Diagnostic::new(
                "MARMOT-E113",
                at,
                format!("the worker module must be a relative path to a .marmot.ts file (got \"{path}\")"),
            );
            if let Some(base) = path.strip_suffix(".ts").or_else(|| path.strip_suffix(".js")) {
                if !base.ends_with(".marmot") {
                    let rel = if base.starts_with('.') { base.to_string() } else { format!("./{base}") };
                    d = d.hint(format!("Write \"{rel}.marmot.ts\"."));
                }
            }
            return Err(Box::new(d));
        }
        Ok(path)
    }

    /// `{ type: "module" }` and nothing else.
    fn module_options(&mut self, o: &a::ObjectExpression) -> bool {
        o.properties.len() == 1
            && o.properties.iter().all(|p| match p {
                a::ObjectPropertyKind::ObjectProperty(p) => {
                    matches!(&p.key, a::PropertyKey::StaticIdentifier(k) if k.name.as_str() == "type")
                        && matches!(&p.value, a::Expression::StringLiteral(s) if s.value.as_str() == Some("module"))
                }
                _ => false,
            })
    }
}
