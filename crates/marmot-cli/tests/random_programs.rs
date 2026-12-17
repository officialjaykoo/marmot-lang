//! Random programs: a seeded generator writes small, well-typed marmot programs (records with
//! spread updates, arrays, Maps, strings with non-ASCII text, a class, a union `switch`, closures
//! that capture locals, `let` rebinding in loops and branches, `break`, early `return`, helper
//! functions) and each one must
//! (a) pass the checker and build,
//! (b) run natively to exit code 0 with no value left alive (`MARMOT_LEAK_CHECK=1`), both as
//!     shipped and in check mode (`MARMOT_RC_CHECK=1`: no double free, no use after free),
//! (c) print what the same program prints as TypeScript under Bun (with a small prelude for the
//!     standard functions), when `bun` is on the PATH (skipped otherwise).
//!
//! `MARMOT_RANDOM_PROGRAMS=n` (default 16) and `MARMOT_RANDOM_SEED=s` (default 1) choose the seeds
//! `s..s+n`. A failure names its seed and keeps the program's folder.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Ty {
    Int,
    Str,
    Bool,
    Ints,
    Strs,
    Rec,
    Map,
    Cls,
    Shape,
    Recs,
}

const ALL: [Ty; 10] = [Ty::Int, Ty::Str, Ty::Bool, Ty::Ints, Ty::Strs, Ty::Rec, Ty::Map, Ty::Cls, Ty::Shape, Ty::Recs];

impl Ty {
    fn ts(self) -> &'static str {
        match self {
            Ty::Int => "int",
            Ty::Str => "string",
            Ty::Bool => "boolean",
            Ty::Ints => "int[]",
            Ty::Strs => "string[]",
            Ty::Rec => "R",
            Ty::Map => "Map<string, int>",
            Ty::Cls => "C",
            Ty::Shape => "Shape",
            Ty::Recs => "R[]",
        }
    }
}

struct Var {
    name: String,
    ty: Ty,
    mutable: bool,
}

struct Helper {
    name: String,
    params: Vec<Ty>,
    ret: Ty,
}

struct Gen {
    rng: u64,
    vars: Vec<Var>,
    helpers: Vec<Helper>,
    fresh: usize,
    /// Inside a loop (`break` allowed).
    in_loop: bool,
    /// Inside `main` (may print with `out = [...out, …]`).
    in_main: bool,
    /// The helper's return type (early `return` allowed).
    ret: Option<Ty>,
}

const STRS: [&str; 9] = ["a", "bc", "é", "한글", "😀", "", "x,y", "Zz", "ß"];

impl Gen {
    fn new(seed: u64) -> Self {
        Gen { rng: seed, vars: Vec::new(), helpers: Vec::new(), fresh: 0, in_loop: false, in_main: false, ret: None }
    }

