//! Diagnostics: error codes, source positions, "TS habit / here / fix" text, text and JSON output.

use crate::json::{Json, JsonObj};

/// Every error code the compiler can emit, with a one-line title.
/// `docs/marmot-rules.md` must list exactly these codes (checked by a test).
pub const CODES: &[(&str, &str)] = &[
    // E1xx: TS subset
    ("MARMOT-E100", "any·unknown·never·object 타입 없음"),
    ("MARMOT-E101", "null·undefined·?.·??·선택 속성 없음"),
    ("MARMOT-E102", "throw·try 없음"),
    ("MARMOT-E103", "interface·this·new 없음 (class 밖)"),
    ("MARMOT-E104", "== 와 != 없음"),
    ("MARMOT-E105", "number 타입 없음"),
    ("MARMOT-E106", "값을 고칠 수 없음"),
    ("MARMOT-E107", "문자열 s[i] 없음"),
    ("MARMOT-E108", "TS 전역 함수 없음"),
    ("MARMOT-E109", "async·await·Promise·generator 없음"),
    ("MARMOT-E110", "지원하지 않는 타입 문법"),
    ("MARMOT-E111", "import·export 형태 제한"),
    ("MARMOT-E112", "var 없음"),
    ("MARMOT-E113", "함수 값 제한"),
    ("MARMOT-E114", "지원하지 않는 문법"),
    ("MARMOT-E115", "정규식 제한"),
    ("MARMOT-E116", "타입 매개변수 제약·기본값 없음"),
    ("MARMOT-E117", "순환 import"),
    ("MARMOT-E118", "가져올 파일·이름 없음"),
    ("MARMOT-E119", "class 제한 (상속·static·접근자 없음, 필드는 생성자에서 한 번)"),
    ("MARMOT-E199", "TS 문법 오류"),
    // E2xx: names and types
    ("MARMOT-E200", "없는 이름"),
    ("MARMOT-E201", "타입이 맞지 않음"),
    ("MARMOT-E202", "int·float 섞기, int / int"),
    ("MARMOT-E203", "decimal 연산자"),
    ("MARMOT-E204", "암묵적 형변환"),
    ("MARMOT-E205", "없는 필드·메서드·표준 함수"),
    ("MARMOT-E206", "Option·Result를 열지 않고 사용"),
    ("MARMOT-E207", "Result를 버림"),
    ("MARMOT-E208", "switch 갈래 문제"),
    ("MARMOT-E209", "레코드·배열·사전에 === 사용"),
    ("MARMOT-E210", "다시 묶을 수 없는 이름"),
    ("MARMOT-E211", "타입을 알 수 없음"),
    ("MARMOT-E212", "인자 개수"),
    ("MARMOT-E213", "잘못된 리터럴"),
    ("MARMOT-E214", "같은 이름 두 번"),
    ("MARMOT-E215", "진입 함수 모양"),
    ("MARMOT-E217", "바꾼 값을 다른 곳도 붙잡음 (TS에선 함께 바뀜)"),
    // E3xx: effects
    ("MARMOT-E300", "전역 I/O 없음"),
    ("MARMOT-E301", "능력 값 유출"),
    ("MARMOT-E302", "능력 타입 위치"),
    ("MARMOT-E303", "C 함수 선언(declare function) 모양"),
    // E4xx: termination
    ("MARMOT-E400", "while·do 없음"),
    ("MARMOT-E401", "상호 재귀 없음"),
    ("MARMOT-E402", "for 형태 제한"),
    ("MARMOT-E403", "반복 변수·범위 바꾸기"),
    ("MARMOT-E404", "모든 경로가 return 하지 않음"),
    ("MARMOT-E405", "재귀 호출에서 줄어드는 인자를 보이지 못함"),
];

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
    /// What a TS author would expect ("TS에선").
    pub ts_habit: Option<String>,
    /// How it works here ("여기선").
    pub hint: Option<String>,
    /// Fixed code ("고치기").
    pub fix: Option<String>,
    /// The exact replacement `marmot fix` applies (shown instead of `fix`).
    pub edit: Option<Edit>,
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
}

impl Edit {
    pub fn new(span: Span) -> Self {
        Edit { span, parts: Vec::new(), resolves: &[], changes_ts: None }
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

/// Applies the edits of `diags` to `src`, earliest first; an edit that overlaps one already
/// taken waits for the next round (`marmot fix` checks again). Returns the new text and how many
/// edits were applied. Deterministic: the order is the edits' spans, then their text.
pub fn apply_edits(src: &str, diags: &[Diagnostic]) -> (String, usize) {
    let mut edits: Vec<(Span, String)> =
        diags.iter().filter_map(|d| d.edit.as_ref()).map(|e| (e.span, e.text(src))).collect();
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
        Diagnostic { code, span, message: message.into(), ts_habit: None, hint: None, fix: None, edit: None }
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
        out.push_str(&format!("오류[{}]: {}\n", d.code, d.message));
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
            out.push_str(&format!("{pad} = TS에선: {t}\n"));
        }
        if let Some(h) = &d.hint {
            out.push_str(&format!("{pad} = 여기선: {h}\n"));
        }
        if let Some(e) = &d.edit {
            let old = src.get(e.span.start as usize..e.span.end as usize).unwrap_or("");
            let new = e.text(src);
            if old.contains('\n') || new.contains('\n') {
                out.push_str(&format!("{pad} = 고치기 (marmot fix): 표시한 곳을 이렇게\n"));
                for l in new.lines() {
                    out.push_str(&format!("{pad} |   {}\n", l.trim_end_matches('\r')));
                }
            } else {
                out.push_str(&format!("{pad} = 고치기 (marmot fix): `{old}` → `{new}`\n"));
            }
            if let Some(why) = e.changes_ts {
                out.push_str(&format!("{pad} = 주의: 이 고치기는 TS에서의 동작을 바꿉니다 — {why}\n"));
            }
        } else if let Some(f) = &d.fix {
            out.push_str(&format!("{pad} = 고치기: {f}\n"));
        }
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
            let mut o = JsonObj::new();
            o.str("code", d.code);
            o.str("severity", "ERROR");
            o.str("file", file);
            o.int("line", line as i64);
            o.int("column", column as i64);
            o.str("message", &d.message);
            o.opt_str("ts_habit", d.ts_habit.as_deref());
            o.opt_str("hint", d.hint.as_deref());
            o.opt_str("fix", d.fix.as_deref());
            if let Some(e) = &d.edit {
                let (line, column) = idx.pos(e.span.start);
                let (end_line, end_column) = idx.pos(e.span.end);
                let mut eo = JsonObj::new();
                eo.int("line", line as i64);
                eo.int("column", column as i64);
                eo.int("end_line", end_line as i64);
                eo.int("end_column", end_column as i64);
                eo.str("text", &e.text(src));
                o.put("edit", eo.build());
            }
            o.build()
        })
        .collect();
    let mut o = JsonObj::new();
    o.bool("ok", diags.is_empty());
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
