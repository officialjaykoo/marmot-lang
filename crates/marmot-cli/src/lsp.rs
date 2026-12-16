//! `marmot lsp`: a language server over standard input and output (no network, hard
//! constraint 1). It wraps the verifier: diagnostics as you type, the type under the cursor
//! (hover), go to definition, and completion. Synchronous (`lsp-server`, the crate
//! rust-analyzer uses): one request at a time, no async runtime.

use std::collections::HashMap;
use std::str::FromStr;

use lsp_server::{Connection, Message, Notification, Request, Response};
use lsp_types::{
    CompletionItem, CompletionItemKind, CompletionOptions, CompletionParams, Diagnostic, DiagnosticSeverity,
    GotoDefinitionParams, Hover, HoverContents, HoverParams, Location, MarkupContent, MarkupKind, NumberOrString,
    OneOf, Position, PublishDiagnosticsParams, Range, ServerCapabilities, TextDocumentSyncCapability,
    TextDocumentSyncKind, Uri,
};
use marmot::check::Checker;
use marmot::ir::{local_name, Block, Expr, ExprKind, FnDef, ForPat, Item, LambdaBody, RecField, StmtKind, Ty, QUAL};
use marmot::program::{NameKind, Program};
use marmot::reference::{self, At, Recv};

use crate::packages;

/// The checked program of one open document (its entry), kept for hover and completion.
struct Analysis {
    prog: Program,
    checker: Checker,
    /// Inferred effects (empty while the program has errors).
    effects: marmot::effects::Effects,
}

struct State {
    /// Open documents: URI → text.
    docs: HashMap<String, String>,
    /// URI → last analysis whose entry parsed (completion works on text that does not parse).
    last: HashMap<String, Analysis>,
}

pub fn run() -> u8 {
    let (conn, io) = Connection::stdio();
    let caps = ServerCapabilities {
        text_document_sync: Some(TextDocumentSyncCapability::Kind(TextDocumentSyncKind::FULL)),
        hover_provider: Some(true.into()),
        definition_provider: Some(OneOf::Left(true)),
        completion_provider: Some(CompletionOptions {
            trigger_characters: Some(vec![".".into()]),
            ..Default::default()
        }),
        ..Default::default()
    };
    let caps = serde_json::to_value(caps).unwrap_or_default();
    if conn.initialize(caps).is_err() {
        return 2;
    }
    let mut st = State { docs: HashMap::new(), last: HashMap::new() };
    for msg in &conn.receiver {
        match msg {
            Message::Request(req) => {
                if conn.handle_shutdown(&req).unwrap_or(true) {
                    break;
                }
                let resp = st.request(req);
                let _ = conn.sender.send(Message::Response(resp));
            }
            Message::Notification(n) => {
                for p in st.notification(n) {
                    let note = Notification::new("textDocument/publishDiagnostics".into(), p);
                    let _ = conn.sender.send(Message::Notification(note));
                }
            }
            Message::Response(_) => {}
        }
    }
    drop(conn);
    match io.join() {
        Ok(()) => 0,
        Err(_) => 1,
    }
}

// ---------- positions (LSP counts UTF-16 units; spans are UTF-8 byte offsets) ----------

fn to_pos(src: &str, off: u32) -> Position {
    let off = (off as usize).min(src.len());
    let before = &src[..floor(src, off)];
    let line = before.matches('\n').count() as u32;
    let start = before.rfind('\n').map_or(0, |i| i + 1);
    Position::new(line, before[start..].encode_utf16().count() as u32)
}

