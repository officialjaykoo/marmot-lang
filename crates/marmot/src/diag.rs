//! Diagnostics: error codes, source positions, "TS habit / here / fix" text, text and JSON output.

use crate::json::{Json, JsonObj};

/// Every error code the compiler can emit, with a one-line title.
/// `docs/errors/README.md` must list exactly these codes (checked by a test).
pub const CODES: &[(&str, &str)] = &[
    // E1xx: TS subset
    ("MARMOT-E100", "no any, unknown, never or object type"),
    ("MARMOT-E101", "null and undefined: one per type, never a type alone"),
    ("MARMOT-E102", "no throw or try"),
    ("MARMOT-E103", "this and new only with classes"),
    ("MARMOT-E104", "no == or !="),
    ("MARMOT-E106", "value cannot be changed here"),
    ("MARMOT-E107", "no string indexing s[i]"),
    ("MARMOT-E108", "no TS global functions"),
    ("MARMOT-E109", "no async, await, Promise, generators or event-loop callbacks"),
    ("MARMOT-E110", "unsupported type syntax or type assertion"),
    ("MARMOT-E111", "restricted import or export form"),
    ("MARMOT-E112", "no var"),
    ("MARMOT-E113", "restricted function values (no closures or function expressions)"),
    ("MARMOT-E114", "unsupported syntax"),
    ("MARMOT-E115", "restricted regular expressions"),
    ("MARMOT-E116", "no type parameter constraints or defaults"),
    ("MARMOT-E117", "circular import"),
    ("MARMOT-E118", "imported file or name not found"),
    ("MARMOT-E119", "class restrictions (no inheritance, static or accessors; fields set once in the constructor)"),
    ("MARMOT-E199", "TS syntax error"),
    // E2xx: names and types
    ("MARMOT-E200", "unknown name"),
    ("MARMOT-E201", "type mismatch"),
    ("MARMOT-E203", "operator on decimal"),
    ("MARMOT-E204", "implicit conversion"),
    ("MARMOT-E205", "unknown field, method or standard function"),
    ("MARMOT-E206", "Option or Result used without checking kind"),
    ("MARMOT-E207", "Result discarded"),
    ("MARMOT-E208", "switch case problem"),
    ("MARMOT-E209", "=== on records, arrays or maps"),
    ("MARMOT-E210", "name cannot be reassigned"),
    ("MARMOT-E211", "type cannot be inferred"),
    ("MARMOT-E212", "wrong number of arguments"),
    ("MARMOT-E213", "invalid literal"),
    ("MARMOT-E214", "duplicate name"),
    ("MARMOT-E215", "entry function shape"),
    ("MARMOT-E217", "changed value is also held elsewhere (TS would change both)"),
    ("MARMOT-E218", "variable changed after a function value captured it (TS would see the change)"),
    ("MARMOT-E220", "tensor shape does not fit"),
    // E3xx: effects
    ("MARMOT-E300", "no global I/O"),
    ("MARMOT-E301", "capability value escapes"),
    ("MARMOT-E302", "capability type in the wrong place"),
    ("MARMOT-E303", "C function declaration (declare function) shape"),
    ("MARMOT-E304", "effect not allowed by the package's permissions in marmot.json"),
    (
        "MARMOT-E305",
        "uses a name that comes from an official package the program does not use (sqlite, http-server, tensor)",
    ),
    // E4xx: termination
    ("MARMOT-E400", "loop not shown to end (warning)"),
    ("MARMOT-E401", "a worker started inside a call cycle"),
    ("MARMOT-E402", "restricted for loop form"),
    ("MARMOT-E403", "loop variable or range changed"),
    ("MARMOT-E404", "not all paths return"),
    ("MARMOT-E405", "recursion not shown to end (warning; an error when no path ends)"),
    ("MARMOT-E406", "recursive type holding a function"),
];

