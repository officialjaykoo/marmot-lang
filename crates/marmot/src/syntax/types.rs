use super::*;

impl<'s> Lower<'s> {
    // ---------- types ----------

    /// A return type: `void` (a function that returns nothing) is allowed only here.
    pub(crate) fn ret_ty(&mut self, t: &a::TSType) -> Ty {
        match t {
            a::TSType::TSVoidKeyword(_) => Ty::void(),
            _ => self.ty(t),
        }
    }

    pub(crate) fn ty(&mut self, t: &a::TSType) -> Ty {
        let span = sp(t.span());
        match t {
            a::TSType::TSBooleanKeyword(_) => Ty::Bool,
            a::TSType::TSStringKeyword(_) => Ty::Str,
            // a TS number is a double: marmot's `float` (an `int` is a number that is an integer)
            a::TSType::TSNumberKeyword(_) => Ty::Float,
            a::TSType::TSAnyKeyword(_)
            | a::TSType::TSUnknownKeyword(_)
            | a::TSType::TSNeverKeyword(_)
            | a::TSType::TSObjectKeyword(_) => {
                self.err(
                    Diagnostic::new("MARMOT-E100", span, format!("the `{}` type does not exist", self.text(span)))
                        .ts("any and unknown switch type checking off or postpone it.")
                        .hint("Write the exact type. Unchecked JSON has the type Json.")
                        .fix("value: Json"),
                );
                Ty::Unknown
            }
            a::TSType::TSNullKeyword(_) | a::TSType::TSUndefinedKeyword(_) | a::TSType::TSVoidKeyword(_) => {
                self.err(
                    Diagnostic::new("MARMOT-E101", span, format!("the `{}` type alone does not exist", self.text(span)))
                        .ts("void or a bare null/undefined type.")
                        .hint("Write `T | null` or `T | undefined` for a value that may be missing; `void` is only a return type.")
                        .fix("string | undefined"),
                );
                Ty::Unknown
            }
            a::TSType::TSArrayType(arr) => Ty::arr(self.ty(&arr.element_type)),
            a::TSType::TSTypeOperatorType(op) if op.operator == a::TSTypeOperatorOperator::Readonly => {
                match &op.type_annotation {
                    a::TSType::TSArrayType(_) => self.ty(&op.type_annotation),
                    _ => {
                        self.err(Diagnostic::new("MARMOT-E110", span, "readonly goes only before an array type"));
                        Ty::Unknown
                    }
                }
            }
            a::TSType::TSParenthesizedType(p) => self.ty(&p.type_annotation),
            a::TSType::TSUnionType(u) => {
                let is_null = |t: &a::TSType| matches!(t, a::TSType::TSNullKeyword(_));
                let is_undef = |t: &a::TSType| matches!(t, a::TSType::TSUndefinedKeyword(_));
                let (nulls, undefs) = (u.types.iter().any(is_null), u.types.iter().any(is_undef));
                let rest: Vec<&a::TSType> = u.types.iter().filter(|t| !is_null(t) && !is_undef(t)).collect();
                if (nulls || undefs) && !rest.is_empty() {
                    let items: Vec<Ty> = rest.iter().map(|t| self.ty(t)).collect();
                    let inner = Ty::union(items);
                    if nulls && undefs {
                        // one way to be missing: `T | undefined` (what Map.get and a?: T give)
                        let mut e = Edit::new(span);
                        for (i, t) in rest.iter().enumerate() {
                            if i > 0 {
                                e = e.t(" | ");
                            }
                            e = e.s(sp(t.span()));
                        }
                        self.err(
                            Diagnostic::new("MARMOT-E101", span, "a type cannot be both `| null` and `| undefined`")
                                .ts("null and undefined are two different missing values.")
                                .hint("Pick one. `T | undefined` is what Map.get, find and optional properties give.")
                                .edit(e.t(" | undefined")),
                        );
                    }
                    return if nulls && !undefs { Ty::Null(Box::new(inner)) } else { Ty::opt(inner) };
                }
                let items: Vec<Ty> = u.types.iter().map(|t| self.ty(t)).collect();
                Ty::union(items)
            }
            a::TSType::TSLiteralType(l) => match &l.literal {
                a::TSLiteral::StringLiteral(s) => match s.value.as_str() {
                    Some(v) => Ty::lit(v),
                    None => {
                        self.err(Diagnostic::new(
                            "MARMOT-E213",
                            span,
                            "strings with unpaired surrogates are not supported",
                        ));
                        Ty::Unknown
                    }
                },
                _ => {
                    self.err(
                        Diagnostic::new("MARMOT-E110", span, "literal types other than strings are not supported")
                            .hint("Literal types are strings only (\"A\" | \"B\").")
                            .fix("type Mode = \"on\" | \"off\";"),
                    );
                    Ty::Unknown
                }
            },
            a::TSType::TSTypeLiteral(lit) => self.members(&lit.members),
            a::TSType::TSTypeReference(r) => {
                let name = match &r.type_name {
                    a::TSTypeName::IdentifierReference(id) => id.name.as_str().to_string(),
                    _ => {
                        self.err(Diagnostic::new("MARMOT-E110", span, "dotted type names are not supported"));
                        return Ty::Unknown;
                    }
                };
                let args: Vec<Ty> = match &r.type_arguments {
                    Some(ta) if name == "Tensor" => ta.params.iter().map(|t| self.shape_ty(t)).collect(),
                    Some(ta) => ta.params.iter().map(|t| self.ty(t)).collect(),
                    None => Vec::new(),
                };
                self.named_ty(&name, args, span)
            }
            // `(x: A, y: B) => R`
            a::TSType::TSFunctionType(ft) => {
                if ft.type_parameters.is_some() {
                    self.generics(span);
                }
                if ft.params.rest.is_some() {
                    self.err(
                        Diagnostic::new("MARMOT-E113", span, "rest parameters (...args) are not supported")
                            .hint("Take an array parameter.")
                            .fix("(items: string[]) => void"),
                    );
                }
                let mut ps = Vec::new();
                for p in &ft.params.items {
                    let pspan = sp(p.span);
                    if p.optional {
                        self.err(
                            Diagnostic::new("MARMOT-E113", pspan, "optional parameters in a function type are not supported")
                                .ts("A caller may leave the parameter out.")
                                .hint("A function value is always called with all its arguments. Take `T | undefined` and pass undefined.")
                                .fix("(x: T | undefined) => R"),
                        );
                    }
                    match &p.type_annotation {
                        Some(t) => ps.push(self.ty(&t.type_annotation)),
                        None => {
                            self.err(Diagnostic::new(
                                "MARMOT-E211",
                                pspan,
                                "a parameter of a function type has no type",
                            ));
                            ps.push(Ty::Unknown);
                        }
                    }
                }
                let r = self.ret_ty(&ft.return_type.type_annotation);
                Ty::fun(ps, r)
            }
            // `[A, B]`: a record with fields `0`, `1` (TS arrays of fixed length)
            a::TSType::TSTupleType(tt) => {
                let mut items = Vec::new();
                for el in &tt.element_types {
                    match el.as_ts_type() {
                        Some(t) => items.push(self.ty(t)),
                        None => {
                            self.err(unsupported(sp(el.span()), "optional, rest and named tuple elements"));
                            items.push(Ty::Unknown);
                        }
                    }
                }
                if items.is_empty() {
                    self.err(unsupported(span, "the empty tuple type"));
                    return Ty::Unknown;
                }
                Ty::tuple(items)
            }
            a::TSType::TSIntersectionType(_) => {
                self.err(
                    Diagnostic::new("MARMOT-E110", span, "intersection types (A & B) do not exist")
                        .hint("Write a new record type with all the fields.")
                        .fix("type Both = { a: int; b: int };"),
                );
                Ty::Unknown
            }
            _ => {
                self.err(
                    Diagnostic::new("MARMOT-E110", span, format!("unsupported type syntax: {}", self.text(span)))
                        .ts("Types are computed with conditional, mapped, keyof, typeof and indexed access types.")
                        .hint("Types are int, float, decimal, boolean, string, literals, arrays, Map, records, unions, Option, Result and Json.")
                        .fix("Write the shape you need directly as a record or a union."),
                );
                Ty::Unknown
            }
        }
    }