fn floor(src: &str, mut i: usize) -> usize {
    while i > 0 && !src.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn to_offset(src: &str, p: Position) -> u32 {
    let mut start = 0;
    for _ in 0..p.line {
        match src[start..].find('\n') {
            Some(i) => start += i + 1,
            None => return src.len() as u32,
        }
    }
    let mut units = 0;
    for (i, c) in src[start..].char_indices() {
        if units >= p.character as usize || c == '\n' {
            return (start + i) as u32;
        }
        units += c.len_utf16();
    }
    src.len() as u32
}

fn range(src: &str, start: u32, end: u32) -> Range {
    Range::new(to_pos(src, start), to_pos(src, end))
}

// ---------- URIs ----------

/// `file:///c%3A/a/b.marmot.ts` → `c:/a/b.marmot.ts`; `file:///home/a.marmot.ts` → `/home/a.marmot.ts`.
fn uri_path(uri: &str) -> Option<String> {
    let rest = uri.strip_prefix("file://")?;
    let p = percent_encoding::percent_decode_str(rest).decode_utf8().ok()?.to_string();
    let b = p.as_bytes();
    if b.len() > 2 && b[0] == b'/' && b[1].is_ascii_alphabetic() && b[2] == b':' {
        return Some(p[1..].to_string());
    }
    Some(p)
}

fn path_uri(path: &str) -> Option<Uri> {
    let p = path.replace('\\', "/");
    let p = if p.starts_with('/') { p } else { format!("/{p}") };
    let enc = percent_encoding::utf8_percent_encode(&p, &URI_SET).to_string();
    Uri::from_str(&format!("file://{enc}")).ok()
}

const URI_SET: percent_encoding::AsciiSet =
    percent_encoding::NON_ALPHANUMERIC.remove(b'/').remove(b'-').remove(b'_').remove(b'.').remove(b'~').remove(b':');

fn same_path(a: &str, b: &str) -> bool {
    let n = |s: &str| marmot::program::normalize(s).to_lowercase();
    if cfg!(windows) {
        n(a) == n(b)
    } else {
        marmot::program::normalize(a) == marmot::program::normalize(b)
    }
}

// ---------- requests and notifications ----------

impl State {
    fn notification(&mut self, n: Notification) -> Vec<serde_json::Value> {
        let doc = |v: &serde_json::Value| v.pointer("/textDocument/uri").and_then(|u| u.as_str()).map(String::from);
        match n.method.as_str() {
            "textDocument/didOpen" => {
                let (Some(uri), Some(text)) =
                    (doc(&n.params), n.params.pointer("/textDocument/text").and_then(|t| t.as_str()))
                else {
                    return Vec::new();
                };
                self.docs.insert(uri.clone(), text.to_string());
                self.check_open()
            }
            "textDocument/didChange" => {
                let Some(uri) = doc(&n.params) else { return Vec::new() };
                // full sync: the last change is the whole text
                let text = n
                    .params
                    .pointer("/contentChanges")
                    .and_then(|c| c.as_array())
                    .and_then(|c| c.last())
                    .and_then(|c| c.get("text"))
                    .and_then(|t| t.as_str());
                if let Some(t) = text {
                    self.docs.insert(uri, t.to_string());
                }
                // a change can break or fix the files that import this one
                self.check_open()
            }
            "textDocument/didClose" => {
                let Some(uri) = doc(&n.params) else { return Vec::new() };
                self.docs.remove(&uri);
                self.last.remove(&uri);
                let clear = PublishDiagnosticsParams {
                    uri: match Uri::from_str(&uri) {
                        Ok(u) => u,
                        Err(_) => return Vec::new(),
                    },
                    diagnostics: Vec::new(),
                    version: None,
                };
                vec![serde_json::to_value(clear).unwrap_or_default()]
            }
            _ => Vec::new(),
        }
    }

    /// Checks every open document (each as the entry of its program) and returns the
    /// `publishDiagnostics` parameters, in URI order.
    fn check_open(&mut self) -> Vec<serde_json::Value> {
        let mut uris: Vec<String> = self.docs.keys().cloned().collect();
        uris.sort();
        let mut out = Vec::new();
        for uri in uris {
            let Some(a) = self.analyze(&uri) else { continue };
            let entry = &a.prog.files[a.prog.entry];
            let diags: Vec<Diagnostic> = a.prog.diags[a.prog.entry].iter().map(|d| lsp_diag(&entry.src, d)).collect();
            let parsed = !a.prog.diags[a.prog.entry].iter().any(|d| d.code == "MARMOT-E199");
            if let Ok(u) = Uri::from_str(&uri) {
                let p = PublishDiagnosticsParams { uri: u, diagnostics: diags, version: None };
                out.push(serde_json::to_value(p).unwrap_or_default());
            }
            if parsed || !self.last.contains_key(&uri) {
                self.last.insert(uri, a);
            }
        }
        out
    }

    fn analyze(&self, uri: &str) -> Option<Analysis> {
        let path = uri_path(uri)?;
        if !path.ends_with(".marmot.ts") {
            return None;
        }
        let pk = packages::resolve(&path).unwrap_or_default();
        let open: Vec<(String, &String)> = self.docs.iter().filter_map(|(u, t)| Some((uri_path(u)?, t))).collect();
        let read = |p: &str| -> Result<String, String> {
            if let Some((_, t)) = open.iter().find(|(q, _)| same_path(q, p)) {
                return Ok((*t).clone());
            }
            packages::read(&pk, p)
        };
        let ext = packages::infos(&pk).and_then(|i| packages::extensions(&i)).unwrap_or_default();
        let mut prog = marmot::program::load_with(&path, &read, &ext).ok()?;
        let mut checker = Checker::new();
        checker.check_program(&mut prog);
        for (m, d) in std::mem::take(&mut checker.diags) {
            prog.diags[m].push(d);
        }
        // missing permissions of marmot.json (E304), as `marmot check` reports them
        let policy = packages::manifest_for(&path)
            .and_then(|m| marmot::effects::Policy::parse(&m, &std::fs::read_to_string(&m).ok()?).ok());
        let effects =
            if prog.error_count() == 0 { marmot::effects::infer(&prog) } else { marmot::effects::Effects::default() };
        if let Some(policy) = policy.filter(|_| prog.error_count() == 0) {
            for (m, d) in marmot::effects::enforce(&prog, &effects, &policy) {
                prog.diags[m].push(d);
            }
        }
        for diags in &mut prog.diags {
            marmot::diag::sort(diags);
            diags.dedup_by(|a, b| a.code == b.code && a.span == b.span);
        }
        Some(Analysis { prog, checker, effects })
    }

    fn request(&mut self, req: Request) -> Response {
        let result = match req.method.as_str() {
            "textDocument/hover" => serde_json::from_value::<HoverParams>(req.params)
                .ok()
                .and_then(|p| {
                    let tp = p.text_document_position_params;
                    self.hover(tp.text_document.uri.as_str(), tp.position)
                })
                .map(|h| serde_json::to_value(h).unwrap_or_default()),
            "textDocument/definition" => serde_json::from_value::<GotoDefinitionParams>(req.params)
                .ok()
                .and_then(|p| {
                    let tp = p.text_document_position_params;
                    self.definition(tp.text_document.uri.as_str(), tp.position)
                })
                .map(|l| serde_json::to_value(l).unwrap_or_default()),
            "textDocument/completion" => serde_json::from_value::<CompletionParams>(req.params).ok().map(|p| {
                let tp = p.text_document_position;
                serde_json::to_value(self.complete(tp.text_document.uri.as_str(), tp.position)).unwrap_or_default()
            }),
            _ => None,
        };
        Response::new_ok(req.id, result.unwrap_or(serde_json::Value::Null))
    }

    fn hover(&self, uri: &str, pos: Position) -> Option<Hover> {
        let a = self.last.get(uri)?;
        let entry = &a.prog.files[a.prog.entry];
        let off = to_offset(&entry.src, pos);
        // on the `while` / `do` keyword: why the loop ends (or that it is not shown)
        for (m, span, note) in &a.checker.loop_notes {
            let rest = entry.src.get(span.start as usize..).unwrap_or("");
            let kw = if rest.starts_with("while") { 5 } else { 2 };
            if *m == a.prog.entry && span.start <= off && off < span.start + kw {
                return Some(Hover {
                    contents: HoverContents::Markup(MarkupContent { kind: MarkupKind::Markdown, value: note.clone() }),
                    range: Some(range(&entry.src, span.start, span.start + kw)),
                });
            }
        }
        let module = &a.prog.modules[a.prog.entry];
        let e = smallest_expr(module_exprs(module), off)?;
        let mut text = format!("```ts\n{}\n```", e.ty.show());
        if let ExprKind::Call { name, .. } = &e.kind {
            if let Some((_, f)) = find_fn(&a.prog, name) {
                text = format!("```ts\n{}\n```", fn_sig(f));
                // what it does to the outside world (inferred)
                if let Some(eff) = a.effects.fns.get(name) {
                    let names: Vec<String> = f.params.iter().map(|p| p.name.clone()).collect();
                    let mut shown: Vec<String> =
                        eff.atoms.keys().map(|x| marmot::effects::show_atom(x, &names)).collect();
                    shown.extend(
                        eff.calls
                            .keys()
                            .map(|c| format!("calls {}", names.get(c.fparam as usize).map_or("?", |n| n.as_str()))),
                    );
                    shown.dedup();
                    let shown = if shown.is_empty() { "(pure)".to_string() } else { shown.join(", ") };
                    text.push_str(&format!("\n\neffects: {shown}"));
                }
            }
        }
        Some(Hover {
            contents: HoverContents::Markup(MarkupContent { kind: MarkupKind::Markdown, value: text }),
            range: Some(range(&entry.src, e.span.start, e.span.end)),
        })
    }

    fn definition(&self, uri: &str, pos: Position) -> Option<Location> {
        let a = self.last.get(uri)?;
        let p = &a.prog;
        let entry = &p.files[p.entry];
        let off = to_offset(&entry.src, pos);
        let module = &p.modules[p.entry];
        let e = smallest_expr(module_exprs(module), off)?;
        let at = |m: usize, start: u32, end: u32| {
            let f = &p.files[m];
            Some(Location { uri: path_uri(&f.path)?, range: range(&f.src, start, end) })
        };
        match &e.kind {
            ExprKind::Call { name, .. } => {
                let (m, f) = find_fn(p, name)?;
                if let Some(class) = f.name.strip_suffix(".new") {
                    // `new P(…)`: the class
                    for it in &p.modules[m].items {
                        if let Item::Type(t) = it {
                            if t.name == class {
                                return at(m, t.span.start, t.span.end);
                            }
                        }
                    }
                }
                at(m, f.span.start, f.span.end)
            }
            ExprKind::Var(x) => {
                // a local or parameter of the enclosing function, declared before
                let f = module.items.iter().find_map(|it| match it {
                    Item::Fn(f) if f.span.start <= off && off <= f.span.end => Some(f),
                    _ => None,
                });
                if let Some(f) = f {
                    let mut best: Option<(u32, u32)> = None;
                    for prm in &f.params {
                        if &prm.name == x {
                            best = Some((prm.span.start, prm.span.end));
                        }
                    }
                    for_lets(&f.body, &mut |name, s, ty| {
                        let _ = ty;
                        if name == x && s.0 < off {
                            best = Some(s);
                        }
                    });
                    if let Some((s, t)) = best {
                        return at(p.entry, s, t);
                    }
                }
                // a module constant, here or imported
                let (m, name) = match p.imports[p.entry].get(x) {
                    Some((t, NameKind::Const)) => (*t, x.clone()),
                    _ => (p.entry, x.clone()),
                };
                p.modules[m].items.iter().find_map(|it| match it {
                    Item::Const(c) if c.name == name => at(m, c.span.start, c.span.end),
                    _ => None,
                })
            }
            _ => None,
        }
    }

    fn complete(&self, uri: &str, pos: Position) -> Vec<CompletionItem> {
        let Some(text) = self.docs.get(uri) else { return Vec::new() };
        let off = to_offset(text, pos) as usize;
        let before = &text[..floor(text, off)];
        let ident = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
        let prefix_start = before.trim_end_matches(ident).len();
        let head = &before[..prefix_start];
        let mut items = Vec::new();
        if let Some(recv_end) = head.strip_suffix('.') {
            let recv = &recv_end[recv_end.trim_end_matches(ident).len()..];
            if marmot::std::NAMESPACES.contains(&recv) {
                for x in reference::ENTRIES {
                    if matches!(x.at, At::Ns(n) | At::Const(n) if n == recv) {
                        items.push(entry_item(x, CompletionItemKind::FUNCTION));
                    }
                }
                return items;
            }
            if let Some(a) = self.last.get(uri) {
                if let Some(t) = a.var_ty(recv, off as u32) {
                    a.members(&t, &mut items);
                }
            }
            return items;
        }
        for k in [
            "const",
            "let",
            "function",
            "return",
            "if",
            "else",
            "for",
            "of",
            "switch",
            "case",
            "default",
            "break",
            "continue",
            "type",
            "class",
            "new",
            "export",
            "import",
            "from",
            "readonly",
            "constructor",
            "true",
            "false",
        ] {
            items.push(item(k, CompletionItemKind::KEYWORD, None, None));
        }
        for ns in marmot::std::NAMESPACES {
            items.push(item(ns, CompletionItemKind::MODULE, None, None));
        }
        for x in reference::ENTRIES {
            if matches!(x.at, At::Global) {
                items.push(entry_item(x, CompletionItemKind::FUNCTION));
            }
        }
        if let Some(a) = self.last.get(uri) {
            let p = &a.prog;
            for it in &p.modules[p.entry].items {
                let (name, kind) = match it {
                    Item::Fn(f) => (&f.name, CompletionItemKind::FUNCTION),
                    Item::Type(t) if t.class.is_some() => (&t.name, CompletionItemKind::CLASS),
                    Item::Type(t) => (&t.name, CompletionItemKind::STRUCT),
                    Item::Const(c) => (&c.name, CompletionItemKind::CONSTANT),
                };
                if !name.contains('.') {
                    items.push(item(name, kind, None, None));
                }
            }
            for name in p.imports[p.entry].keys() {
                items.push(item(name, CompletionItemKind::REFERENCE, None, None));
            }
            if let Some(f) = a.enclosing(off as u32) {
                for prm in &f.params {
                    items.push(item(&prm.name, CompletionItemKind::VARIABLE, Some(prm.ty.show()), None));
                }
                for_lets(&f.body, &mut |name, s, ty| {
                    if s.0 < off as u32 {
                        items.push(item(name, CompletionItemKind::VARIABLE, ty.map(|t| t.show()), None));
                    }
                });
            }
        }
        items
    }
}

impl Analysis {
    fn enclosing(&self, off: u32) -> Option<&FnDef> {
        let items = &self.prog.modules[self.prog.entry].items;
        let fns = || {
            items.iter().filter_map(|it| match it {
                Item::Fn(f) => Some(f),
                _ => None,
            })
        };
        fns().find(|f| f.span.start <= off && off <= f.span.end).or_else(|| fns().next_back())
    }

    /// The type of the variable `name` where the cursor is (from the last analysis).
    fn var_ty(&self, name: &str, off: u32) -> Option<Ty> {
        let f = self.enclosing(off)?;
        let mut found = f.params.iter().find(|p| p.name == name).map(|p| p.ty.clone());
        for_lets(&f.body, &mut |n, _, ty| {
            if n == name {
                if let Some(t) = ty {
                    found = Some(t.clone());
                }
            }
        });
        found.or_else(|| {
            self.prog.modules[self.prog.entry].items.iter().find_map(|it| match it {
                Item::Const(c) if c.name == name => c.ty.clone(),
                _ => None,
            })
        })
    }

    /// Fields, class methods and std methods of a value of type `t`.
    fn members(&self, t: &Ty, out: &mut Vec<CompletionItem>) {
        if let Ty::Cap(c) = t {
            for x in reference::ENTRIES {
                if matches!(x.at, At::Cap(k) if k == *c) {
                    out.push(entry_item(x, CompletionItemKind::METHOD));
                }
            }
            return;
        }
        if let Ty::Named(q) | Ty::App(q, _) = t {
            // class methods: functions `P.m` in the class's module
            let (file, class) = q.rsplit_once(QUAL).unwrap_or(("", q));
            for (m, f) in self.prog.files.iter().enumerate() {
                if f.id != file {
                    continue;
                }
                for it in &self.prog.modules[m].items {
                    if let Item::Fn(f) = it {
                        if let Some(meth) = f.name.strip_prefix(&format!("{class}.")) {
                            if meth != "new" {
                                out.push(item(meth, CompletionItemKind::METHOD, Some(fn_sig(f)), None));
                            }
                        }
                    }
                }
            }
        }
        let r = self.checker.resolve(t);
        if let Ty::Record(fs) = &r {
            for (n, ft) in fs {
                out.push(item(n, CompletionItemKind::FIELD, Some(ft.show()), None));
            }
        }
        let recvs: &[Recv] = match &r {
            Ty::Str | Ty::StrLit(_) => &[Recv::Str],
            Ty::Int => &[Recv::Int],
            Ty::Float => &[Recv::Float],
            Ty::Regex => &[Recv::Regex],
            Ty::Array(x) if matches!(**x, Ty::Array(_)) => &[Recv::Arr, Recv::ArrArr],
            Ty::Array(_) => &[Recv::Arr],
            Ty::Map(..) => &[Recv::Map],
            _ => &[],
        };
        for x in reference::ENTRIES {
            if matches!(x.at, At::Method(k) | At::Prop(k) if recvs.contains(&k)) {
                let kind =
                    if matches!(x.at, At::Prop(_)) { CompletionItemKind::PROPERTY } else { CompletionItemKind::METHOD };
                out.push(entry_item(x, kind));
            }
        }
    }
}

// ---------- helpers ----------

fn item(label: &str, kind: CompletionItemKind, detail: Option<String>, doc: Option<String>) -> CompletionItem {
    CompletionItem {
        label: label.to_string(),
        kind: Some(kind),
        detail,
        documentation: doc
            .map(|d| lsp_types::Documentation::MarkupContent(MarkupContent { kind: MarkupKind::Markdown, value: d })),
        ..Default::default()
    }
}

fn entry_item(x: &reference::Entry, kind: CompletionItemKind) -> CompletionItem {
    let doc = if x.ts.is_empty() { x.doc.to_string() } else { format!("{}\n\nDiffers from TS: {}", x.doc, x.ts) };
    item(x.name, kind, reference::signature(x).ok(), Some(doc))
}

fn lsp_diag(src: &str, d: &marmot::diag::Diagnostic) -> Diagnostic {
    let mut msg = d.message.clone();
    for (label, v) in [("in TS", &d.ts_habit), ("in marmot", &d.hint), ("fix", &d.fix)] {
        if let Some(v) = v {
            msg.push_str(&format!("\n{label}: {v}"));
        }
    }
    Diagnostic {
        range: range(src, d.span.start, d.span.end.max(d.span.start)),
        severity: Some(if d.warning { DiagnosticSeverity::WARNING } else { DiagnosticSeverity::ERROR }),
        code: Some(NumberOrString::String(d.code.to_string())),
        source: Some("marmot".into()),
        message: msg,
        ..Default::default()
    }
}

/// `file#name` → (module, function).
fn find_fn<'p>(p: &'p Program, q: &str) -> Option<(usize, &'p FnDef)> {
    let (file, name) = q.rsplit_once(QUAL)?;
    let m = p.files.iter().position(|f| f.id == file)?;
    p.modules[m].items.iter().find_map(|it| match it {
        Item::Fn(f) if f.name == name => Some((m, f)),
        _ => None,
    })
}

