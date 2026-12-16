//! Marmot IR: the compiler's small internal representation. Every node carries a source span.
//! The type checker fills `Expr::ty` and resolves calls in place; the TS backend reads the result.

use crate::diag::Span;
use crate::json::{Json, JsonObj};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Cap {
    Fs,
    Db,
    Net,
    Rand,
    Clock,
    Log,
    Ffi,
    Env,
    Proc,
    Io,
}

impl Cap {
    pub const ALL: [Cap; 10] =
        [Cap::Clock, Cap::Db, Cap::Env, Cap::Ffi, Cap::Fs, Cap::Io, Cap::Log, Cap::Net, Cap::Proc, Cap::Rand];
    pub fn name(self) -> &'static str {
        match self {
            Cap::Fs => "Fs",
            Cap::Io => "Io",
            Cap::Db => "Db",
            Cap::Net => "Net",
            Cap::Rand => "Rand",
            Cap::Clock => "Clock",
            Cap::Log => "Log",
            Cap::Ffi => "Ffi",
            Cap::Env => "Env",
            Cap::Proc => "Proc",
        }
    }
    pub fn from_name(s: &str) -> Option<Cap> {
        Cap::ALL.into_iter().find(|c| c.name() == s)
    }
}

/// The element type of a TS typed array (`Int32Array` …). `BigInt64Array` and
/// `BigUint64Array` are not here: there is no `bigint`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TaKind {
    Int8,
    Uint8,
    Uint8Clamped,
    Int16,
    Uint16,
    Int32,
    Uint32,
    Float32,
    Float64,
}

impl TaKind {
    pub const ALL: [TaKind; 9] = [
        TaKind::Int8,
        TaKind::Uint8,
        TaKind::Uint8Clamped,
        TaKind::Int16,
        TaKind::Uint16,
        TaKind::Int32,
        TaKind::Uint32,
        TaKind::Float32,
        TaKind::Float64,
    ];
    /// The TS constructor name (`Int32Array`).
    pub fn name(self) -> &'static str {
        match self {
            TaKind::Int8 => "Int8Array",
            TaKind::Uint8 => "Uint8Array",
            TaKind::Uint8Clamped => "Uint8ClampedArray",
            TaKind::Int16 => "Int16Array",
            TaKind::Uint16 => "Uint16Array",
            TaKind::Int32 => "Int32Array",
            TaKind::Uint32 => "Uint32Array",
            TaKind::Float32 => "Float32Array",
            TaKind::Float64 => "Float64Array",
        }
    }
    pub fn from_name(s: &str) -> Option<TaKind> {
        TaKind::ALL.into_iter().find(|k| k.name() == s)
    }
    /// The runtime's number for the kind (its position in `ALL`).
    pub fn code(self) -> i64 {
        TaKind::ALL.iter().position(|k| *k == self).unwrap_or(0) as i64
    }
    pub fn is_float(self) -> bool {
        matches!(self, TaKind::Float32 | TaKind::Float64)
    }
    /// Bytes per element (TS `BYTES_PER_ELEMENT`).
    pub fn size(self) -> i64 {
        match self {
            TaKind::Int8 | TaKind::Uint8 | TaKind::Uint8Clamped => 1,
            TaKind::Int16 | TaKind::Uint16 => 2,
            TaKind::Int32 | TaKind::Uint32 | TaKind::Float32 => 4,
            TaKind::Float64 => 8,
        }
    }
    /// What reading an element gives: every integer kind holds only exact integers (`int`).
    pub fn elem(self) -> Ty {
        if self.is_float() {
            Ty::Float
        } else {
            Ty::Int
        }
    }
}

/// The std collections of marmot (`docs/builtins/collections.md`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollKind {
    /// `VecDeque<T>`: a double-ended queue.
    Deque,
    /// `BinaryHeap<T>`: a priority queue, the largest key first.
    Heap,
    /// `BTreeMap<K, V>`: a map in key order.
    Sorted,
    /// `JsonLines<T>`: a lazy reader of JSON lines (a handle, not a value).
    Lines,
}