    /// The record type of `{ a: T; b?: U }` members (a type literal or an interface body).
    pub(crate) fn members(&mut self, members: &[a::TSSignature]) -> Ty {
        let mut fields: Vec<(String, Ty)> = Vec::new();
        for m in members {
            match m {
                a::TSSignature::TSPropertySignature(p) => {
                    let fspan = sp(p.span);
                    let Some(name) = self.prop_key(&p.key) else { continue };
                    let ty = match &p.type_annotation {
                        Some(t) => self.ty(&t.type_annotation),
                        None => {
                            self.err(Diagnostic::new("MARMOT-E211", fspan, format!("property `{name}` has no type")));
                            Ty::Unknown
                        }
                    };
                    if fields.iter().any(|(n, _)| *n == name) {
                        self.err(Diagnostic::new("MARMOT-E214", fspan, format!("property `{name}` is declared twice")));
                        continue;
                    }
                    // `a?: T`: may be left out of a literal (undefined)
                    let ty = if p.optional && !matches!(ty, Ty::Option(_)) { Ty::opt(ty) } else { ty };
                    fields.push((name, ty));
                }
                other => self.err(
                    Diagnostic::new(
                        "MARMOT-E110",
                        sp(other.span()),
                        "record types contain only `name: type` properties",
                    )
                    .ts("Methods and index signatures ([k: string]: T).")
                    .hint("A collection with open-ended keys is a Map<string, T>.")
                    .fix("Map<string, int>"),
                ),
            }
        }
        Ty::record(fields)
    }