fn fn_sig(f: &FnDef) -> String {
    let ps: Vec<String> = f.params.iter().map(|p| format!("{}: {}", p.name, p.ty.show())).collect();
    format!("function {}({}): {}", local_name(&f.name), ps.join(", "), f.ret.show())
}

/// Every expression of the module (function bodies and constants), outermost first.
fn module_exprs(m: &marmot::ir::Module) -> Vec<&Expr> {
    let mut out = Vec::new();
    for it in &m.items {
        match it {
            Item::Fn(f) => block_exprs(&f.body, &mut out),
            Item::Const(c) => expr_tree(&c.value, &mut out),
            Item::Type(_) => {}
        }
    }
    out
}

fn smallest_expr(all: Vec<&Expr>, off: u32) -> Option<&Expr> {
    all.into_iter()
        .filter(|e| e.span.start <= off && off <= e.span.end && e.span.end > e.span.start)
        .min_by_key(|e| e.span.end - e.span.start)
}

fn block_exprs<'a>(b: &'a Block, out: &mut Vec<&'a Expr>) {
    for s in b {
        match &s.kind {
            StmtKind::Let { value, .. } | StmtKind::Assign { value, .. } => expr_tree(value, out),
            StmtKind::Return(e) | StmtKind::Expr(e) | StmtKind::Throw(e) => expr_tree(e, out),
            StmtKind::Try { body, catch, finally } => {
                block_exprs(body, out);
                if let Some(c) = catch {
                    block_exprs(&c.body, out);
                }
                if let Some(f) = finally {
                    block_exprs(f, out);
                }
            }
            StmtKind::If { cond, then, els } => {
                expr_tree(cond, out);
                block_exprs(then, out);
                if let Some(e) = els {
                    block_exprs(e, out);
                }
            }
            StmtKind::Switch { on, cases, default } => {
                expr_tree(on, out);
                for c in cases {
                    block_exprs(&c.body, out);
                }
                if let Some(d) = default {
                    block_exprs(d, out);
                }
            }
            StmtKind::ForOf { iter, body, .. } => {
                expr_tree(iter, out);
                block_exprs(body, out);
            }
            StmtKind::ForRange { start, end, body, .. } => {
                expr_tree(start, out);
                expr_tree(end, out);
                block_exprs(body, out);
            }
            StmtKind::While { cond, body, .. } => {
                expr_tree(cond, out);
                block_exprs(body, out);
            }
            StmtKind::Break | StmtKind::Continue => {}
        }
    }
}