impl CollKind {
    pub fn name(self) -> &'static str {
        match self {
            CollKind::Deque => "VecDeque",
            CollKind::Heap => "BinaryHeap",
            CollKind::Sorted => "BTreeMap",
            CollKind::Lines => "JsonLines",
        }
    }
    pub fn from_name(n: &str) -> Option<CollKind> {
        [CollKind::Deque, CollKind::Heap, CollKind::Sorted, CollKind::Lines].into_iter().find(|k| k.name() == n)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Ty {
    Int,
    Float,
    Decimal,
    Bool,
    Str,
    StrLit(String),
    Array(Box<Ty>),
    Map(Box<Ty>, Box<Ty>),
    /// Fields sorted by name.
    Record(Vec<(String, Ty)>),
    Union(Vec<Ty>),
    /// A user or std type alias, resolved by the checker.
    Named(String),
    /// A generic user alias applied to type arguments: `Box<int>`.
    App(String, Vec<Ty>),
    /// A type parameter of the enclosing generic function or alias: `T` in `function f<T>`.
    Param(String),
    /// TS `T | undefined` (a missing value from `m.get(k)`, `xs.find(…)`, `a?: T`, `?.`).
    Option(Box<Ty>),
    /// TS `T | null`: the same value as an `Option` (`null` is `none`), kept apart so that
    /// `=== null` and `=== undefined` give what TS gives.
    Null(Box<Ty>),
    Result(Box<Ty>, Box<Ty>),
    Fn(Vec<Ty>, Box<Ty>),
    Cap(Cap),
    Regex,
    /// A buffered file writer (`fs.createWriter`): a number in the runtime's list of open
    /// writers; made only by the runtime, never part of data.
    Writer,
    /// A bit set (`BitSet`, a marmot extra): a fixed number of bits packed in 64-bit words.
    BitSet,
    /// A std collection with up to two type arguments (`VecDeque<T>`, `BinaryHeap<T>`,
    /// `BTreeMap<K, V>`, and the reader `JsonLines<T>`); unused arguments are `Never`.
    Coll(CollKind, Box<Ty>, Box<Ty>),
    /// `new TextEncoder()`: a number with no state (the runtime's `text.rs`).
    TextEncoder,
    /// `new TextDecoder()`: a number, 1 when made with `{ ignoreBOM: true }`.
    TextDecoder,
    /// A TS typed array (`Float64Array` …): fixed length, packed elements of one kind.
    Typed(TaKind),
    Table(Box<Ty>),
    /// A worker thread taking messages `In` and sending `Out` (`new Worker`); made only by the
    /// runtime, so it cannot be forged.
    Worker(Box<Ty>, Box<Ty>),
    /// `DedicatedWorkerGlobalScope<Out>`: inside a worker, `self` (`self.postMessage(out)`,
    /// `self.close()`); given only to a worker module's `onmessage`.
    WorkerScope(Box<Ty>),
    /// Inference variable (std signatures only).
    Var(u32),
    Never,
    /// Error recovery: already reported.
    Unknown,
}

impl Ty {
    /// TS `void`: the type of a function that returns nothing. It is `undefined` (an
    /// `Option` that is never present), so `return;` returns `undefined`, as in TS.
    pub fn void() -> Ty {
        Ty::Option(Box::new(Ty::Never))
    }
    pub fn is_void(&self) -> bool {
        matches!(self, Ty::Option(t) if **t == Ty::Never)
    }
    pub fn record(mut fields: Vec<(String, Ty)>) -> Ty {
        fields.sort_by(|a, b| a.0.cmp(&b.0));
        Ty::Record(fields)
    }
    /// A tuple `[A, B]`: a record with fields `0`, `1` ….
    pub fn tuple(items: Vec<Ty>) -> Ty {
        Ty::record(items.into_iter().enumerate().map(|(i, t)| (i.to_string(), t)).collect())
    }
    /// The element types of a tuple record, in order.
    pub fn tuple_items(&self) -> Option<Vec<&Ty>> {
        let Ty::Record(fs) = self else { return None };
        let mut out: Vec<Option<&Ty>> = vec![None; fs.len()];
        for (n, t) in fs {
            let i: usize = n.parse().ok().filter(|_| !n.starts_with('0') || n == "0")?;
            *out.get_mut(i)? = Some(t);
        }
        if fs.is_empty() {
            return None;
        }
        out.into_iter().collect()
    }
    pub fn lit(s: &str) -> Ty {
        Ty::StrLit(s.to_string())
    }
    /// A tensor dimension known at compile time (`784` in `Tensor<[784, N]>`): a string
    /// literal type with a prefix no source text can write, so it never meets a real string.
    pub fn dim(n: u64) -> Ty {
        Ty::StrLit(format!("{DIM}{n}"))
    }
    /// A tensor dimension only known at run time (`number` in `Tensor<[number, 784]>`).
    pub fn any_dim() -> Ty {
        Ty::StrLit(format!("{DIM}?"))
    }
    pub fn is_dim(&self) -> bool {
        matches!(self, Ty::StrLit(s) if s.starts_with(DIM))
    }
    pub fn is_any_dim(&self) -> bool {
        matches!(self, Ty::StrLit(s) if s.strip_prefix(DIM) == Some("?"))
    }
    pub fn arr(t: Ty) -> Ty {
        Ty::Array(Box::new(t))
    }
    pub fn opt(t: Ty) -> Ty {
        Ty::Option(Box::new(t))
    }
    pub fn res(t: Ty, e: Ty) -> Ty {
        Ty::Result(Box::new(t), Box::new(e))
    }
    pub fn map(k: Ty, v: Ty) -> Ty {
        Ty::Map(Box::new(k), Box::new(v))
    }
    pub fn named(s: &str) -> Ty {
        Ty::Named(s.to_string())
    }
    pub fn fun(params: Vec<Ty>, ret: Ty) -> Ty {
        Ty::Fn(params, Box::new(ret))
    }
    pub fn union(items: Vec<Ty>) -> Ty {
        let mut flat: Vec<Ty> = Vec::new();
        for t in items {
            match t {
                Ty::Union(inner) => {
                    for i in inner {
                        if !flat.contains(&i) {
                            flat.push(i);
                        }
                    }
                }
                Ty::Never => {}
                t => {
                    if !flat.contains(&t) {
                        flat.push(t);
                    }
                }
            }
        }
        match flat.len() {
            0 => Ty::Never,
            1 => flat.pop().unwrap_or(Ty::Never),
            _ => Ty::Union(flat),
        }
    }

    /// Human-readable (TS-like) spelling for diagnostics.
    pub fn show(&self) -> String {
        match self {
            Ty::Int => "int".into(),
            Ty::Float => "float".into(),
            Ty::Decimal => "decimal".into(),
            Ty::Bool => "boolean".into(),
            Ty::Str => "string".into(),
            Ty::StrLit(s) => match s.strip_prefix(DIM) {
                Some("?") => "number".into(),
                Some(n) => n.into(),
                None => crate::json::quote(s),
            },
            Ty::Array(t) => match **t {
                Ty::Union(_) | Ty::Fn(..) => format!("({})[]", t.show()),
                _ => format!("{}[]", t.show()),
            },
            // a Set is a Map with no values (`never` cannot be written, so no Map is shown as one)
            Ty::Map(k, v) if **v == Ty::Never => format!("Set<{}>", k.show()),
            Ty::Map(k, v) => format!("Map<{}, {}>", k.show(), v.show()),
            Ty::Record(fs) => {
                if fs.is_empty() {
                    return "{}".into();
                }
                if let Some(items) = self.tuple_items() {
                    let inner: Vec<String> = items.iter().map(|t| t.show()).collect();
                    return format!("[{}]", inner.join(", "));
                }
                let inner: Vec<String> = fs.iter().map(|(n, t)| format!("{n}: {}", t.show())).collect();
                format!("{{ {} }}", inner.join("; "))
            }
            Ty::Union(ts) => ts.iter().map(|t| t.show()).collect::<Vec<_>>().join(" | "),
            Ty::Named(n) | Ty::Param(n) => local_name(n).to_string(),
            Ty::App(n, args) => {
                format!("{}<{}>", local_name(n), args.iter().map(|a| a.show()).collect::<Vec<_>>().join(", "))
            }
            Ty::Option(t) if **t == Ty::Never => "void".into(),
            Ty::Option(t) => format!("Option<{}>", t.show()),
            Ty::Null(t) => match **t {
                Ty::Union(_) | Ty::Fn(..) => format!("({}) | null", t.show()),
                _ => format!("{} | null", t.show()),
            },
            Ty::Result(t, e) => format!("Result<{}, {}>", t.show(), e.show()),
            Ty::Fn(ps, r) => {
                let ps: Vec<String> = ps.iter().enumerate().map(|(i, p)| format!("a{i}: {}", p.show())).collect();
                format!("({}) => {}", ps.join(", "), r.show())
            }
            Ty::Cap(c) => c.name().into(),
            Ty::Regex => "RegExp".into(),
            Ty::Writer => "BufWriter".into(),
            Ty::BitSet => "BitSet".into(),
            Ty::Coll(k, a, b) => match k {
                CollKind::Sorted => format!("{}<{}, {}>", k.name(), a.show(), b.show()),
                _ => format!("{}<{}>", k.name(), a.show()),
            },
            Ty::TextEncoder => "TextEncoder".into(),
            Ty::TextDecoder => "TextDecoder".into(),
            Ty::Typed(k) => k.name().into(),
            Ty::Table(t) => format!("Table<{}>", t.show()),
            Ty::Worker(a, b) => format!("Worker<{}, {}>", a.show(), b.show()),
            Ty::WorkerScope(a) => format!("DedicatedWorkerGlobalScope<{}>", a.show()),
            Ty::Var(i) => format!("T{i}"),
            Ty::Never => "never".into(),
            Ty::Unknown => "?".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Module {
    pub file: String,
    pub imports: Vec<Import>,
    pub items: Vec<Item>,
}

/// `import { a, b } from "./other.marmot.ts";`, or (`worker`) the module a `new Worker` runs.
#[derive(Clone, Debug, PartialEq)]
pub struct Import {
    pub names: Vec<(String, Span)>,
    pub from: String,
    pub span: Span,
    pub worker: bool,
}

/// TS's `MessageEvent<T>` as marmot keeps it: `{ data: T; type: "message" }`.
pub fn message_event(data: Ty) -> Ty {
    Ty::record(vec![("data".into(), data), ("type".into(), Ty::lit("message"))])
}

/// TS's `ErrorEvent` (a worker's error, as the parent receives it).
pub fn error_event() -> Ty {
    Ty::record(vec![
        ("colno".into(), Ty::Int),
        ("filename".into(), Ty::Str),
        ("lineno".into(), Ty::Int),
        ("message".into(), Ty::Str),
        ("type".into(), Ty::lit("error")),
    ])
}

/// What `w.receive()` gives for a worker sending `out` (without the `undefined`).
pub fn worker_events(out: &Ty) -> Ty {
    if *out == Ty::Never {
        error_event()
    } else {
        Ty::union(vec![message_event(out.clone()), error_event()])
    }
}

/// Separates a module id from a top-level name in qualified names (`lib/a.marmot.ts#Line`).
pub const QUAL: char = '#';

/// The name as written in source: `lib/a.marmot.ts#Line` → `Line`.
pub fn local_name(q: &str) -> &str {
    q.rsplit(QUAL).next().unwrap_or(q)
}

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Type(TypeDef),
    Fn(FnDef),
    Const(ConstDef),
}

#[derive(Clone, Debug, PartialEq)]
pub struct TypeDef {
    pub name: String,
    /// Type parameters (`type Box<T> = ...`).
    pub params: Vec<String>,
    pub exported: bool,
    pub ty: Ty,
    /// From a `class`: its fields as a record type. Values of the type come only from
    /// `new Name(…)` (the constructor function `Name.new`); methods are functions `Name.m`
    /// taking `this` first. `implements` lists the types the class must fit.
    pub class: Option<ClassInfo>,
    /// From `interface A extends B, C`: their fields are A's too (the checker merges them).
    pub extends: Vec<(Ty, Span)>,
    /// From `enum E { A = "a", B = "b" }` / `enum E { A, B }`: each member's value (a string
    /// or int literal). `E.A` is that value, of type `E`.
    pub members: Vec<(String, Expr)>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ClassInfo {
    pub implements: Vec<(Ty, Span)>,
    /// `class X extends P`: P (`Error` or a class extending it). The constructor starts with
    /// `const #super = #super(…)` (`#super.default` when it has no constructor), and its
    /// result record lists only X's own fields and the parent fields it sets; `errors::prepare`
    /// completes it.
    pub parent: Option<(Ty, Span)>,
}

/// Name of a class's constructor function and methods: `Point.new`, `Point.norm`.
/// `.` cannot appear in a source identifier, so these never clash with user names.
/// Marks a string literal type as a tensor dimension (see `Ty::dim`).
pub const DIM: &str = "\u{1}";

pub fn member_name(class: &str, member: &str) -> String {
    format!("{class}.{member}")
}

#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    pub name: String,
    pub ty: Ty,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FnDef {
    pub name: String,
    /// Type parameters (`function first<T>(...)`).
    pub tparams: Vec<String>,
    pub exported: bool,
    pub params: Vec<Param>,
    pub ret: Ty,
    pub body: Block,
    /// `declare function name(ffi: Ffi, …): T;` — the C function `name` (no body).
    pub external: bool,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ConstDef {
    pub name: String,
    pub exported: bool,
    pub ty: Option<Ty>,
    pub value: Expr,
    pub span: Span,
}

pub type Block = Vec<Stmt>;

#[derive(Clone, Debug, PartialEq)]
pub struct Stmt {
    pub kind: StmtKind,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ForPat {
    One(String),
    /// `[k, v]` over a Map.
    Pair(String, String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Case {
    /// String labels sharing this body (`case "a": case "b":`).
    pub labels: Vec<(String, Span)>,
    pub body: Block,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub enum StmtKind {
    /// `ty` is the annotation from source; the checker replaces it with the final type.
    Let {
        name: String,
        rebindable: bool,
        ty: Option<Ty>,
        value: Expr,
    },
    Assign {
        name: String,
        value: Expr,
        /// Made from a change in place (`xs.push(x)`, `p.f = v`, `m.set(k, v)` …): the variable
        /// gets the changed value, nobody else sees it (value semantics; see `mutation.rs`).
        mutation: bool,
    },
    If {
        cond: Expr,
        then: Block,
        els: Option<Block>,
    },
    Switch {
        on: Expr,
        cases: Vec<Case>,
        default: Option<Block>,
    },
    ForOf {
        pat: ForPat,
        iter: Expr,
        body: Block,
    },
    /// Counted loop `for (let i = start; i < end; i++)`.
    ForRange {
        var: String,
        start: Expr,
        end: Expr,
        body: Block,
    },
    /// `while (cond) body`, or `do body while (cond)` when `do_while`. The body's first
    /// statement may be `decreases(measure);` (a note for the termination check, `loops.rs`).
    While {
        cond: Expr,
        body: Block,
        do_while: bool,
    },
    Return(Expr),
    Break,
    Continue,
    Expr(Expr),
    /// `throw value;` (an `Error` value; see `errors.rs`).
    Throw(Expr),
    /// `try { body } catch (name) { handler } finally { last }` (at least one of the two).
    Try {
        body: Block,
        catch: Option<CatchClause>,
        finally: Option<Block>,
    },
}

/// `catch (name) { body }`; `catch { … }` binds a hidden name.
#[derive(Clone, Debug, PartialEq)]
pub struct CatchClause {
    pub name: String,
    pub body: Block,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
    And,
    Or,
}

impl BinOp {
    pub fn text(self) -> &'static str {
        match self {
            BinOp::Add => "+",
            BinOp::Sub => "-",
            BinOp::Mul => "*",
            BinOp::Div => "/",
            BinOp::Rem => "%",
            BinOp::Lt => "<",
            BinOp::Le => "<=",
            BinOp::Gt => ">",
            BinOp::Ge => ">=",
            BinOp::Eq => "===",
            BinOp::Ne => "!==",
            BinOp::And => "&&",
            BinOp::Or => "||",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Not,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RecField {
    Field(String, Expr),
    Spread(Expr),
}

#[derive(Clone, Debug, PartialEq)]
pub enum ArrElem {
    Item(Expr),
    Spread(Expr),
}

#[derive(Clone, Debug, PartialEq)]
pub enum LambdaBody {
    Expr(Box<Expr>),
    Block(Block),
}

#[derive(Clone, Debug, PartialEq)]
pub struct LambdaParam {
    pub name: String,
    pub ty: Option<Ty>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ExprKind {
    Int(i64),
    Float(f64),
    Str(String),
    Bool(bool),
    Regex {
        pattern: String,
        /// `"g"` or empty (the only flag marmot accepts, and only for `replace`/`replaceAll`).
        flags: String,
    },
    Template {
        quasis: Vec<String>,
        exprs: Vec<Expr>,
    },
    Var(String),
    Field(Box<Expr>, String),
    Index(Box<Expr>, Box<Expr>),
    /// Call of a plain name: user function or std global (`some`, `toInt`, ...).
    Call {
        name: String,
        args: Vec<Expr>,
        /// Type arguments: written in source, or filled in by the checker for generic calls.
        targs: Vec<Ty>,
    },
    /// `recv.name(args)`; the checker rewrites namespace calls (`str.charCount(x)`) into `StdCall`.
    Method {
        recv: Box<Expr>,
        name: String,
        args: Vec<Expr>,
        targs: Vec<Ty>,
    },
    /// Resolved std namespace call, e.g. `str.charCount`.
    StdCall {
        name: String,
        args: Vec<Expr>,
        targs: Vec<Ty>,
    },
    Record(Vec<RecField>),
    Array(Vec<ArrElem>),
    Binary(BinOp, Box<Expr>, Box<Expr>),
    Unary(UnOp, Box<Expr>),
    Cond(Box<Expr>, Box<Expr>, Box<Expr>),
    Lambda {
        params: Vec<LambdaParam>,
        ret: Option<Ty>,
        body: LambdaBody,
    },
    /// A call of a function value: `f(x)` on a local, `r.f(x)` on a field, `g()(x)`.
    Apply {
        callee: Box<Expr>,
        args: Vec<Expr>,
    },
    /// An arrow function used as a value (a closure), made by the checker from a `Lambda`:
    /// `captures` are the enclosing function's locals it reads (with their types there);
    /// `self_name` is the `const` it is bound to when its body calls itself.
    FnValue {
        lambda: Box<Expr>,
        captures: Vec<(String, Ty)>,
        self_name: Option<String>,
    },
    /// After `closures::lift`: the closure of top-level function `func` (its first parameters
    /// are the captured values, evaluated here) with the enclosing function's type parameters.
    Closure {
        func: String,
        captures: Vec<Expr>,
        targs: Vec<Ty>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
    pub ty: Ty,
}

impl Expr {
    pub fn new(kind: ExprKind, span: Span) -> Self {
        Expr { kind, span, ty: Ty::Unknown }
    }
}

// ---------- JSON dump (`marmot ir`) ----------

fn span_json(s: Span) -> Json {
    Json::Arr(vec![Json::Int(s.start as i64), Json::Int(s.end as i64)])
}

pub fn ty_json(t: &Ty) -> Json {
    Json::Str(t.show())
}

impl Module {
    pub fn to_json(&self) -> Json {
        let mut o = JsonObj::new();
        o.str("marmot_ir", "0.2");
        o.str("file", &self.file);
        let imports = self
            .imports
            .iter()
            .map(|i| {
                let mut io = JsonObj::new();
                io.str("from", &i.from);
                io.put("names", Json::Arr(i.names.iter().map(|(n, _)| Json::Str(n.clone())).collect()));
                io.put("span", span_json(i.span));
                if i.worker {
                    io.bool("worker", true);
                }
                io.build()
            })
            .collect();
        o.put("imports", Json::Arr(imports));
        o.put("items", Json::Arr(self.items.iter().map(item_json).collect()));
        o.build()
    }
}

fn item_json(it: &Item) -> Json {
    let mut o = JsonObj::new();
    match it {
        Item::Type(t) => {
            o.str("item", "type").str("name", &t.name).bool("exported", t.exported);
            if !t.params.is_empty() {
                o.put("tparams", Json::Arr(t.params.iter().map(|p| Json::Str(p.clone())).collect()));
            }
            o.put("ty", ty_json(&t.ty));
            if let Some(c) = &t.class {
                let imp = c.implements.iter().map(|(t, _)| ty_json(t)).collect();
                o.put("class", Json::Arr(imp));
            }
            o.put("span", span_json(t.span));
        }
        Item::Fn(f) => {
            o.str("item", "fn").str("name", &f.name).bool("exported", f.exported);
            if !f.tparams.is_empty() {
                o.put("tparams", Json::Arr(f.tparams.iter().map(|p| Json::Str(p.clone())).collect()));
            }
            let ps = f
                .params
                .iter()
                .map(|p| {
                    let mut po = JsonObj::new();
                    po.str("name", &p.name).put("ty", ty_json(&p.ty));
                    po.build()
                })
                .collect();
            o.put("params", Json::Arr(ps)).put("ret", ty_json(&f.ret));
            o.put("body", block_json(&f.body)).put("span", span_json(f.span));
        }
        Item::Const(c) => {
            o.str("item", "const").str("name", &c.name).bool("exported", c.exported);
            if let Some(t) = &c.ty {
                o.put("ty", ty_json(t));
            }
            o.put("value", expr_json(&c.value)).put("span", span_json(c.span));
        }
    }
    o.build()
}

fn block_json(b: &Block) -> Json {
    Json::Arr(b.iter().map(stmt_json).collect())
}

fn stmt_json(s: &Stmt) -> Json {
    let mut o = JsonObj::new();
    match &s.kind {
        StmtKind::Let { name, rebindable, ty, value } => {
            o.str("stmt", "let").str("name", name).bool("rebindable", *rebindable);
            if let Some(t) = ty {
                o.put("ty", ty_json(t));
            }
            o.put("value", expr_json(value));
        }
        StmtKind::Assign { name, value, mutation } => {
            o.str("stmt", "assign").str("name", name).put("value", expr_json(value));
            if *mutation {
                o.bool("mutation", true);
            }
        }
        StmtKind::If { cond, then, els } => {
            o.str("stmt", "if").put("cond", expr_json(cond)).put("then", block_json(then));
            if let Some(e) = els {
                o.put("else", block_json(e));
            }
        }
        StmtKind::Switch { on, cases, default } => {
            o.str("stmt", "switch").put("on", expr_json(on));
            let cs = cases
                .iter()
                .map(|c| {
                    let mut co = JsonObj::new();
                    co.put("labels", Json::Arr(c.labels.iter().map(|(l, _)| Json::Str(l.clone())).collect()));
                    co.put("body", block_json(&c.body));
                    co.build()
                })
                .collect();
            o.put("cases", Json::Arr(cs));
            if let Some(d) = default {
                o.put("default", block_json(d));
            }
        }
        StmtKind::ForOf { pat, iter, body } => {
            o.str("stmt", "for_of");
            match pat {
                ForPat::One(n) => o.put("var", Json::Str(n.clone())),
                ForPat::Pair(k, v) => o.put("var", Json::Arr(vec![Json::Str(k.clone()), Json::Str(v.clone())])),
            };
            o.put("iter", expr_json(iter)).put("body", block_json(body));
        }
        StmtKind::ForRange { var, start, end, body } => {
            o.str("stmt", "for_range").str("var", var);
            o.put("start", expr_json(start)).put("end", expr_json(end)).put("body", block_json(body));
        }
        StmtKind::While { cond, body, do_while } => {
            o.str("stmt", if *do_while { "do_while" } else { "while" });
            o.put("cond", expr_json(cond)).put("body", block_json(body));
        }
        StmtKind::Return(e) => {
            o.str("stmt", "return").put("value", expr_json(e));
        }
        StmtKind::Break => {
            o.str("stmt", "break");
        }
        StmtKind::Continue => {
            o.str("stmt", "continue");
        }
        StmtKind::Expr(e) => {
            o.str("stmt", "expr").put("value", expr_json(e));
        }
        StmtKind::Throw(e) => {
            o.str("stmt", "throw").put("value", expr_json(e));
        }
        StmtKind::Try { body, catch, finally } => {
            o.str("stmt", "try").put("body", block_json(body));
            if let Some(c) = catch {
                o.str("catch_name", &c.name).put("catch", block_json(&c.body));
            }
            if let Some(f) = finally {
                o.put("finally", block_json(f));
            }
        }
    }
    o.put("span", span_json(s.span));
    o.build()
}

fn expr_json(e: &Expr) -> Json {
    let mut o = JsonObj::new();
    match &e.kind {
        ExprKind::Int(i) => {
            o.str("expr", "int").int("value", *i);
        }
        ExprKind::Float(f) => {
            o.str("expr", "float").put("value", Json::Float(*f));
        }
        ExprKind::Str(s) => {
            o.str("expr", "str").str("value", s);
        }
        ExprKind::Bool(b) => {
            o.str("expr", "bool").bool("value", *b);
        }
        ExprKind::Regex { pattern, flags } => {
            o.str("expr", "regex").str("pattern", pattern);
            if !flags.is_empty() {
                o.str("flags", flags);
            }
        }
        ExprKind::Template { quasis, exprs } => {
            o.str("expr", "template");
            o.put("quasis", Json::Arr(quasis.iter().map(|q| Json::Str(q.clone())).collect()));
            o.put("exprs", Json::Arr(exprs.iter().map(expr_json).collect()));
        }
        ExprKind::Var(n) => {
            o.str("expr", "var").str("name", n);
        }
        ExprKind::Field(r, f) => {
            o.str("expr", "field").put("of", expr_json(r)).str("name", f);
        }
        ExprKind::Index(r, i) => {
            o.str("expr", "index").put("of", expr_json(r)).put("index", expr_json(i));
        }
        ExprKind::Call { name, args, targs } => {
            o.str("expr", "call").str("name", name);
            o.put("args", Json::Arr(args.iter().map(expr_json).collect()));
            if !targs.is_empty() {
                o.put("targs", Json::Arr(targs.iter().map(ty_json).collect()));
            }
        }
        ExprKind::Method { recv, name, args, targs } => {
            o.str("expr", "method").put("recv", expr_json(recv)).str("name", name);
            o.put("args", Json::Arr(args.iter().map(expr_json).collect()));
            if !targs.is_empty() {
                o.put("targs", Json::Arr(targs.iter().map(ty_json).collect()));
            }
        }
        ExprKind::StdCall { name, args, targs } => {
            o.str("expr", "std_call").str("name", name);
            o.put("args", Json::Arr(args.iter().map(expr_json).collect()));
            if !targs.is_empty() {
                o.put("targs", Json::Arr(targs.iter().map(ty_json).collect()));
            }
        }
        ExprKind::Record(fs) => {
            o.str("expr", "record");
            let items = fs
                .iter()
                .map(|f| match f {
                    RecField::Field(n, v) => {
                        let mut fo = JsonObj::new();
                        fo.str("field", n).put("value", expr_json(v));
                        fo.build()
                    }
                    RecField::Spread(v) => {
                        let mut fo = JsonObj::new();
                        fo.put("spread", expr_json(v));
                        fo.build()
                    }
                })
                .collect();
            o.put("fields", Json::Arr(items));
        }
        ExprKind::Array(es) => {
            o.str("expr", "array");
            let items = es
                .iter()
                .map(|el| match el {
                    ArrElem::Item(v) => expr_json(v),
                    ArrElem::Spread(v) => {
                        let mut fo = JsonObj::new();
                        fo.put("spread", expr_json(v));
                        fo.build()
                    }
                })
                .collect();
            o.put("items", Json::Arr(items));
        }
        ExprKind::Binary(op, a, b) => {
            o.str("expr", "binary").str("op", op.text()).put("left", expr_json(a)).put("right", expr_json(b));
        }
        ExprKind::Unary(op, a) => {
            o.str("expr", "unary").str("op", if *op == UnOp::Neg { "-" } else { "!" }).put("arg", expr_json(a));
        }
        ExprKind::Cond(c, a, b) => {
            o.str("expr", "cond").put("test", expr_json(c)).put("then", expr_json(a)).put("else", expr_json(b));
        }
        ExprKind::Lambda { params, body, .. } => {
            o.str("expr", "lambda");
            o.put("params", Json::Arr(params.iter().map(|p| Json::Str(p.name.clone())).collect()));
            match body {
                LambdaBody::Expr(b) => o.put("body", expr_json(b)),
                LambdaBody::Block(b) => o.put("body", block_json(b)),
            };
        }
        ExprKind::Apply { callee, args } => {
            o.str("expr", "apply").put("callee", expr_json(callee));
            o.put("args", Json::Arr(args.iter().map(expr_json).collect()));
        }
        ExprKind::FnValue { lambda, captures, .. } => {
            o.str("expr", "fn_value").put("lambda", expr_json(lambda));
            o.put("captures", Json::Arr(captures.iter().map(|(n, _)| Json::Str(n.clone())).collect()));
        }
        ExprKind::Closure { func, captures, .. } => {
            o.str("expr", "closure").str("func", func);
            o.put("captures", Json::Arr(captures.iter().map(expr_json).collect()));
        }
    }
    o.put("ty", ty_json(&e.ty));
    o.put("span", span_json(e.span));
    o.build()
}