    /// The type argument of `Tensor<[R, C]>`: a tuple of dimensions, each a number literal, a
    /// type parameter (`N`, the same everywhere it appears) or `number` (known only at run time).
    pub(crate) fn shape_ty(&mut self, t: &a::TSType) -> Ty {
        let span = sp(t.span());
        let a::TSType::TSTupleType(tt) = t else {
            // a whole shape named by a type parameter: `function add<S>(a: Tensor<S>, b: Tensor<S>)`
            if let a::TSType::TSTypeReference(_) = t {
                let inner = self.ty(t);
                if matches!(inner, Ty::Param(_) | Ty::Unknown) {
                    return inner;
                }
            }
            self.err(
                Diagnostic::new("MARMOT-E110", span, "a tensor shape is a tuple of sizes, like [784, N]")
                    .hint("Write the sizes of each axis: Tensor<[rows, columns]>.")
                    .fix("Tensor<[3, 4]>"),
            );
            return Ty::Unknown;
        };
        let mut dims = Vec::new();
        for el in &tt.element_types {
            let Some(d) = el.as_ts_type() else {
                self.err(unsupported(sp(el.span()), "optional, rest and named tuple elements"));
                dims.push(Ty::Unknown);
                continue;
            };
            dims.push(match d {
                a::TSType::TSLiteralType(l) => match &l.literal {
                    a::TSLiteral::NumericLiteral(n)
                        if n.value >= 0.0 && n.value.fract() == 0.0 && n.value < 9007199254740992.0 =>
                    {
                        Ty::dim(n.value as u64)
                    }
                    _ => {
                        self.err(
                            Diagnostic::new("MARMOT-E110", sp(d.span()), "a tensor size is a whole number 0 or more")
                                .fix("Tensor<[3, 4]>"),
                        );
                        Ty::Unknown
                    }
                },
                a::TSType::TSNumberKeyword(_) => Ty::any_dim(),
                other => {
                    let inner = self.ty(other);
                    if !matches!(inner, Ty::Param(_) | Ty::Unknown) {
                        self.err(
                            Diagnostic::new(
                                "MARMOT-E110",
                                sp(other.span()),
                                "a tensor size is a number, `number` or a type parameter",
                            )
                            .hint("Declare the name as a type parameter: function f<N>(x: Tensor<[N, 784]>).")
                            .fix("Tensor<[3, 4]>"),
                        );
                        Ty::Unknown
                    } else {
                        inner
                    }
                }
            });
        }
        if dims.is_empty() {
            self.err(unsupported(span, "the empty tuple type"));
            return Ty::Unknown;
        }
        Ty::tuple(dims)
    }