fn expr_tree<'a>(e: &'a Expr, out: &mut Vec<&'a Expr>) {
    out.push(e);
    match &e.kind {
        ExprKind::Template { exprs, .. } => exprs.iter().for_each(|x| expr_tree(x, out)),
        ExprKind::Field(x, _) | ExprKind::Unary(_, x) => expr_tree(x, out),
        ExprKind::Index(a, b) | ExprKind::Binary(_, a, b) => {
            expr_tree(a, out);
            expr_tree(b, out);
        }
        ExprKind::Call { args, .. } | ExprKind::StdCall { args, .. } => args.iter().for_each(|x| expr_tree(x, out)),
        ExprKind::Method { recv, args, .. } => {
            expr_tree(recv, out);
            args.iter().for_each(|x| expr_tree(x, out));
        }
        ExprKind::Record(fs) => {
            for f in fs {
                match f {
                    RecField::Field(_, v) | RecField::Spread(v) => expr_tree(v, out),
                }
            }
        }
        ExprKind::Array(xs) => {
            for x in xs {
                match x {
                    marmot::ir::ArrElem::Item(v) | marmot::ir::ArrElem::Spread(v) => expr_tree(v, out),
                }
            }
        }
        ExprKind::Cond(a, b, c) => {
            expr_tree(a, out);
            expr_tree(b, out);
            expr_tree(c, out);
        }
        ExprKind::Lambda { body, .. } => match body {
            LambdaBody::Expr(x) => expr_tree(x, out),
            LambdaBody::Block(b) => block_exprs(b, out),
        },
        ExprKind::FnValue { lambda, .. } => expr_tree(lambda, out),
        ExprKind::Apply { callee, args } => {
            expr_tree(callee, out);
            args.iter().for_each(|x| expr_tree(x, out));
        }
        _ => {}
    }
}

