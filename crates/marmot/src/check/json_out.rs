//! `JSON.stringify(value, null, space)`: the text Node makes, from the order the keys are
//! written in.
//!
//! A marmot record has no key order (the same fields are the same type), but `JSON.stringify`
//! writes keys in the order the object was built. So the call is accepted where that order is
//! known to the checker:
//! - an object literal written in the argument (`JSON.stringify({ id, name })`), also inside
//!   array literals and other object literals; keys that are array indexes come first in
//!   ascending order (`{ b: 1, 2: 1, 1: 1 }` writes `1`, `2`, `b`), as in JS;
//! - an object with at most one key, which has only one order;
//! - everything that has no objects: numbers (`NaN` and `Infinity` are `null`), strings,
//!   booleans, arrays and tuples, `T | null`, `Json` values.
//!
//! A value of an `Option` type is left out of an object and is `null` in an array; as the whole
//! argument it would give `undefined` (not text), so it is refused. Everything else (records
//! from variables, spreads, Maps, functions) is refused with the way out: `json.toString(value)`
//! writes record keys in name order.
//!
//! The checker gives the runtime (`marmot-rt/src/stringify.rs`) a description of the value:
//! see the list there.

use super::*;

const MAX_DEPTH: usize = 24;

/// What the call needs from a value that cannot be written.
type Refusal = (String, String);

fn why(msg: impl Into<String>, fix: impl Into<String>) -> Refusal {
    (msg.into(), fix.into())
}

fn array_index(k: &str) -> Option<u32> {
    let n: u32 = k.parse().ok()?;
    (n.to_string() == k && n != u32::MAX).then_some(n)
}

impl Checker {
    /// `#js.stringify(value, gap)` from the syntax stage becomes `#js.stringify(value, description, gap)`.
    pub(crate) fn js_stringify(&mut self, e: &mut Expr) -> Ty {
        let span = e.span;
        let ExprKind::StdCall { args, .. } = &mut e.kind else { return Ty::Unknown };
        if args.len() != 2 {
            return Ty::Unknown;
        }
        let t = self.infer(&mut args[0], None);
        self.infer(&mut args[1], Some(&Ty::Str));
        if self.resolve(&t) == Ty::Unknown {
            return Ty::Str;
        }
        let top = self.resolve(&t);
        let result = if matches!(top, Ty::Option(_)) {
            Err(why(
                "the value may be undefined, and then `JSON.stringify` gives undefined instead of text",
                "const text = x === undefined ? \"\" : JSON.stringify(x);",
            ))
        } else {
            self.json_desc(Some(&args[0]), &t, false, 0)
        };
        match result {
            Ok(d) => {
                let at = args[1].span;
                args.insert(1, Expr { kind: ExprKind::Str(d), span: at, ty: Ty::Str });
            }
            Err((msg, fix)) => self.err(
                Diagnostic::new("MARMOT-E108", span, format!("JSON.stringify cannot write this exactly as TS does: {msg}"))
                    .ts("JSON.stringify writes object keys in the order the object was built.")
                    .hint("A record type has no key order in marmot, so only objects written out in the call (or with at most one key) have a known order. json.toString(value) writes the JSON text with record keys in name order instead.")
                    .fix(fix),
            ),
        }
        Ty::Str
    }