    pub(crate) fn named_ty(&mut self, name: &str, args: Vec<Ty>, span: Span) -> Ty {
        if self.tparams.iter().any(|p| p == name) {
            if !args.is_empty() {
                self.err(Diagnostic::new(
                    "MARMOT-E212",
                    span,
                    format!("type parameter `{name}` cannot take type arguments"),
                ));
            }
            return Ty::Param(name.to_string());
        }
        let want = |n: usize| n;
        let arity = match name {
            // `Promise<T>` (an async result) is T: I/O is synchronous
            "Promise" if args.len() == 1 => {
                let mut d = Diagnostic::new("MARMOT-E109", span, "marmot is TS syntax but has no Promise")
                    .ts("An async function returns a Promise<T> that is awaited later.")
                    .hint("I/O is synchronous: the function returns T itself.");
                let text = self.text(span).to_string();
                if let Some(inner) = text.strip_prefix("Promise<").and_then(|x| x.strip_suffix('>')) {
                    d = d.edit(Edit::new(span).t(inner.trim()));
                }
                self.err(d);
                return args.into_iter().next().unwrap_or(Ty::Unknown);
            }
            "Option" | "Array" | "ReadonlyArray" | "Table" | "MessageEvent" | "DedicatedWorkerGlobalScope" => want(1),
            "Result" | "Map" | "ReadonlyMap" | "Worker" | "BTreeMap" => want(2),
            "Set" | "ReadonlySet" | "VecDeque" | "BinaryHeap" | "JsonLines" => want(1),
            "Record" | "Partial" | "Required" | "Pick" | "Omit" | "Readonly" | "Promise" => {
                self.err(
                    Diagnostic::new("MARMOT-E110", span, format!("the `{name}<...>` type does not exist"))
                        .hint("A collection with open-ended keys is a Map<K, V>; a value with a fixed shape is a record type.")
                        .fix("Map<string, int>"),
                );
                return Ty::Unknown;
            }
            _ => 0,
        };
        if arity == 0 && !args.is_empty() {
            if matches!(name, "int" | "float" | "decimal" | "RegExp") || Cap::from_name(name).is_some() {
                self.err(Diagnostic::new("MARMOT-E212", span, format!("`{name}` takes no type arguments")));
                return Ty::Unknown;
            }
            // a generic user alias; the checker verifies the name and the count
            return Ty::App(name.to_string(), args);
        }
        if args.len() != arity {
            {
                self.err(Diagnostic::new("MARMOT-E212", span, format!("`{name}` needs {arity} type arguments")));
            }
            return Ty::Unknown;
        }
        let mut it = args.into_iter();
        let mut next = || it.next().unwrap_or(Ty::Unknown);
        match name {
            "int" => Ty::Int,
            "float" => Ty::Float,
            "decimal" => Ty::Decimal,
            "RegExp" => Ty::Regex,
            "BufWriter" => Ty::Writer,
            "BitSet" => Ty::BitSet,
            "VecDeque" | "BinaryHeap" | "JsonLines" => {
                let kind = crate::ir::CollKind::from_name(name).expect("kind");
                Ty::Coll(kind, Box::new(next()), Box::new(Ty::Never))
            }
            "BTreeMap" => {
                let k = next();
                Ty::Coll(crate::ir::CollKind::Sorted, Box::new(k), Box::new(next()))
            }
            "TextEncoder" => Ty::TextEncoder,
            "TextDecoder" => Ty::TextDecoder,
            n if crate::ir::TaKind::from_name(n).is_some() => Ty::Typed(crate::ir::TaKind::from_name(n).expect("kind")),
            "Option" => Ty::opt(next()),
            "Array" | "ReadonlyArray" => Ty::arr(next()),
            "Table" => Ty::Table(Box::new(next())),
            "Result" => {
                let t = next();
                Ty::res(t, next())
            }
            "Map" | "ReadonlyMap" => {
                let k = next();
                Ty::map(k, next())
            }
            "Set" | "ReadonlySet" => Ty::map(next(), Ty::Never),
            "Worker" => {
                let a = next();
                Ty::Worker(Box::new(a), Box::new(next()))
            }
            "MessageEvent" => crate::ir::message_event(next()),
            "ErrorEvent" => crate::ir::error_event(),
            "DedicatedWorkerGlobalScope" => Ty::WorkerScope(Box::new(next())),
            n => match Cap::from_name(n) {
                Some(c) => Ty::Cap(c),
                None => Ty::named(n),
            },
        }
    }

    pub(crate) fn prop_key(&mut self, k: &a::PropertyKey) -> Option<String> {
        match k {
            a::PropertyKey::StaticIdentifier(id) => Some(id.name.as_str().to_string()),
            a::PropertyKey::StringLiteral(s) => s.value.as_str().map(|v| v.to_string()),
            other => {
                self.err(
                    Diagnostic::new("MARMOT-E114", sp(other.span()), "computed property names are not supported")
                        .hint("A collection with open-ended keys is a Map.")
                        .fix("map.set(m, key, value)"),
                );
                None
            }
        }
    }
}
