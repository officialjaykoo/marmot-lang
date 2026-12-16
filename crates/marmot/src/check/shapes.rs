//! Tensor shapes (docs/builtins/tensor.md): the messages for a shape that does not fit, and the
//! run-time check where a tensor of sizes unknown to the checker meets a type with fixed sizes.
//! The matching itself is the ordinary subtype test and generic unification over the tuple of
//! dimensions (`Ty::dim`, `Ty::any_dim`).

use super::*;

impl Checker {
    /// The dimensions of a `Tensor<[…]>` type.
    pub(crate) fn tensor_dims(&self, t: &Ty) -> Option<Vec<Ty>> {
        let named = self.tensor_alias(t);
        let Ty::App(n, args) = named.as_ref().unwrap_or(t) else { return None };
        if n != &format!("{}{QUAL}{}", crate::tensor::STD_ID, crate::tensor::TENSOR) {
            return None;
        }
        Some(args.first()?.tuple_items()?.into_iter().cloned().collect())
    }

    fn shape_text(dims: &[Ty]) -> String {
        format!("Tensor<[{}]>", dims.iter().map(|d| d.show()).collect::<Vec<_>>().join(", "))
    }

    /// `x` where `Tensor<[784, 10]>` is needed and `x` has sizes only known at run time:
    /// the expression wrapped in the run-time check, when that is all that differs.
    pub(crate) fn tensor_check(&mut self, e: &mut Expr, t: &Ty, want: &Ty) -> bool {
        let (Some(td), Some(wd)) = (self.tensor_dims(t), self.tensor_dims(want)) else { return false };
        if td.len() != wd.len() || !wd.iter().all(|w| w.is_dim()) {
            return false;
        }
        let mut checked = false;
        for (g, w) in td.iter().zip(&wd) {
            if g.is_any_dim() && !w.is_any_dim() {
                checked = true;
            } else if !self.sub(g, w) {
                return false;
            }
        }
        if !checked {
            return false;
        }
        let span = e.span;
        let dims: Vec<ArrElem> = wd
            .iter()
            .map(|w| {
                let n = if w.is_any_dim() { -1 } else { w.show().parse::<i64>().unwrap_or(-1) };
                let mut x = Expr::new(ExprKind::Int(n), span);
                x.ty = Ty::Int;
                ArrElem::Item(x)
            })
            .collect();
        let mut arr = Expr::new(ExprKind::Array(dims), span);
        arr.ty = Ty::arr(Ty::Int);
        let targ = want.clone();
        let name = crate::tensor::fn_name("check");
        wrap(e, want.clone(), |x| ExprKind::Call {
            name,
            args: vec![x, arr],
            targs: match want {
                Ty::App(_, a) => a.clone(),
                _ => vec![targ],
            },
        });
        true
    }

    /// E220 for a tensor passed where another shape is needed (no generic function involved).
    pub(crate) fn shape_mismatch(&self, e: &Expr, t: &Ty, want: &Ty) -> Option<Diagnostic> {
        let (td, wd) = (self.tensor_dims(t)?, self.tensor_dims(want)?);
        let why = if td.len() != wd.len() {
            format!("it has {} axes but {} are needed", td.len(), wd.len())
        } else {
            let i = wd.iter().zip(&td).position(|(w, g)| !self.sub(g, w))?;
            let known = if td[i].is_any_dim() {
                " (a size only known at run time cannot be passed where a name or a size is fixed)"
            } else {
                ""
            };
            format!("axis {i} is {} but {} is needed{known}", td[i].show(), wd[i].show())
        };
        let mut d = Diagnostic::new(
            "MARMOT-E220",
            e.span,
            format!("tensor shape mismatch: expected {}, got {}: {why}", Self::shape_text(&wd), Self::shape_text(&td)),
        )
        .hint("Every axis of a Tensor<[...]> must have the size the receiving type says.");
        if td.len() == 2
            && wd.len() == 2
            && self.sub(&td[1], &wd[0])
            && self.sub(&td[0], &wd[1])
            && e.span.start < e.span.end
        {
            d = d.edit(
                Edit::new(e.span)
                    .t("tensor.transpose(")
                    .s(e.span)
                    .t(")")
                    .changing_ts("transposing is a guess: check the matrix should be turned"),
            );
        } else {
            d = d.fix("tensor.zeros(rows, cols) makes a tensor; tensor.matmul, tensor.transpose and tensor.addRow change the shape.");
        }
        Some(d)
    }

    /// E220 for argument `index` (0-based) of a tensor function whose earlier arguments fixed
    /// sizes (`want`: the parameter with those sizes filled in; unbound ones are `Ty::Var`).
    pub(crate) fn shape_arg_mismatch(
        &self,
        e: &Expr,
        fname: &str,
        index: usize,
        want: &Ty,
        got: &Ty,
    ) -> Option<Diagnostic> {
        let (wd, gd) = (self.tensor_dims(want)?, self.tensor_dims(got)?);
        let op = fname.strip_prefix("tensor$").unwrap_or(fname);
        let callee = if op == fname { fname.to_string() } else { format!("tensor.{op}") };
        let (axis, why) = if wd.len() != gd.len() {
            (None, format!("it has {} axes but {} are needed", gd.len(), wd.len()))
        } else {
            let i = wd.iter().zip(&gd).position(|(w, g)| !matches!(w, Ty::Var(_)) && !self.sub(g, w))?;
            (Some(i), format!("axis {i} is {} but {} is needed", gd[i].show(), wd[i].show()))
        };
        let ordinal = ["first", "second", "third", "fourth"].get(index).copied().unwrap_or("this");
        let rule = match (op, axis) {
            ("matmul" | "matmulFast", Some(0)) if index == 1 => {
                " (a·b needs the columns of a to equal the rows of b: an m×k matrix times a k×n matrix)"
            }
            _ => "",
        };
        let mut d = Diagnostic::new(
            "MARMOT-E220",
            e.span,
            format!(
                "tensor shape mismatch in {callee}: the {ordinal} argument is {}: {why}{rule}",
                Self::shape_text(&gd)
            ),
        );
        let reversed: Vec<Ty> = gd.iter().rev().cloned().collect();
        let fits = gd.len() == 2
            && wd.len() == 2
            && reversed.iter().zip(&wd).all(|(g, w)| matches!(w, Ty::Var(_)) || self.sub(g, w));
        if fits && e.span.start < e.span.end {
            d = d.hint(format!("Its transpose, {}, would fit.", Self::shape_text(&reversed))).edit(
                Edit::new(e.span)
                    .t("tensor.transpose(")
                    .s(e.span)
                    .t(")")
                    .changing_ts("transposing is a guess: check the matrix should be turned"),
            );
        } else {
            d = d.hint(
                "The sizes written in the types must agree: the same name or number on every axis that has to match.",
            );
        }
        Some(d)
    }
}
