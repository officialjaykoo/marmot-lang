//! `BitSet` (a marmot extra): a fixed number of bits packed in 64-bit words.
//!
//! A bit set is a value like an array (copied when one side changes it, `E217` as for arrays).
//! `new BitSet(n, initial)` makes `n` bits all `initial` (`false` when left out), `bs.get(i)` reads
//! bit `i` (a position outside `0..bs.length` stops the program, as a typed array's bad length
//! does), `bs.set(i, b)` writes it (a statement on a local variable, like `xs.push(x)`),
//! `bs.countOnes()` counts the bits that are 1 and `bs.length` is the number of bits. Names come
//! from Rust's bit set crates (`docs/rules/09-naming.md`). There is no TS equivalent, so it
//! is not a TS name with another meaning.
//!
//! Lowered calls: `#bits.new` (`new BitSet(n, initial)`) and `#bits.set` (`bs.set(i, b)` as a
//! statement, rebinding `bs`).

use super::*;

impl Checker {
    pub(crate) fn bit_std(&mut self, e: &mut Expr) -> Ty {
        let span = e.span;
        let ExprKind::StdCall { name, args, .. } = &mut e.kind else { return Ty::Unknown };
        match name.trim_start_matches("#bits.") {
            "new" => {
                if args.is_empty() || args.len() > 2 {
                    for a in args.iter_mut() {
                        self.infer(a, None);
                    }
                    self.err(
                        Diagnostic::new(
                            "MARMOT-E205",
                            span,
                            "`BitSet` is made from a length and an optional initial bit",
                        )
                        .hint("new BitSet(n) holds n bits that are false; new BitSet(n, true) starts with all true.")
                        .fix("new BitSet(n, false)"),
                    );
                    return Ty::BitSet;
                }
                if args.len() == 1 {
                    args.push(Expr { kind: ExprKind::Bool(false), span, ty: Ty::Bool });
                }
                self.expect(&mut args[0], &Ty::Int);
                self.expect(&mut args[1], &Ty::Bool);
                Ty::BitSet
            }
            "set" => {
                let [b, i, v] = &mut args[..] else {
                    self.err(
                        Diagnostic::new("MARMOT-E205", span, "set takes a position and a boolean")
                            .fix("bs.set(i, true)"),
                    );
                    return Ty::Unknown;
                };
                let bt = self.infer(b, None);
                self.expect(i, &Ty::Int);
                self.expect(v, &Ty::Bool);
                bt
            }
            other => {
                self.err(Diagnostic::new("MARMOT-E205", span, format!("unknown standard function `#bits.{other}`")));
                Ty::Unknown
            }
        }
    }
}