/// Every local a block declares: (name, statement span, its type when known).
/// Called with (name, statement span, type when known).
type LetVisit<'a> = dyn FnMut(&str, (u32, u32), Option<&Ty>) + 'a;

fn for_lets(b: &Block, f: &mut LetVisit) {
    for s in b {
        let sp = (s.span.start, s.span.end);
        match &s.kind {
            StmtKind::Let { name, ty, .. } => f(name, sp, ty.as_ref()),
            StmtKind::If { then, els, .. } => {
                for_lets(then, f);
                if let Some(e) = els {
                    for_lets(e, f);
                }
            }
            StmtKind::Switch { cases, default, .. } => {
                for c in cases {
                    for_lets(&c.body, f);
                }
                if let Some(d) = default {
                    for_lets(d, f);
                }
            }
            StmtKind::ForOf { pat, body, .. } => {
                match pat {
                    ForPat::One(x) => f(x, sp, None),
                    ForPat::Pair(k, v) => {
                        f(k, sp, None);
                        f(v, sp, None);
                    }
                }
                for_lets(body, f);
            }
            StmtKind::ForRange { var, body, .. } => {
                f(var, sp, Some(&Ty::Int));
                for_lets(body, f);
            }
            StmtKind::While { body, .. } => for_lets(body, f),
            StmtKind::Try { body, catch, finally } => {
                for_lets(body, f);
                if let Some(c) = catch {
                    f(&c.name, sp, None);
                    for_lets(&c.body, f);
                }
                if let Some(x) = finally {
                    for_lets(x, f);
                }
            }
            _ => {}
        }
    }
}