    /// SplitMix64.
    fn next(&mut self) -> u64 {
        self.rng = self.rng.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.rng;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    fn name(&mut self, prefix: &str) -> String {
        self.fresh += 1;
        format!("{prefix}{}", self.fresh)
    }

    fn var_of(&mut self, ty: Ty) -> Option<String> {
        let names: Vec<String> = self.vars.iter().filter(|v| v.ty == ty).map(|v| v.name.clone()).collect();
        if names.is_empty() {
            None
        } else {
            Some(names[self.below(names.len())].clone())
        }
    }

    fn small(&mut self) -> String {
        format!("{}", self.below(120) as i64 - 20)
    }

    /// An expression of type `ty`; `d` limits nesting.
    fn expr(&mut self, ty: Ty, d: usize) -> String {
        if let Some(v) = self.var_of(ty) {
            if d == 0 || self.chance(35) {
                return v;
            }
        }
        if d == 0 {
            return self.leaf(ty);
        }
        let d = d - 1;
        match ty {
            Ty::Int => match self.below(19) {
                0 => format!("({} + {}) % 1000", self.expr(Ty::Int, d), self.expr(Ty::Int, d)),
                1 => format!("({} * {}) % 1000", self.expr(Ty::Int, d), self.expr(Ty::Int, d)),
                2 => format!("({} - {}) % 1000", self.expr(Ty::Int, d), self.expr(Ty::Int, d)),
                3 => format!("{}.length", self.expr(Ty::Ints, d)),
                4 => format!("{}.length", self.expr(Ty::Str, d)),
                5 => format!("{}.n", self.expr(Ty::Rec, d)),
                6 => format!("unwrapOr(list.get({}, {}), {})", self.expr(Ty::Ints, d), self.below(4), self.small()),
                7 => format!("Math.max({}, {})", self.expr(Ty::Int, d), self.expr(Ty::Int, d)),
                8 => {
                    let (acc, x) = (self.name("acc"), self.name("x"));
                    let k = self.expr(Ty::Int, d);
                    let start = self.expr(Ty::Int, d);
                    format!("{}.reduce(({acc}, {x}) => ({acc} + {x} * {k}) % 1000, {start})", self.expr(Ty::Ints, d))
                }
                9 => {
                    let x = self.name("x");
                    let k = self.expr(Ty::Int, d);
                    format!("{}.filter(({x}) => {x} > {k}).length", self.expr(Ty::Ints, d))
                }
                10 => format!("{}.indexOf({})", self.expr(Ty::Ints, d), self.expr(Ty::Int, d)),
                11 => format!("({} ? {} : {})", self.expr(Ty::Bool, d), self.expr(Ty::Int, d), self.expr(Ty::Int, d)),
                12 => format!("{}.size", self.expr(Ty::Map, d)),
                13 => {
                    format!("unwrapOr(map.get({}, {}), {})", self.expr(Ty::Map, d), self.expr(Ty::Str, d), self.small())
                }
                14 => format!("intDiv({}, {})", self.expr(Ty::Int, d), 1 + self.below(9)),
                15 => {
                    // a closure that captures a string
                    let x = self.name("x");
                    let s = self.expr(Ty::Str, d);
                    format!("{}.findIndex(({x}) => {x} === {s})", self.expr(Ty::Strs, d))
                }
                16 => format!("{}.length", self.expr(Ty::Recs, d)),
                17 => {
                    let (acc, r) = (self.name("acc"), self.name("r"));
                    format!("{}.reduce(({acc}, {r}) => ({acc} + {r}.n) % 1000, 0)", self.expr(Ty::Recs, d))
                }
                _ => format!("{}.n", self.expr(Ty::Cls, d)),
            },
            Ty::Str => match self.below(15) {
                0 => format!("str.sliceChars(`${{{}}}-${{{}}}`, 0, 12)", self.expr(Ty::Str, d), self.expr(Ty::Int, d)),
                1 => format!("{}.s", self.expr(Ty::Rec, d)),
                2 => format!("{}.map((x) => `${{x}}`).join(\",\")", self.expr(Ty::Ints, d)),
                3 => format!("str.sliceChars({}.join(\"|\"), 0, 16)", self.expr(Ty::Strs, d)),
                4 => format!("{}.toUpperCase()", self.expr(Ty::Str, d)),
                5 => format!("{}.label()", self.expr(Ty::Cls, d)),
                6 => format!("({} ? {} : {})", self.expr(Ty::Bool, d), self.expr(Ty::Str, d), self.expr(Ty::Str, d)),
                7 => format!("({}).toString()", self.expr(Ty::Int, d)),
                8 => format!("shapeText({})", self.expr(Ty::Shape, d)),
                9 => format!("map.keys({}).join(\",\")", self.expr(Ty::Map, d)),
                10 => format!("{}.replaceAll(\"a\", \"b\")", self.expr(Ty::Str, d)),
                11 => format!("{}.padStart(4, \"*\")", self.expr(Ty::Str, d)),
                12 => {
                    let x = self.name("x");
                    let k = self.expr(Ty::Int, d);
                    let dflt = self.expr(Ty::Str, d);
                    format!("unwrapOr({}.find(({x}) => {x}.length > {k} % 3), {dflt})", self.expr(Ty::Strs, d))
                }
                13 => {
                    // a closure that captures a record and returns a string
                    let x = self.name("x");
                    let r = self.expr(Ty::Rec, d);
                    format!("{}.map(({x}) => `${{{x}.s}}${{{r}.n}}`).join(\"\")", self.expr(Ty::Recs, d))
                }
                _ => self.call(Ty::Str, d).unwrap_or_else(|| self.leaf(Ty::Str)),
            },
            Ty::Bool => match self.below(11) {
                0 => format!("{} < {}", self.expr(Ty::Int, d), self.expr(Ty::Int, d)),
                1 => format!("{} === {}", self.expr(Ty::Int, d), self.expr(Ty::Int, d)),
                // (two different string literals cannot be equal: a type error, as in TS)
                2 => format!("{}.toLowerCase() === {}", self.expr(Ty::Str, d), self.expr(Ty::Str, d)),
                3 => format!("{}.includes({})", self.expr(Ty::Ints, d), self.expr(Ty::Int, d)),
                4 => format!("!({})", self.expr(Ty::Bool, d)),
                5 => format!("({} && {})", self.expr(Ty::Bool, d), self.expr(Ty::Bool, d)),
                6 => format!("equals({}, {})", self.expr(Ty::Rec, d), self.expr(Ty::Rec, d)),
                7 => format!("{}.startsWith({})", self.expr(Ty::Str, d), self.expr(Ty::Str, d)),
                8 => format!("{}.has({})", self.expr(Ty::Map, d), self.expr(Ty::Str, d)),
                9 => {
                    let x = self.name("x");
                    let r = self.expr(Ty::Rec, d);
                    format!("{}.some(({x}) => equals({x}, {r}))", self.expr(Ty::Recs, d))
                }
                _ => {
                    let x = self.name("x");
                    let k = self.expr(Ty::Int, d);
                    format!("{}.some(({x}) => {x} > {k})", self.expr(Ty::Ints, d))
                }
            },
            Ty::Ints => match self.below(13) {
                0 => format!("[{}, {}]", self.expr(Ty::Int, d), self.expr(Ty::Int, d)),
                1 => format!("[...{}, {}]", self.expr(Ty::Ints, d), self.expr(Ty::Int, d)),
                2 => {
                    let x = self.name("x");
                    let k = self.expr(Ty::Int, d);
                    format!("{}.map(({x}) => ({x} + {k}) % 1000)", self.expr(Ty::Ints, d))
                }
                3 => {
                    let x = self.name("x");
                    format!("{}.filter(({x}) => {x} % 2 === 0)", self.expr(Ty::Ints, d))
                }
                4 => {
                    let (p, q) = (self.name("p"), self.name("q"));
                    format!("{}.toSorted(({p}, {q}) => {p} - {q})", self.expr(Ty::Ints, d))
                }
                5 => format!("{}.toReversed()", self.expr(Ty::Ints, d)),
                6 => format!("{}.slice({}, {})", self.expr(Ty::Ints, d), self.below(3), 1 + self.below(4)),
                7 => format!("{}.concat({})", self.expr(Ty::Ints, d), self.expr(Ty::Ints, d)),
                8 => format!("range(0, {})", self.below(5)),
                9 => format!("{}.xs", self.expr(Ty::Rec, d)),
                10 => format!("({} ? {} : {})", self.expr(Ty::Bool, d), self.expr(Ty::Ints, d), self.expr(Ty::Ints, d)),
                11 => {
                    let x = self.name("x");
                    let k = self.expr(Ty::Int, d);
                    format!("{}.slice(0, 3).flatMap(({x}) => [{x}, {k}])", self.expr(Ty::Ints, d))
                }
                _ => self.call(Ty::Ints, d).unwrap_or_else(|| self.leaf(Ty::Ints)),
            },
            Ty::Strs => match self.below(8) {
                0 => format!("[{}, {}]", self.expr(Ty::Str, d), self.expr(Ty::Str, d)),
                1 => {
                    let x = self.name("x");
                    format!("{}.map(({x}) => `<${{{x}}}>`)", self.expr(Ty::Ints, d))
                }
                2 => format!("{}.split(\",\")", self.expr(Ty::Str, d)),
                3 => format!("[...{}, {}]", self.expr(Ty::Strs, d), self.expr(Ty::Str, d)),
                4 => format!("{}.toSorted()", self.expr(Ty::Strs, d)),
                5 => {
                    let x = self.name("x");
                    let k = self.expr(Ty::Int, d);
                    format!("{}.filter(({x}) => {x}.length > {k} % 3)", self.expr(Ty::Strs, d))
                }
                6 => {
                    let x = self.name("x");
                    let s = self.expr(Ty::Str, d);
                    format!("{}.map(({x}) => str.sliceChars(`${{{x}}}${{{s}}}`, 0, 6))", self.expr(Ty::Strs, d))
                }
                _ => format!("{}.tags", self.expr(Ty::Cls, d)),
            },
            Ty::Rec => match self.below(7) {
                0 => format!(
                    "{{ n: {}, s: {}, xs: {} }}",
                    self.expr(Ty::Int, d),
                    self.expr(Ty::Str, d),
                    self.expr(Ty::Ints, d)
                ),
                1 => format!("{{ ...{}, n: {} }}", self.expr(Ty::Rec, d), self.expr(Ty::Int, d)),
                2 => {
                    let r = self.expr(Ty::Rec, d);
                    let k = self.expr(Ty::Int, d);
                    match self.var_of(Ty::Rec) {
                        Some(v) => format!("{{ ...{v}, xs: [...{v}.xs, {k}] }}"),
                        None => format!("{{ ...{r}, s: \"r\" }}"),
                    }
                }
                3 => format!("({} ? {} : {})", self.expr(Ty::Bool, d), self.expr(Ty::Rec, d), self.expr(Ty::Rec, d)),
                4 => format!("{{ ...{}, s: {} }}", self.expr(Ty::Rec, d), self.expr(Ty::Str, d)),
                5 => {
                    let x = self.name("x");
                    let k = self.expr(Ty::Int, d);
                    let dflt = self.expr(Ty::Rec, d);
                    format!("unwrapOr({}.find(({x}) => {x}.n > {k}), {dflt})", self.expr(Ty::Recs, d))
                }
                _ => self.call(Ty::Rec, d).unwrap_or_else(|| self.leaf(Ty::Rec)),
            },
            Ty::Recs => match self.below(7) {
                0 => format!("[{}, {}]", self.expr(Ty::Rec, d), self.expr(Ty::Rec, d)),
                1 => format!("[...{}, {}]", self.expr(Ty::Recs, d), self.expr(Ty::Rec, d)),
                2 => {
                    // a closure that builds records from records and a captured value
                    let x = self.name("x");
                    let k = self.expr(Ty::Int, d);
                    format!("{}.map(({x}) => ({{ ...{x}, n: ({x}.n + {k}) % 1000 }}))", self.expr(Ty::Recs, d))
                }
                3 => {
                    let x = self.name("x");
                    format!("{}.filter(({x}) => {x}.xs.length > 1)", self.expr(Ty::Recs, d))
                }
                4 => {
                    let (p, q) = (self.name("p"), self.name("q"));
                    format!("{}.toSorted(({p}, {q}) => {p}.n - {q}.n)", self.expr(Ty::Recs, d))
                }
                5 => format!("{}.slice(0, 3).toReversed()", self.expr(Ty::Recs, d)),
                _ => {
                    let x = self.name("x");
                    let s = self.expr(Ty::Str, d);
                    format!("{}.map(({x}) => ({{ n: {x}, s: {s}, xs: [{x}] }}))", self.expr(Ty::Ints, d))
                }
            },
            Ty::Map => match self.below(3) {
                0 => {
                    format!("map.set({}, {}, {})", self.expr(Ty::Map, d), self.expr(Ty::Str, d), self.expr(Ty::Int, d))
                }
                1 => self.leaf(Ty::Map),
                _ => format!(
                    "map.set(map.set({}, {}, {}), \"k\", {})",
                    self.expr(Ty::Map, d),
                    self.expr(Ty::Str, d),
                    self.expr(Ty::Int, d),
                    self.expr(Ty::Int, d)
                ),
            },
            Ty::Cls => match self.below(3) {
                0 => format!("new C({}, {})", self.expr(Ty::Int, d), self.expr(Ty::Strs, d)),
                _ => format!("{}.add({})", self.expr(Ty::Cls, d), self.expr(Ty::Int, d)),
            },
            Ty::Shape => match self.below(3) {
                0 => format!("dot({})", self.expr(Ty::Rec, d)),
                1 => format!("pair({}, {})", self.expr(Ty::Rec, d), self.expr(Ty::Ints, d)),
                _ => format!("grow({}, {})", self.expr(Ty::Shape, d), self.expr(Ty::Int, d)),
            },
        }
    }

    /// An expression with no variables.
    fn leaf(&mut self, ty: Ty) -> String {
        match ty {
            Ty::Int => self.small(),
            Ty::Str => format!("{:?}", STRS[self.below(STRS.len())]),
            Ty::Bool => (if self.chance(50) { "true" } else { "false" }).into(),
            Ty::Ints => format!("[{}, {}, {}]", self.small(), self.small(), self.small()),
            Ty::Strs => format!("[{}, {}]", self.leaf(Ty::Str), self.leaf(Ty::Str)),
            Ty::Rec => format!("{{ n: {}, s: {}, xs: {} }}", self.small(), self.leaf(Ty::Str), self.leaf(Ty::Ints)),
            Ty::Map => "map.empty<string, int>()".into(),
            Ty::Cls => format!("new C({}, {})", self.small(), self.leaf(Ty::Strs)),
            Ty::Shape => format!("dot({})", self.leaf(Ty::Rec)),
            Ty::Recs => format!("[{}]", self.leaf(Ty::Rec)),
        }
    }

    /// A call of a helper returning `ty`, if there is one.
    fn call(&mut self, ty: Ty, d: usize) -> Option<String> {
        let cands: Vec<usize> = (0..self.helpers.len()).filter(|i| self.helpers[*i].ret == ty).collect();
        if cands.is_empty() {
            return None;
        }
        let h = cands[self.below(cands.len())];
        let params = self.helpers[h].params.clone();
        let args: Vec<String> = params.iter().map(|t| self.expr(*t, d)).collect();
        Some(format!("{}({})", self.helpers[h].name, args.join(", ")))
    }

    /// How a value of type `ty` is printed (same text in marmot and TS).
    fn show(ty: Ty, v: &str) -> String {
        match ty {
            Ty::Int | Ty::Str | Ty::Bool => format!("${{{v}}}"),
            Ty::Ints => format!("[${{{v}.map((x) => `${{x}}`).join(\",\")}}]"),
            Ty::Strs => format!("[${{{v}.join(\"|\")}}]"),
            Ty::Rec => format!("{{${{{v}.n}}/${{{v}.s}}/${{{v}.xs.map((x) => `${{x}}`).join(\",\")}}}}"),
            Ty::Map => {
                format!("{{${{map.keys({v}).join(\",\")}}=${{map.values({v}).map((x) => `${{x}}`).join(\",\")}}}}")
            }
            Ty::Cls => format!("${{{v}.label()}}"),
            Ty::Shape => format!("${{shapeText({v})}}"),
            Ty::Recs => format!("<${{{v}.map((r) => `${{r.n}}/${{r.s}}`).join(\";\")}}>"),
        }
    }

    fn pick_ty(&mut self) -> Ty {
        ALL[self.below(ALL.len())]
    }

    /// Statements at indentation `ind`; `budget` limits their number and nesting.
    fn block(&mut self, out: &mut String, ind: usize, budget: usize, depth: usize) {
        let mark = self.vars.len();
        let pad = "  ".repeat(ind);
        for _ in 0..budget {
            match self.below(13) {
                0..=2 => {
                    let ty = self.pick_ty();
                    let e = self.expr(ty, 2);
                    let mutable = self.chance(60);
                    let name = self.name("v");
                    let kw = if mutable { "let" } else { "const" };
                    let _ = writeln!(out, "{pad}{kw} {name}: {} = {e};", ty.ts());
                    self.vars.push(Var { name, ty, mutable });
                }
                3..=5 => {
                    // rebinding, often in terms of the old value (the in-place update paths)
                    let lets: Vec<usize> = (0..self.vars.len()).filter(|i| self.vars[*i].mutable).collect();
                    if lets.is_empty() {
                        continue;
                    }
                    let i = lets[self.below(lets.len())];
                    let (name, ty) = (self.vars[i].name.clone(), self.vars[i].ty);
                    let e = match (ty, self.below(3)) {
                        (Ty::Ints, 0) => format!("[...{name}, {}]", self.expr(Ty::Int, 1)),
                        (Ty::Rec, 0) => format!("{{ ...{name}, n: ({name}.n + {}) % 1000 }}", self.expr(Ty::Int, 1)),
                        (Ty::Rec, 1) => format!("{{ ...{name}, xs: [...{name}.xs, {}] }}", self.expr(Ty::Int, 1)),
                        (Ty::Map, 0) => {
                            format!("map.set({name}, {}, {})", self.expr(Ty::Str, 1), self.expr(Ty::Int, 1))
                        }
                        (Ty::Str, 0) => format!("str.sliceChars(`${{{name}}}${{{}}}`, 0, 10)", self.expr(Ty::Str, 1)),
                        (Ty::Int, 0) => format!("({name} + {}) % 1000", self.expr(Ty::Int, 1)),
                        (Ty::Cls, 0) => format!("{name}.add({})", self.expr(Ty::Int, 1)),
                        (Ty::Recs, 0) => format!("[...{name}, {}]", self.expr(Ty::Rec, 1)),
                        (Ty::Recs, 1) => {
                            let x = self.name("x");
                            format!("{name}.map(({x}) => ({{ ...{x}, xs: [...{x}.xs, {x}.n] }}))")
                        }
                        _ => self.expr(ty, 2),
                    };
                    let _ = writeln!(out, "{pad}{name} = {e};");
                }
                6..=7 if self.in_main => {
                    let ty = self.pick_ty();
                    let e = self.expr(ty, 2);
                    let shown = Self::show(ty, &format!("({e})"));
                    let _ = writeln!(out, "{pad}out = [...out, `{shown}`];");
                }
                8 if depth > 0 => {
                    let c = self.expr(Ty::Bool, 2);
                    let _ = writeln!(out, "{pad}if ({c}) {{");
                    {
                        let n = 1 + self.below(3);
                        self.block(out, ind + 1, n, depth - 1);
                    }
                    let _ = writeln!(out, "{pad}}} else {{");
                    {
                        let n = self.below(3);
                        self.block(out, ind + 1, n, depth - 1);
                    }
                    let _ = writeln!(out, "{pad}}}");
                }
                9 if depth > 0 => {
                    let xs = self.expr(Ty::Ints, 1);
                    let x = self.name("it");
                    let _ = writeln!(out, "{pad}for (const {x} of ({xs}).slice(0, 3)) {{");
                    self.vars.push(Var { name: x, ty: Ty::Int, mutable: false });
                    let outer = std::mem::replace(&mut self.in_loop, true);
                    {
                        let n = 1 + self.below(3);
                        self.block(out, ind + 1, n, depth - 1);
                    }
                    self.in_loop = outer;
                    self.vars.pop();
                    let _ = writeln!(out, "{pad}}}");
                }
                10 if depth > 0 => {
                    let i = self.name("i");
                    let _ = writeln!(out, "{pad}for (let {i} = 0; {i} < {}; {i}++) {{", 1 + self.below(3));
                    self.vars.push(Var { name: i, ty: Ty::Int, mutable: false });
                    let outer = std::mem::replace(&mut self.in_loop, true);
                    {
                        let n = 1 + self.below(3);
                        self.block(out, ind + 1, n, depth - 1);
                    }
                    self.in_loop = outer;
                    self.vars.pop();
                    let _ = writeln!(out, "{pad}}}");
                }
                11 => {
                    let c = self.expr(Ty::Bool, 1);
                    if self.in_loop && self.chance(50) {
                        let _ = writeln!(out, "{pad}if ({c}) {{\n{pad}  break;\n{pad}}}");
                    } else if let Some(ret) = self.ret {
                        let e = self.expr(ret, 1);
                        let _ = writeln!(out, "{pad}if ({c}) {{\n{pad}  return {e};\n{pad}}}");
                    } else if self.in_main {
                        // Option narrowing on a `const`
                        let o = self.name("o");
                        let xs = self.expr(Ty::Ints, 1);
                        let _ = writeln!(out, "{pad}const {o}: Option<int> = list.get({xs}, {});", self.below(4));
                        let _ = writeln!(out, "{pad}if ({o}.kind === \"some\") {{");
                        let _ = writeln!(out, "{pad}  out = [...out, `some ${{{o}.value}}`];");
                        let _ = writeln!(out, "{pad}}} else {{\n{pad}  out = [...out, \"none\"];\n{pad}}}");
                    }
                }
                12 if self.in_main => {
                    let sh = self.expr(Ty::Shape, 1);
                    let v = self.name("sh");
                    let _ = writeln!(out, "{pad}const {v}: Shape = {sh};");
                    let _ = writeln!(out, "{pad}switch ({v}.kind) {{");
                    let _ = writeln!(out, "{pad}  case \"dot\":");
                    let _ = writeln!(out, "{pad}    out = [...out, `dot ${{{v}.r.n}}`];\n{pad}    break;");
                    let _ = writeln!(out, "{pad}  case \"pair\":");
                    let _ = writeln!(
                        out,
                        "{pad}    out = [...out, `pair ${{{v}.b.length}} ${{{v}.a.s}}`];\n{pad}    break;"
                    );
                    let _ = writeln!(out, "{pad}}}");
                }
                _ => {}
            }
        }
        self.vars.truncate(mark);
    }

    fn program(&mut self) -> String {
        let mut p = String::from(FIXED);
        for k in 0..1 + self.below(3) {
            let params: Vec<Ty> = (0..1 + self.below(3)).map(|_| self.pick_ty()).collect();
            let ret = [Ty::Int, Ty::Str, Ty::Rec, Ty::Ints, Ty::Recs][self.below(5)];
            let name = format!("h{k}");
            let sig: Vec<String> = params.iter().enumerate().map(|(i, t)| format!("p{i}: {}", t.ts())).collect();
            let _ = writeln!(p, "function {name}({}): {} {{", sig.join(", "), ret.ts());
            self.vars =
                params.iter().enumerate().map(|(i, t)| Var { name: format!("p{i}"), ty: *t, mutable: false }).collect();
            self.ret = Some(ret);
            let n = 2 + self.below(4);
            self.block(&mut p, 1, n, 2);
            let e = self.expr(ret, 2);
            let _ = writeln!(p, "  return {e};\n}}\n");
            self.helpers.push(Helper { name, params, ret });
        }
        self.vars.clear();
        self.ret = None;
        self.in_main = true;
        p.push_str("export function main(cli: Cli): Exit {\n  let out: string[] = [];\n");
        let mut body = String::new();
        let n = 6 + self.below(10);
        self.block_keep(&mut body, n);
        p.push_str(&body);
        p.push_str("  return { code: 0, stdout: `${out.join(\"\\n\")}\\n`, stderr: \"\" };\n}\n");
        p
    }

    /// `main`'s top statements, then every variable still in scope is printed.
    fn block_keep(&mut self, out: &mut String, budget: usize) {
        let mut inner = String::new();
        let mark = self.vars.len();
        // the same as `block`, but the variables stay to be printed at the end
        for _ in 0..budget {
            let before = self.vars.len();
            let mut one = String::new();
            self.block_one(&mut one);
            inner.push_str(&one);
            debug_assert!(self.vars.len() >= before);
        }
        out.push_str(&inner);
        let shown: Vec<String> = self.vars[mark..].iter().map(|v| Self::show(v.ty, &v.name)).collect();
        if !shown.is_empty() {
            let _ = writeln!(out, "  out = [...out, `{}`];", shown.join(" "));
        }
    }

    /// One top-level statement of `main` whose declarations stay in scope.
    fn block_one(&mut self, out: &mut String) {
        // `block` drops its own declarations; declare one more at the top that stays
        self.block(out, 1, 1, 2);
        if self.chance(50) {
            let ty = self.pick_ty();
            let e = self.expr(ty, 2);
            let name = self.name("t");
            let mutable = self.chance(60);
            let kw = if mutable { "let" } else { "const" };
            let _ = writeln!(out, "  {kw} {name}: {} = {e};", ty.ts());
            self.vars.push(Var { name, ty, mutable });
        }
    }
}

/// Types and functions every program has (marmot and TS alike).
const FIXED: &str = r#"type R = { n: int; s: string; xs: int[] };
type Shape = { kind: "dot"; r: R } | { kind: "pair"; a: R; b: int[] };

class C {
  constructor(readonly n: int, readonly tags: string[]) {}
  add(k: int): C {
    return new C((this.n + k) % 1000, [...this.tags, `${k}`]);
  }
  label(): string {
    return `${this.n}:${this.tags.join("|")}`;
  }
}

function dot(r: R): Shape {
  return { kind: "dot", r };
}

function pair(a: R, b: int[]): Shape {
  return { kind: "pair", a, b };
}

function grow(s: Shape, k: int): Shape {
  switch (s.kind) {
    case "dot":
      return pair(s.r, [k]);
    case "pair":
      return { ...s, b: [...s.b, k] };
  }
}

function shapeText(s: Shape): string {
  switch (s.kind) {
    case "dot":
      return `dot(${s.r.n})`;
    case "pair":
      return `pair(${s.a.s},${s.b.map((x) => `${x}`).join(",")})`;
  }
}

"#;

/// The standard functions the programs use, in TypeScript (run by Bun).
const PRELUDE: &str = r#"type int = number;
type Option<T> = { kind: "some"; value: T } | { kind: "none" };
type Cli = { args: string[]; flags: Map<string, string> };
type Exit = { code: int; stdout: string; stderr: string };
function some<T>(value: T): Option<T> { return { kind: "some", value }; }
function none<T>(): Option<T> { return { kind: "none" }; }
// marmot's `find` gives an Option where TS gives the value or undefined: both are accepted
function unwrapOr<T>(o: any, d: T): T {
  if (o === undefined) return d;
  if (typeof o === "object" && (o.kind === "some" || o.kind === "none") && !("n" in o)) return o.kind === "some" ? o.value : d;
  return o;
}
function range(a: number, b: number): number[] { const r: number[] = []; for (let i = a; i < b; i++) r.push(i); return r; }
function intDiv(a: number, b: number): number { return Math.trunc(a / b); }
function equals(a: any, b: any): boolean {
  if (a instanceof Map) return a.size === b.size && [...a.keys()].every((k) => b.has(k) && equals(a.get(k), b.get(k)));
  if (Array.isArray(a)) return a.length === b.length && a.every((x, i) => equals(x, b[i]));
  if (typeof a === "object") return Object.keys(a).every((k) => equals(a[k], b[k]));
  return a === b;
}
const list = { get: <T>(xs: T[], i: number): Option<T> => (i >= 0 && i < xs.length ? some(xs[i]) : none()) };
const map = {
  empty: <K, V>(): Map<K, V> => new Map(),
  set: <K, V>(m: Map<K, V>, k: K, v: V): Map<K, V> => new Map(m).set(k, v),
  get: <K, V>(m: Map<K, V>, k: K): Option<V> => (m.has(k) ? some(m.get(k) as V) : none()),
  keys: <K, V>(m: Map<K, V>): K[] => [...m.keys()],
  values: <K, V>(m: Map<K, V>): V[] => [...m.values()],
};
const str = { sliceChars: (s: string, a: number, b: number): string => [...s].slice(a, b).join("") };
"#;

fn bun() -> Option<PathBuf> {
    let probe = Command::new("bun").arg("--version").output().ok()?;
    probe.status.success().then(|| PathBuf::from("bun"))
}

/// Checks one seed; the failure, if any.
fn check(seed: u64, dir: &Path, bun: Option<&Path>) -> Option<String> {
    let src = Gen::new(seed).program();
    let ws = dir.join(format!("seed{seed}"));
    std::fs::create_dir_all(&ws).expect("folder");
    let file = ws.join("main.marmot.ts");
    std::fs::write(&file, &src).expect("write");
    let fail = |what: String| Some(format!("seed {seed}: {what}\nprogram: {}", file.display()));
    let build = Command::new(env!("CARGO_BIN_EXE_marmot"))
        .arg("build")
        .arg(&file)
        .arg("--out")
        .arg(&ws)
        .output()
        .expect("marmot");
    if !build.status.success() {
        return fail(format!("build failed:\n{}", String::from_utf8_lossy(&build.stderr)));
    }
    let exe = PathBuf::from(String::from_utf8_lossy(&build.stdout).trim());
    let mut outs = Vec::new();
    for rc in [false, true] {
        let mut cmd = Command::new(&exe);
        cmd.current_dir(&ws).env("MARMOT_LEAK_CHECK", "1");
        if rc {
            cmd.env("MARMOT_RC_CHECK", "1");
        }
        let res = cmd.output().expect("runs");
        let err = String::from_utf8_lossy(&res.stderr).to_string();
        if res.status.code() != Some(0) || !err.starts_with("marmot: live objects: 0\n") {
            return fail(format!("run (check mode {rc}): code {:?}\nstderr: {err}", res.status.code()));
        }
        outs.push(String::from_utf8_lossy(&res.stdout).to_string());
    }
    if outs[0] != outs[1] {
        return fail(format!("check mode changed the output:\n{}\n---\n{}", outs[0], outs[1]));
    }
    if let Some(bun) = bun {
        let ts = ws.join("main.ts");
        let body = format!(
            "{PRELUDE}{src}\nconst exit = main({{ args: [], flags: new Map() }});\nprocess.stdout.write(exit.stdout);\n"
        );
        std::fs::write(&ts, body).expect("write ts");
        let res = Command::new(bun).arg(&ts).current_dir(&ws).output().expect("bun");
        let js = String::from_utf8_lossy(&res.stdout).to_string();
        if !res.status.success() {
            return fail(format!("bun failed: {}", String::from_utf8_lossy(&res.stderr)));
        }
        if js != outs[0] {
            let first = js.lines().zip(outs[0].lines()).position(|(a, b)| a != b);
            return fail(format!("differs from TS at line {first:?}:\nnative:\n{}\nTS:\n{js}", outs[0]));
        }
    }
    let _ = std::fs::remove_dir_all(&ws);
    None
}

#[test]
fn random_programs_are_memory_safe_and_match_ts() {
    let count: u64 = std::env::var("MARMOT_RANDOM_PROGRAMS").ok().and_then(|n| n.parse().ok()).unwrap_or(16);
    let start: u64 = std::env::var("MARMOT_RANDOM_SEED").ok().and_then(|n| n.parse().ok()).unwrap_or(1);
    let dir = std::env::temp_dir().join(format!("marmot-random-{}", std::process::id()));
    let bun = bun();
    let seeds: Vec<u64> = (start..start + count).collect();
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8);
    let fails: Vec<String> = std::thread::scope(|s| {
        let handles: Vec<_> = seeds
            .chunks(seeds.len().div_ceil(threads).max(1))
            .map(|chunk| {
                let (dir, bun) = (&dir, bun.as_deref());
                s.spawn(move || chunk.iter().filter_map(|seed| check(*seed, dir, bun)).collect::<Vec<_>>())
            })
            .collect();
        handles.into_iter().flat_map(|h| h.join().expect("no panic")).collect()
    });
    assert!(fails.is_empty(), "{} of {count} failed:\n{}", fails.len(), fails.join("\n\n"));
    let _ = std::fs::remove_dir_all(&dir);
}