/// The one page that explains an error code: `docs/errors/E209.md`, printed by `marmot explain E209`.
pub fn error_doc(code: &str) -> String {
    format!("docs/errors/{}.md", code.trim_start_matches("MARMOT-"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Default, Hash)]
pub struct Span {
    pub start: u32,
    pub end: u32,
}

impl Span {
    pub fn new(start: u32, end: u32) -> Self {
        Span { start, end }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub code: &'static str,
    pub span: Span,
    pub message: String,
    /// What a TS author would expect ("in TS").
    pub ts_habit: Option<String>,
    /// How it works here ("in marmot").
    pub hint: Option<String>,
    /// Fixed code ("fix").
    pub fix: Option<String>,
    /// The exact replacement `marmot fix` applies (shown instead of `fix`).
    pub edit: Option<Edit>,
    /// A warning: a rule the author would have to prove (termination) that the checker could
    /// not show. It does not stop `check` or `build`; `--strict` makes it an error.
    pub warning: bool,
}

/// A piece of replacement text: literal text, or the source text of a span (so an edit can
/// reuse the author's own expressions, e.g. `toFloat(a) / toFloat(b)`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    Text(String),
    Src(Span),
    /// The source of the span after the first `marker` in it (an arrow function's body).
    After(Span, &'static str),
}

/// Replace `span` with the parts. Edits are machine-applicable: applying one never changes
/// what the program means in TS (it makes the TS meaning explicit, or the program valid).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub span: Span,
    pub parts: Vec<Part>,
    /// Errors inside `span` that the edit itself resolves. Any other error there without an
    /// edit of its own withdraws this edit (the checker may not have seen that code as written).
    pub resolves: &'static [&'static str],
    /// Set when the edited program does something different in TS than the original would
    /// (it picks marmot's meaning, e.g. a copy where TS shared the value): `marmot fix` says so.
    pub changes_ts: Option<&'static str>,
    /// The edit is to another file (`marmot.json` for a missing permission, E304): `span` is in
    /// that file's text `old`, and the parts are literal text.
    pub other_file: Option<Box<OtherFile>>,
}

/// A file other than the diagnostic's own, and its text when it was checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OtherFile {
    pub path: String,
    pub old: String,
}

impl Edit {
    pub fn new(span: Span) -> Self {
        Edit { span, parts: Vec::new(), resolves: &[], changes_ts: None, other_file: None }
    }
    /// Literal text.
    pub fn t(mut self, s: impl Into<String>) -> Self {
        self.parts.push(Part::Text(s.into()));
        self
    }
    /// The source text of `span`.
    pub fn s(mut self, span: Span) -> Self {
        self.parts.push(Part::Src(span));
        self
    }
    /// The source of `span` after the first `marker`.
    pub fn after(mut self, span: Span, marker: &'static str) -> Self {
        self.parts.push(Part::After(span, marker));
        self
    }
    pub fn changing_ts(mut self, why: &'static str) -> Self {
        self.changes_ts = Some(why);
        self
    }
    pub fn resolving(mut self, codes: &'static [&'static str]) -> Self {
        self.resolves = codes;
        self
    }
    /// The replacement text, given the file's source.
    pub fn text(&self, src: &str) -> String {
        self.parts
            .iter()
            .map(|p| match p {
                Part::Text(t) => t.as_str(),
                Part::Src(sp) => src.get(sp.start as usize..sp.end as usize).unwrap_or(""),
                Part::After(sp, marker) => {
                    let t = src.get(sp.start as usize..sp.end as usize).unwrap_or("");
                    t.find(marker).map(|i| t[i + marker.len()..].trim_start()).unwrap_or("")
                }
            })
            .collect()
    }
}

/// "file:line: why" for each edit that changes what the program does in TS.
pub fn ts_changes(file: &str, src: &str, diags: &[Diagnostic]) -> Vec<String> {
    let idx = LineIndex::new(src);
    diags
        .iter()
        .filter_map(|d| d.edit.as_ref())
        .filter_map(|e| e.changes_ts.map(|why| format!("{file}:{}: {why}", idx.pos(e.span.start).0)))
        .collect()
}

/// The edits of `diags` to other files: (path, the file's text when checked, its new text), each
/// once. `marmot fix` writes one only if the file still has that text.
pub fn other_file_edits(diags: &[Diagnostic]) -> Vec<(String, String, String)> {
    let mut out: Vec<(String, String, String)> = Vec::new();
    for e in diags.iter().filter_map(|d| d.edit.as_ref()) {
        if let Some(f) = &e.other_file {
            let new = e.text(&f.old);
            if !out.iter().any(|(p, _, _)| *p == f.path) {
                out.push((f.path.clone(), f.old.clone(), new));
            }
        }
    }
    out
}

