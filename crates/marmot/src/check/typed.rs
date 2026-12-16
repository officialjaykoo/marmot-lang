//! TS typed arrays (`Int32Array`, `Float64Array` …) and the `simd` functions over them.
//!
//! A typed array is a value like an array (copied when one side changes it, `E217` as for
//! arrays), with a fixed length and elements of one kind. Reading an element of an integer kind
//! gives an `int` (every element is an exact integer), of `Float32Array`/`Float64Array` a
//! `number`. `t[i]` is `T | undefined` unless the position is proven, as for arrays. Writes
//! convert as TS does (ToInt32, ToUint8Clamp, Math.fround …) and a write outside the array does
//! nothing, as in TS. Views sharing memory (`subarray`, `buffer`, `new K(buffer, …)`) are
//! refused: two names would see one change.
//!
//! Lowered calls (`#ta.*`, typed here; the kind travels as the result type or the receiver's):
//! `#ta.new` / `#ta.from` (`new K(x)`, `K.from(x)`), `#ta.assign` (`t[i] = x`), `#ta.fill`,
//! `#ta.set`, `#ta.sort`, `#ta.reverse` (changes of a local, as statements), `#ta.toArray`
//! (`[...t]`).

use super::*;

fn number(t: &Ty) -> bool {
    matches!(t, Ty::Int | Ty::Float)
}

impl Checker {
    fn typed_of(&self, t: &Ty) -> Option<TaKind> {
        match self.resolve(t) {
            Ty::Typed(k) => Some(k),
            _ => None,
        }
    }

    /// A number argument (`int` or `number`; an `int` stays one, which stores without a
    /// conversion).
    fn number_arg(&mut self, x: &mut Expr, what: &str) -> Ty {
        let t = self.infer(x, None);
        let r = self.resolve(&t);
        if !number(&r) && r != Ty::Unknown {
            self.err(
                Diagnostic::new("MARMOT-E201", x.span, format!("type mismatch: expected number, got {}", t.show()))
                    .hint(format!("{what} takes a number.")),
            );
        }
        r
    }

    fn int_arg(&mut self, x: &mut Expr) {
        self.expect(x, &Ty::Int);
    }

    /// `#ta.*` calls (see the module comment).
    pub(crate) fn typed_std(&mut self, e: &mut Expr) -> Ty {
        let span = e.span;
        let ExprKind::StdCall { name, args, targs } = &mut e.kind else { return Ty::Unknown };
        let op = name.trim_start_matches("#ta.").to_string();
        match op.as_str() {
            "new" | "from" => {
                let Some(Ty::Typed(k)) = targs.first().cloned() else { return Ty::Unknown };
                let kname = k.name();
                if args.len() > 1 || (op == "from" && args.len() != 1) {
                    for a in args.iter_mut() {
                        self.infer(a, None);
                    }
                    self.err(
                        Diagnostic::new(
                            "MARMOT-E103",
                            span,
                            format!("`{kname}` is made from a length, an array or a typed array"),
                        )
                        .ts(format!(
                            "new {kname}(buffer, offset, length) is a view of shared memory; K.from(xs, f) maps."
                        ))
                        .hint("A view would let two names see one change. Copy the part you need with slice.")
                        .fix(format!("new {kname}(xs)")),
                    );
                    return Ty::Typed(k);
                }
                let Some(a) = args.first_mut() else {
                    // `new K()`: empty
                    args.push(Expr { kind: ExprKind::Int(0), span, ty: Ty::Int });
                    *name = "#ta.zeros".into();
                    return Ty::Typed(k);
                };
                let t = self.infer(a, None);
                let lowered = match self.resolve(&t) {
                    Ty::Int if op == "new" => "#ta.zeros",
                    Ty::Float if op == "new" => "#ta.zerosF",
                    Ty::Array(el) if number(&self.resolve(&el)) => "#ta.fromArr",
                    Ty::Typed(_) => "#ta.fromTa",
                    Ty::Unknown => "#ta.zeros",
                    other => {
                        self.err(
                            Diagnostic::new(
                                "MARMOT-E201",
                                a.span,
                                format!(
                                    "type mismatch: {kname} is made from a length, a number[] or a typed array, got {}",
                                    other.show()
                                ),
                            )
                            .hint("Convert the values to numbers first.")
                            .fix(format!("new {kname}(xs.map((x) => Number(x)))")),
                        );
                        "#ta.zeros"
                    }
                };
                *name = lowered.into();
                Ty::Typed(k)
            }
            "assign" => {
                let [t, i, x] = &mut args[..] else { return Ty::Unknown };
                let tt = self.infer(t, None);
                self.expect_integer(i, "#num.index");
                self.number_arg(x, "A typed array element");
                tt
            }
            "fill" => {
                let tt = self.infer(&mut args[0], None);
                if args.len() < 2 || args.len() > 4 {
                    self.err(Diagnostic::new("MARMOT-E205", span, "fill takes a value and an optional start and end"));
                    return tt;
                }
                self.number_arg(&mut args[1], "fill");
                for a in args[2..].iter_mut() {
                    self.int_arg(a);
                }
                tt
            }
            "set" => {
                let tt = self.infer(&mut args[0], None);
                if args.len() < 2 || args.len() > 3 {
                    self.err(Diagnostic::new("MARMOT-E205", span, "set takes an array and an optional offset"));
                    return tt;
                }
                let st = self.infer(&mut args[1], None);
                match self.resolve(&st) {
                    Ty::Typed(_) | Ty::Unknown => {}
                    Ty::Array(el) if number(&self.resolve(&el)) => {}
                    other => self.err(Diagnostic::new(
                        "MARMOT-E201",
                        args[1].span,
                        format!("type mismatch: expected number[] or a typed array, got {}", other.show()),
                    )),
                }
                if let Some(o) = args.get_mut(2) {
                    self.int_arg(o);
                }
                tt
            }
            "sort" | "reverse" => {
                let tt = self.infer(&mut args[0], None);
                if args.len() > 1 {
                    for a in args[1..].iter_mut() {
                        self.infer(a, None);
                    }
                    let k = self.typed_of(&tt).unwrap_or(TaKind::Float64);
                    self.err(
                        Diagnostic::new("MARMOT-E205", span, "a typed array sorts in number order only")
                            .ts("sort(compare) on a typed array takes a compare function.")
                            .hint("Sort a copy as an array, then make the typed array from it.")
                            .fix(format!("t = {}.from([...t].toSorted((a, b) => b - a));", k.name())),
                    );
                }
                tt
            }
            "toArray" => {
                let tt = self.infer(&mut args[0], None);
                match self.typed_of(&tt) {
                    Some(k) => Ty::arr(k.elem()),
                    None => Ty::Unknown,
                }
            }
            _ => {
                self.err(Diagnostic::new("MARMOT-E205", span, format!("unknown standard function `{name}`")));
                Ty::Unknown
            }
        }
    }

