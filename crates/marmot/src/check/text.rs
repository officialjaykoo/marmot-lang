//! `TextEncoder` and `TextDecoder` (TS built-ins, UTF-8 only).
//!
//! `new TextEncoder().encode(s)` gives the UTF-8 bytes as a `Uint8Array`;
//! `new TextDecoder(label?, options?).decode(bytes?)` reads UTF-8 as the WHATWG decoder does:
//! a leading byte order mark is dropped (unless `{ ignoreBOM: true }`), every maximal invalid
//! sequence becomes one U+FFFD. What would run differently is refused with a fix: other
//! encodings, `{ fatal: true }` (it throws a `TypeError` in TS), `encodeInto`, `{ stream: true }`.
//!
//! Lowered calls: `#text.encoder` and `#text.decoder` (whose only argument becomes the flags:
//! 0, or 1 for `ignoreBOM`).

use super::*;

/// Labels the encoding standard gives UTF-8 (after trimming and lowercasing).
const UTF8_LABELS: &[&str] =
    &["unicode-1-1-utf-8", "unicode11utf8", "unicode20utf8", "utf-8", "utf8", "x-unicode20utf8"];

impl Checker {
    pub(crate) fn text_std(&mut self, e: &mut Expr) -> Ty {
        let span = e.span;
        let ExprKind::StdCall { name, args, .. } = &mut e.kind else { return Ty::Unknown };
        let decoder = name == "#text.decoder";
        if !decoder {
            for a in args.iter_mut() {
                self.infer(a, None);
            }
            if !args.is_empty() {
                self.err(
                    Diagnostic::new("MARMOT-E205", span, "`new TextEncoder()` takes no arguments")
                        .ts("TextEncoder always encodes UTF-8.")
                        .fix("new TextEncoder()"),
                );
            }
            return Ty::TextEncoder;
        }
        let unsupported = |me: &mut Self, why: &str, fix: &str| {
            me.err(Diagnostic::new("MARMOT-E205", span, why.to_string()).fix(fix));
        };
        let mut ignore_bom = false;
        if let Some(label) = args.first() {
            match &label.kind {
                ExprKind::Str(l) if UTF8_LABELS.contains(&l.trim().to_ascii_lowercase().as_str()) => {}
                ExprKind::Str(l) => unsupported(
                    self,
                    &format!("TextDecoder reads only UTF-8, not \"{l}\""),
                    "new TextDecoder(\"utf-8\")",
                ),
                _ => unsupported(self, "the label of a TextDecoder is a string literal", "new TextDecoder(\"utf-8\")"),
            }
        }
        if args.len() > 2 {
            unsupported(
                self,
                "TextDecoder takes a label and an options object",
                "new TextDecoder(\"utf-8\", { ignoreBOM: true })",
            );
        }
        if let Some(opts) = args.get(1) {
            match &opts.kind {
                ExprKind::Record(fields) => {
                    for f in fields {
                        let RecField::Field(fname, value) = f else {
                            unsupported(
                                self,
                                "the options of a TextDecoder cannot use a spread",
                                "new TextDecoder(\"utf-8\")",
                            );
                            continue;
                        };
                        match (fname.as_str(), &value.kind) {
                            ("ignoreBOM", ExprKind::Bool(b)) => ignore_bom = *b,
                            ("fatal", ExprKind::Bool(false)) => {}
                            ("fatal", _) => unsupported(
                                self,
                                "`fatal: true` makes TextDecoder throw a TypeError; marmot does not",
                                "new TextDecoder(\"utf-8\")",
                            ),
                            _ => unsupported(
                                self,
                                "TextDecoder options are `ignoreBOM` and `fatal: false`, written as literals",
                                "new TextDecoder(\"utf-8\", { ignoreBOM: true })",
                            ),
                        }
                    }
                }
                _ => unsupported(
                    self,
                    "the options of a TextDecoder are an object literal",
                    "new TextDecoder(\"utf-8\", { ignoreBOM: true })",
                ),
            }
        }
        *args = vec![Expr { kind: ExprKind::Int(i64::from(ignore_bom)), span, ty: Ty::Int }];
        Ty::TextDecoder
    }
}