/// Applies the edits of `diags` to `src`, earliest first; an edit that overlaps one already
/// taken waits for the next round (`marmot fix` checks again). Returns the new text and how many
/// edits were applied. Deterministic: the order is the edits' spans, then their text.
pub fn apply_edits(src: &str, diags: &[Diagnostic]) -> (String, usize) {
    let mut edits: Vec<(Span, String)> = diags
        .iter()
        .filter_map(|d| d.edit.as_ref())
        .filter(|e| e.other_file.is_none())
        .map(|e| (e.span, e.text(src)))
        .collect();
    edits.sort();
    edits.dedup();
    let mut out = String::with_capacity(src.len());
    let mut at = 0usize;
    let mut n = 0;
    for (span, text) in edits {
        let (start, end) = (span.start as usize, span.end as usize);
        if start < at || end > src.len() || !src.is_char_boundary(start) || !src.is_char_boundary(end) {
            continue;
        }
        out.push_str(&src[at..start]);
        out.push_str(&text);
        at = end;
        n += 1;
    }
    out.push_str(&src[at..]);
    (out, n)
}

impl Diagnostic {
    pub fn new(code: &'static str, span: Span, message: impl Into<String>) -> Self {
        debug_assert!(CODES.iter().any(|(c, _)| *c == code), "unknown code {code}");
        Diagnostic {
            code,
            span,
            message: message.into(),
            ts_habit: None,
            hint: None,
            fix: None,
            edit: None,
            warning: false,
        }
    }
    /// Makes this a warning (see [`Diagnostic::warning`]).
    pub fn warn(mut self) -> Self {
        self.warning = true;
        self
    }
    pub fn severity(&self) -> &'static str {
        if self.warning {
            "WARNING"
        } else {
            "ERROR"
        }
    }
    pub fn ts(mut self, s: impl Into<String>) -> Self {
        self.ts_habit = Some(s.into());
        self
    }
    pub fn hint(mut self, s: impl Into<String>) -> Self {
        self.hint = Some(s.into());
        self
    }
    pub fn fix(mut self, s: impl Into<String>) -> Self {
        self.fix = Some(s.into());
        self
    }
    pub fn edit(mut self, e: Edit) -> Self {
        self.edit = Some(e);
        self
    }
}

/// Maps byte offsets to 1-based line and column (column counted in Unicode code points).
pub struct LineIndex<'s> {
    src: &'s str,
    starts: Vec<usize>,
}

impl<'s> LineIndex<'s> {
    pub fn new(src: &'s str) -> Self {
        let mut starts = vec![0];
        for (i, b) in src.bytes().enumerate() {
            if b == b'\n' {
                starts.push(i + 1);
            }
        }
        LineIndex { src, starts }
    }
    pub fn pos(&self, offset: u32) -> (usize, usize) {
        let off = (offset as usize).min(self.src.len());
        let line = match self.starts.binary_search(&off) {
            Ok(i) => i,
            Err(i) => i - 1,
        };
        let start = self.starts[line];
        let col = self.src.get(start..off).map(|s| s.chars().count()).unwrap_or(0) + 1;
        (line + 1, col)
    }
    pub fn line_text(&self, line: usize) -> &'s str {
        let start = self.starts[line - 1];
        let end = self.starts.get(line).map(|e| e - 1).unwrap_or(self.src.len());
        self.src[start..end.max(start)].trim_end_matches('\r')
    }
}

pub fn sort(diags: &mut [Diagnostic]) {
    diags.sort_by(|a, b| (a.span.start, a.code, &a.message).cmp(&(b.span.start, b.code, &b.message)));
}