    /// `simd.add(a, b)` …: element-wise work on typed arrays of one kind (marmot extras).
    pub(crate) fn simd_call(&mut self, e: &mut Expr) -> Ty {
        let span = e.span;
        let ExprKind::StdCall { name, args, .. } = &mut e.kind else { return Ty::Unknown };
        let f = name.trim_start_matches("simd.").to_string();
        let (arity, ret_number) = match f.as_str() {
            "add" | "sub" | "mul" | "div" | "minimum" | "maximum" => (2, false),
            "dot" => (2, true),
            "scale" => (2, false),
            "sum" | "sumFast" | "amin" | "amax" => (1, true),
            "matmul" | "matmulFast" => (5, false),
            _ => {
                for a in args.iter_mut() {
                    self.infer(a, None);
                }
                self.err(
                    Diagnostic::new("MARMOT-E205", span, format!("unknown standard function `simd.{f}`"))
                        .hint("simd has add, sub, mul, div, minimum, maximum, scale, dot, sum, sumFast, amin, amax, matmul and matmulFast (docs/builtins/simd.md).")
                        .fix("simd.add(a, b)"),
                );
                return Ty::Unknown;
            }
        };
        if args.len() != arity {
            for a in args.iter_mut() {
                self.infer(a, None);
            }
            self.err(Diagnostic::new("MARMOT-E205", span, format!("simd.{f} takes {arity} arguments")));
            return Ty::Unknown;
        }
        let at = self.infer(&mut args[0], None);
        let Some(k) = self.typed_of(&at) else {
            if self.resolve(&at) != Ty::Unknown {
                self.err(
                    Diagnostic::new(
                        "MARMOT-E201",
                        args[0].span,
                        format!("type mismatch: simd.{f} works on a typed array, got {}", at.show()),
                    )
                    .hint("Make one from the array first.")
                    .fix("simd.sum(Float64Array.from(xs))"),
                );
            }
            return Ty::Unknown;
        };
        if f == "matmul" || f == "matmulFast" {
            if !matches!(k, TaKind::Float32 | TaKind::Float64) {
                self.err(
                    Diagnostic::new(
                        "MARMOT-E201",
                        args[0].span,
                        format!("type mismatch: simd.{f} works on Float32Array or Float64Array, got {}", k.name()),
                    )
                    .hint("A matrix of integers needs Float64Array.from(xs) first; the sums of products are doubles.")
                    .fix("simd.matmul(Float64Array.from(a), Float64Array.from(b), m, k, n)"),
                );
            }
            let bt = self.infer(&mut args[1], None);
            if self.typed_of(&bt) != Some(k) && self.resolve(&bt) != Ty::Unknown {
                self.err(Diagnostic::new(
                    "MARMOT-E201",
                    args[1].span,
                    format!("type mismatch: expected {}, got {}", k.name(), bt.show()),
                ));
            }
            for dim in &mut args[2..] {
                self.expect(dim, &Ty::Int);
            }
        } else if f == "scale" {
            self.expect(&mut args[1], &Ty::Float);
        } else if arity == 2 {
            let bt = self.infer(&mut args[1], None);
            if self.typed_of(&bt) != Some(k) && self.resolve(&bt) != Ty::Unknown {
                self.err(Diagnostic::new(
                    "MARMOT-E201",
                    args[1].span,
                    format!("type mismatch: expected {}, got {}", k.name(), bt.show()),
                ));
            }
        }
        if ret_number {
            Ty::Float
        } else {
            Ty::Typed(k)
        }
    }

    /// `K.from(x)` (`x.from` on a typed array constructor name that is not a local) → `#ta.from`.
    pub(crate) fn typed_static(&mut self, e: &mut Expr) -> bool {
        let ExprKind::Method { recv, name, args, .. } = &mut e.kind else { return false };
        let ExprKind::Var(c) = &recv.kind else { return false };
        let Some(k) = TaKind::from_name(c) else { return false };
        if self.lookup(c).is_some() {
            return false;
        }
        if name != "from" {
            self.err(
                Diagnostic::new("MARMOT-E205", e.span, format!("`{c}.{name}` is not supported"))
                    .hint(format!("Make a {c} with new {c}(n), new {c}(xs) or {c}.from(xs)."))
                    .fix(format!("{c}.from(xs)")),
            );
        }
        let args = std::mem::take(args);
        e.kind = ExprKind::StdCall { name: "#ta.from".into(), args, targs: vec![Ty::Typed(k)] };
        true
    }
}