    /// The description of `t` (the type of `e`, when `e` is written out). `free`: the value
    /// is never written (the other variants of a union around a literal), so any order will do.
    fn json_desc(&self, e: Option<&Expr>, t: &Ty, free: bool, depth: usize) -> Result<String, Refusal> {
        if depth > MAX_DEPTH {
            return Err(why("this type is recursive", "json.toString(value)"));
        }
        if matches!(t, Ty::Named(n) if n == "Json") {
            return Ok("j".into());
        }
        // a `const` that was initialised with a literal and never changes: that literal's order
        if let Some(ExprKind::Var(v)) = e.map(|e| &e.kind) {
            if !self.changed_in_fn.contains(v) {
                if let Some(lit) = self.lookup(v).and_then(|i| i.lit.clone()) {
                    return self.json_desc(Some(&lit), t, free, depth + 1);
                }
            }
        }
        let r = self.resolve(t);
        let strish = |t: &Ty| matches!(t, Ty::Str | Ty::StrLit(_));
        Ok(match &r {
            Ty::Int => "i".into(),
            Ty::Float => "f".into(),
            Ty::Bool => "b".into(),
            Ty::Decimal => "d".into(),
            t if strish(t) => "s".into(),
            Ty::Union(vs) if vs.iter().all(strish) => "s".into(),
            Ty::Array(el) => {
                let items = match e.map(|e| &e.kind) {
                    Some(ExprKind::Array(items)) if items.iter().all(|i| matches!(i, ArrElem::Item(_))) => Some(items),
                    _ => None,
                };
                match items {
                    Some(items) if !items.is_empty() => {
                        let mut first: Option<String> = None;
                        for it in items {
                            let ArrElem::Item(x) = it else { continue };
                            let d = self.json_desc(Some(x), el, free, depth + 1)?;
                            match &first {
                                None => first = Some(d),
                                Some(f) if *f == d => {}
                                Some(_) => {
                                    return Err(why(
                                        "the objects in this array list their keys in different orders",
                                        "write the keys in the same order in every object",
                                    ))
                                }
                            }
                        }
                        format!("a{}", first.unwrap_or_default())
                    }
                    Some(_) => format!("a{}", self.json_desc(None, el, true, depth + 1)?),
                    None => format!("a{}", self.json_desc(None, el, free, depth + 1)?),
                }
            }
            Ty::Option(x) => format!("o{}", self.json_desc(None, x, free, depth + 1)?),
            Ty::Null(x) => format!("n{}", self.json_desc(None, x, free, depth + 1)?),
            Ty::Record(fs) => {
                if let Some(items) = r.tuple_items() {
                    let mut out = format!("t{}:", items.len());
                    for (i, it) in items.iter().enumerate() {
                        let name = i.to_string();
                        out.push_str(&format!("{}:{name}{}", name.len(), self.json_desc(None, it, free, depth + 1)?));
                    }
                    return Ok(out);
                }
                let lit = match e.map(|e| &e.kind) {
                    Some(ExprKind::Record(lit)) => Some(lit),
                    _ => None,
                };
                let mut out = Vec::new();
                match lit {
                    Some(lit) => {
                        let mut keys: Vec<(&str, &Expr)> = Vec::new();
                        for f in lit {
                            match f {
                                RecField::Field(k, v) => match keys.iter_mut().find(|(n, _)| n == k) {
                                    Some(slot) => slot.1 = v,
                                    None => keys.push((k.as_str(), v)),
                                },
                                RecField::Spread(_) => {
                                    return Err(why(
                                        "`...x` in an object has no known key order",
                                        "write every key out: { a: x.a, b: x.b }",
                                    ))
                                }
                            }
                        }
                        // JS: array-index keys ascending first, the rest in the order written
                        let (mut idx, rest): (Vec<_>, Vec<_>) =
                            keys.into_iter().partition(|(k, _)| array_index(k).is_some());
                        idx.sort_by_key(|(k, _)| array_index(k));
                        for (k, v) in idx.into_iter().chain(rest) {
                            let ft =
                                fs.iter().find(|(n, _)| n == k).map(|(_, t)| t.clone()).unwrap_or_else(|| v.ty.clone());
                            out.push((k.to_string(), self.json_desc(Some(v), &ft, free, depth + 1)?));
                        }
                    }
                    None => {
                        if fs.len() > 1 && !free {
                            return Err(why(
                                format!(
                                    "an object with {} keys that is not written out here has no known key order",
                                    fs.len()
                                ),
                                "JSON.stringify({ a: x.a, b: x.b })  or  json.encode(x)",
                            ));
                        }
                        let mut sorted: Vec<&(String, Ty)> = fs.iter().collect();
                        sorted.sort_by(|a, b| a.0.cmp(&b.0));
                        for (k, ft) in sorted {
                            out.push((k.clone(), self.json_desc(None, ft, free, depth + 1)?));
                        }
                    }
                }
                let mut s = format!("r{}:", out.len());
                for (k, d) in out {
                    s.push_str(&format!("{}:{k}{d}", k.len()));
                }
                s
            }
            Ty::Union(vs) => {
                // variants of a union of records: only the one a written-out literal is can be written in order
                let mut out = format!("u{}:", vs.len());
                for v in vs {
                    let rv = self.resolve(v);
                    if !matches!(rv, Ty::Record(_)) {
                        return Err(why(
                            format!("a value of type {} cannot be written", t.show()),
                            "json.toString(value)",
                        ));
                    }
                    let literal_fits = match (e.map(|e| &e.kind), &rv) {
                        (Some(ExprKind::Record(lit)), Ty::Record(fs)) => {
                            lit.len() == fs.len()
                                && lit
                                    .iter()
                                    .all(|f| matches!(f, RecField::Field(k, _) if fs.iter().any(|(n, _)| n == k)))
                        }
                        _ => false,
                    };
                    out.push_str(&self.json_desc(
                        if literal_fits { e } else { None },
                        v,
                        free || (e.is_some() && !literal_fits),
                        depth + 1,
                    )?);
                }
                out
            }
            Ty::Map(..) => {
                return Err(why(
                    "a Map is written as {} by TS's JSON.stringify",
                    "json.encode(m)  (keys in insertion order)",
                ))
            }
            Ty::Typed(_) => {
                return Err(why(
                    "a typed array is written as an object with keys \"0\", \"1\" … by TS's JSON.stringify",
                    "JSON.stringify([...t])  (a JSON array of its numbers)",
                ))
            }
            other => {
                return Err(why(format!("a value of type {} cannot be written", other.show()), "json.toString(value)"))
            }
        })
    }
}