pub fn render_text(file: &str, src: &str, diags: &[Diagnostic]) -> String {
    let idx = LineIndex::new(src);
    let mut out = String::new();
    for d in diags {
        let (line, col) = idx.pos(d.span.start);
        let text = idx.line_text(line);
        let width = line.to_string().len();
        let pad = " ".repeat(width);
        let kind = if d.warning { "warning" } else { "error" };
        out.push_str(&format!("{kind}[{}]: {}\n", d.code, d.message));
        out.push_str(&format!("{pad}--> {file}:{line}:{col}\n"));
        out.push_str(&format!("{pad} |\n"));
        out.push_str(&format!("{line} | {text}\n"));
        let line_chars = text.chars().count();
        let (end_line, end_col) = idx.pos(d.span.end.max(d.span.start + 1));
        let caret_len = if end_line == line {
            end_col.saturating_sub(col).max(1)
        } else {
            (line_chars + 1).saturating_sub(col).max(1)
        };
        out.push_str(&format!("{pad} | {}{}\n", " ".repeat(col - 1), "^".repeat(caret_len)));
        if let Some(t) = &d.ts_habit {
            out.push_str(&format!("{pad} = in TS: {t}\n"));
        }
        if let Some(h) = &d.hint {
            out.push_str(&format!("{pad} = in marmot: {h}\n"));
        }
        if let (Some(e), Some(f)) = (&d.edit, &d.edit.as_ref().and_then(|e| e.other_file.as_ref())) {
            let summary = d.fix.as_deref().unwrap_or("rewrite it");
            // the summary names the file (`add "read": ["data"] to "permissions" in marmot.json`)
            let _ = (e, f);
            out.push_str(&format!("{pad} = fix (marmot fix): {summary}\n"));
        } else if let Some(e) = &d.edit {
            let old = src.get(e.span.start as usize..e.span.end as usize).unwrap_or("");
            let new = e.text(src);
            if old.contains('\n') || new.contains('\n') {
                out.push_str(&format!("{pad} = fix (marmot fix): replace the marked code with\n"));
                for l in new.lines() {
                    out.push_str(&format!("{pad} |   {}\n", l.trim_end_matches('\r')));
                }
            } else {
                out.push_str(&format!("{pad} = fix (marmot fix): replace `{old}` with `{new}`\n"));
            }
            if let Some(why) = e.changes_ts {
                out.push_str(&format!("{pad} = warning: this fix changes what the program does in TS: {why}\n"));
            }
        } else if let Some(f) = &d.fix {
            out.push_str(&format!("{pad} = fix: {f}\n"));
        }
        out.push_str(&format!(
            "{pad} = explain: marmot explain {}  ({})\n",
            d.code.trim_start_matches("MARMOT-"),
            error_doc(d.code)
        ));
        out.push('\n');
    }
    out
}

pub fn to_json(file: &str, src: &str, diags: &[Diagnostic]) -> Json {
    let idx = LineIndex::new(src);
    let items = diags
        .iter()
        .map(|d| {
            let (line, column) = idx.pos(d.span.start);
            let (end_line, end_column) = idx.pos(d.span.end.max(d.span.start));
            let mut o = JsonObj::new();
            o.str("code", d.code);
            o.str("severity", d.severity());
            o.str("file", file);
            o.int("line", line as i64);
            o.int("column", column as i64);
            o.int("end_line", end_line as i64);
            o.int("end_column", end_column as i64);
            o.str("message", &d.message);
            o.opt_str("ts_habit", d.ts_habit.as_deref());
            o.opt_str("hint", d.hint.as_deref());
            o.opt_str("fix", d.fix.as_deref());
            o.str("docs", &error_doc(d.code));
            if let Some(e) = &d.edit {
                let other = e.other_file.as_ref().map(|f| LineIndex::new(&f.old));
                let at = other.as_ref().unwrap_or(&idx);
                let (line, column) = at.pos(e.span.start);
                let (end_line, end_column) = at.pos(e.span.end);
                let mut eo = JsonObj::new();
                if let Some(f) = &e.other_file {
                    eo.str("file", &f.path);
                }
                eo.int("line", line as i64);
                eo.int("column", column as i64);
                eo.int("end_line", end_line as i64);
                eo.int("end_column", end_column as i64);
                eo.str("text", &e.text(src));
                // As rustfix: "machine-applicable" keeps what the program does in TS;
                // "changes-ts-behavior" is still applied by `marmot fix`, which says why.
                eo.str(
                    "applicability",
                    if e.changes_ts.is_some() { "changes-ts-behavior" } else { "machine-applicable" },
                );
                eo.opt_str("note", e.changes_ts);
                o.put("edit", eo.build());
            }
            o.build()
        })
        .collect();
    let mut o = JsonObj::new();
    o.bool("ok", diags.iter().all(|d| d.warning));
    o.put("diagnostics", Json::Arr(items));
    o.build()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_and_column_count_code_points() {
        let idx = LineIndex::new("ab\n한글x\n");
        assert_eq!(idx.pos(0), (1, 1));
        assert_eq!(idx.pos(3), (2, 1));
        assert_eq!(idx.pos(9), (2, 3));
        assert_eq!(idx.line_text(2), "한글x");
    }

    #[test]
    fn codes_are_unique_and_sorted() {
        let mut seen: Vec<&str> = CODES.iter().map(|(c, _)| *c).collect();
        let sorted = {
            let mut s = seen.clone();
            s.sort();
            s
        };
        assert_eq!(seen, sorted);
        seen.dedup();
        assert_eq!(seen.len(), CODES.len());
    }
}
