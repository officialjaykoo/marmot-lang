//! Parsing (oxc) and lowering of the TS subset into Marmot IR.
//! Everything outside the subset is reported here (MARMOT-E1xx) with "TS에선 / 여기선 / 고치기".

use oxc_allocator::Allocator;
use oxc_ast::ast::{self as a, Statement};
use oxc_parser::Parser;
use oxc_span::{GetSpan, SourceType};
use oxc_syntax::operator::{AssignmentOperator, BinaryOperator, LogicalOperator, UnaryOperator, UpdateOperator};

use crate::diag::{Diagnostic, Edit, Span};
use crate::ir::*;

/// Names that are TS/JS globals. They cannot be used or declared; each has its own advice.
pub const FORBIDDEN_GLOBALS: &[&str] = &[
    "Array",
    "BigInt",
    "Boolean",
    "Bun",
    "Date",
    "Error",
    "Infinity",
    "JSON",
    "Math",
    "NaN",
    "Number",
    "Object",
    "Promise",
    "Proxy",
    "Reflect",
    "RegExp",
    "String",
    "Symbol",
    "clearTimeout",
    "console",
    "fetch",
    "globalThis",
    "isFinite",
    "isNaN",
    "parseFloat",
    "parseInt",
    "process",
    "require",
    "setInterval",
    "setTimeout",
    "undefined",
    "window",
];

pub fn global_diag(name: &str, span: Span) -> Diagnostic {
    match name {
        "undefined" => Diagnostic::new("MARMOT-E101", span, "이 언어에는 undefined가 없습니다")
            .ts("값이 없으면 undefined를 씁니다.")
            .hint("없을 수 있는 값은 Option<T>입니다.")
            .fix("none()  또는  some(값)"),
        "console" | "process" | "fetch" | "Bun" | "require" | "globalThis" | "window" | "setTimeout"
        | "setInterval" | "clearTimeout" | "Date" => Diagnostic::new(
            "MARMOT-E300",
            span,
            format!("전역 I/O `{name}`는 없습니다"),
        )
        .ts("console·process·fetch·Date 같은 전역으로 바깥과 주고받습니다.")
        .hint("부작용은 함수가 받은 능력 매개변수로만 합니다 (fs: Fs, db: Db, net: Net, clock: Clock, rand: Rand, log: Log). 출력은 main이 돌려주는 Exit의 stdout, 로그는 log.info(\"...\")·log.warn·log.error(stderr)입니다.")
        .fix("function main(cli: Cli, fs: Fs): Exit { ... return { code: 0, stdout: \"...\\n\", stderr: \"\" }; }"),
        "parseInt" | "parseFloat" | "Number" | "isNaN" | "isFinite" | "NaN" | "Infinity" => {
            Diagnostic::new("MARMOT-E108", span, format!("TS 전역 `{name}`는 없습니다"))
                .ts("parseInt는 실패하면 NaN을 돌려줍니다.")
                .hint("toInt(s)는 Option<int>를 돌려줍니다. 정수→실수는 toFloat(n), 실수→정수는 floatToInt(x).")
                .fix("const n = toInt(text);  if (n.kind === \"none\") { ... }")
        }
        "JSON" => Diagnostic::new("MARMOT-E108", span, "TS 전역 `JSON`은 없습니다")
            .ts("JSON.parse는 실패하면 예외를 던집니다.")
            .hint("json.parse(text)는 Result<Json, string>, json.stringify(v)는 Json을 글로 바꿉니다. 레코드는 json.encode(값)으로 Json이 됩니다.")
            .fix("const parsed = json.parse(text);  if (parsed.kind === \"err\") { ... }"),
        "Math" => Diagnostic::new("MARMOT-E108", span, "`Math`는 값이 아니라 이름공간입니다")
            .ts("Math를 변수에 담거나 넘길 수 있습니다.")
            .hint("Math.max(a, b)·Math.PI처럼 바로 부릅니다. 난수는 rand: Rand 능력으로만 얻습니다.")
            .fix("const bigger = Math.max(a, b);"),
        "String" | "Boolean" | "Symbol" | "BigInt" | "Object" | "Array" | "RegExp" => {
            Diagnostic::new("MARMOT-E108", span, format!("TS 전역 `{name}`는 없습니다"))
                .ts("String(x), Object.keys(o), Array.from(...) 같은 전역 도우미를 씁니다.")
                .hint("글로 바꾸기는 템플릿 `${x}`, 사전 키는 map.keys(m), 정수 목록은 range(a, b)입니다.")
                .fix("const text = `${count}`;")
        }
        "Promise" => Diagnostic::new("MARMOT-E109", span, "Promise는 없습니다")
            .ts("비동기 작업은 Promise와 async/await로 씁니다.")
            .hint("I/O는 동기처럼 씁니다. 능력 메서드가 바로 값을 돌려줍니다.")
            .fix("const text = fs.readText(path);"),
        _ => Diagnostic::new("MARMOT-E103", span, format!("`{name}`는 없습니다"))
            .ts("Error·Proxy·Reflect 같은 객체를 씁니다.")
            .hint("오류는 Result<T, E>의 err(...)로 돌려줍니다.")
            .fix("return err(\"NOT_FOUND\");"),
    }
}

pub struct Lowered {
    pub module: Module,
    pub diags: Vec<Diagnostic>,
}

pub fn parse_and_lower(file: &str, src: &str) -> Lowered {
    let alloc = Allocator::default();
    let ret = Parser::new(&alloc, src, SourceType::ts()).parse();
    let mut l = Lower { src, diags: Vec::new(), tparams: Vec::new(), this: This::Outside, param_props: false };
    if ret.fatal_error || !ret.diagnostics.is_empty() {
        for d in ret.diagnostics.iter() {
            let span = d.labels.first().map(|lab| sp(lab.span())).unwrap_or_default();
            l.diags.push(
                Diagnostic::new("MARMOT-E199", span, format!("TS 문법 오류: {}", d.message))
                    .hint("파일은 TypeScript 문법이어야 합니다."),
            );
        }
        return Lowered {
            module: Module { file: file.to_string(), imports: Vec::new(), items: Vec::new() },
            diags: l.diags,
        };
    }
    let mut items = Vec::new();
    let mut imports = Vec::new();
    for stmt in &ret.program.body {
        if let Statement::ImportDeclaration(d) = stmt {
            if let Some(i) = l.import(d) {
                imports.push(i);
            }
            continue;
        }
        l.top(stmt, &mut items);
    }
    Lowered { module: Module { file: file.to_string(), imports, items }, diags: l.diags }
}

/// What an assignment writes to.
enum Target {
    Var(String, Span),
    /// `root.field` (root's span)
    Field(String, Span, String),
    /// `root[index]`
    Index(String, Span, Expr),
}

fn sp(s: oxc_span::Span) -> Span {
    Span::new(s.start, s.end)
}

struct Lower<'s> {
    src: &'s str,
    diags: Vec<Diagnostic>,
    /// Type parameters in scope (of the generic function or alias being lowered).
    tparams: Vec<String>,
    /// What `this` means where we are.
    this: This,
    /// Constructor parameters may be properties (`constructor(readonly x: int)`).
    param_props: bool,
}

#[derive(Clone, PartialEq)]
enum This {
    Outside,
    /// In a method: `this` is the first parameter.
    Method,
    /// In a constructor: `this.f = v;` at the top of the body sets a field once; `this.f` then
    /// reads that local value (named `this.f`). The whole `this` is not a value yet.
    Ctor {
        fields: Vec<String>,
        assigned: Vec<String>,
    },
}

fn class_diag(span: Span, msg: &str) -> Diagnostic {
    Diagnostic::new("MARMOT-E119", span, msg.to_string())
        .ts("class를 상속하고 메서드를 재정의합니다.")
        .hint("class는 필드(읽기 전용)와 메서드만 둡니다. 상속 대신 합성(다른 class를 필드로 두기)이나 판별 유니온을 씁니다.")
        .fix("class Account { constructor(readonly owner: Person, readonly balance: decimal) {} }")
}

fn unsupported(span: Span, what: &str) -> Diagnostic {
    Diagnostic::new("MARMOT-E114", span, format!("{what}은(는) 이 언어에서 쓸 수 없습니다"))
}

impl<'s> Lower<'s> {
    fn err(&mut self, d: Diagnostic) {
        self.diags.push(d);
    }

    fn text(&self, s: Span) -> &'s str {
        self.src.get(s.start as usize..s.end as usize).unwrap_or("")
    }

    fn check_binding_name(&mut self, name: &str, span: Span) {
        if FORBIDDEN_GLOBALS.contains(&name) {
            self.err(
                Diagnostic::new("MARMOT-E214", span, format!("`{name}`는 TS 전역 이름이라 새 이름으로 쓸 수 없습니다"))
                    .fix("다른 이름을 고르세요."),
            );
        }
    }

    // ---------- top level ----------

    fn top(&mut self, stmt: &Statement, items: &mut Vec<Item>) {
        match stmt {
            Statement::ExportDeclaration(e) => self.decl(&e.declaration, true, items),
            Statement::ExportDefaultDeclaration(d) => self.err(
                Diagnostic::new("MARMOT-E111", sp(d.span), "export default는 쓸 수 없습니다")
                    .hint("이름 있는 export만 씁니다.")
                    .fix("export function main(cli: Cli, fs: Fs): Exit { ... }"),
            ),
            Statement::ExportNamedDeclaration(d) => self.err(
                Diagnostic::new("MARMOT-E111", sp(d.span), "export { ... } 목록은 쓸 수 없습니다")
                    .hint("선언 앞에 export를 붙입니다.")
                    .fix("export function name(...) { ... }"),
            ),
            Statement::ExportAllDeclaration(d) => self.err(
                Diagnostic::new("MARMOT-E111", sp(d.span), "export * 는 쓸 수 없습니다")
                    .fix("선언 앞에 export를 붙이세요."),
            ),
            Statement::ExportFromDeclaration(d) => self.err(
                Diagnostic::new("MARMOT-E111", sp(d.span), "export ... from 은 쓸 수 없습니다")
                    .fix("선언 앞에 export를 붙이세요."),
            ),
            Statement::TSExportAssignment(d) => {
                self.err(Diagnostic::new("MARMOT-E111", sp(d.span), "export = 는 쓸 수 없습니다"))
            }
            Statement::TSNamespaceExportDeclaration(d) => {
                self.err(Diagnostic::new("MARMOT-E111", sp(d.span), "export as namespace 는 쓸 수 없습니다"))
            }
            Statement::VariableDeclaration(_)
            | Statement::FunctionDeclaration(_)
            | Statement::ClassDeclaration(_)
            | Statement::TSTypeAliasDeclaration(_)
            | Statement::TSInterfaceDeclaration(_)
            | Statement::TSEnumDeclaration(_)
            | Statement::TSExternalModuleDeclaration(_)
            | Statement::TSNamespaceDeclaration(_)
            | Statement::TSGlobalDeclaration(_)
            | Statement::TSImportEqualsDeclaration(_) => {
                if let Some(d) = stmt.as_declaration() {
                    self.decl(d, false, items);
                }
            }
            Statement::EmptyStatement(_) => {}
            other => {
                let span = sp(other.span());
                self.err(
                    Diagnostic::new("MARMOT-E114", span, "모듈 맨 위에는 type·function·const 선언만 둘 수 있습니다")
                        .ts("모듈을 불러올 때 맨 위 코드가 실행됩니다.")
                        .hint("실행은 진입 함수(main 등)에서 시작합니다.")
                        .fix("이 코드를 함수 안으로 옮기세요."),
                )
            }
        }
    }

    /// `import { a, type B } from "./x.marmot.ts";` — names only, no renaming, no default or `* as`.
    fn import(&mut self, d: &a::ImportDeclaration) -> Option<Import> {
        let span = sp(d.span);
        let from = d.source.value.as_str().unwrap_or("").to_string();
        let shape = |msg: &str| {
            Diagnostic::new("MARMOT-E111", span, msg.to_string())
                .hint(
                    "다른 파일의 이름은 { } 안에 그대로 가져옵니다. 경로는 ./ 또는 ../로 시작하고 .marmot.ts로 끝납니다.",
                )
                .fix("import { parseLine, Line } from \"./lines.marmot.ts\";")
        };
        // `./a.marmot.ts`, `../b.marmot.ts`, or a package from marmot.json: `name/file.marmot.ts`
        let package = from.split_once('/').is_some_and(|(name, rest)| {
            !name.is_empty()
                && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
                && !rest.is_empty()
        });
        if !(from.starts_with("./") || from.starts_with("../") || package) || !from.ends_with(".marmot.ts") {
            self.err(
                shape(&format!("import 경로 `{from}`는 쓸 수 없습니다"))
                    .ts("npm 패키지나 확장자 없는 경로를 import 합니다.")
                    .hint("경로는 ./·../로 시작하거나, marmot.json의 패키지 이름으로 시작해(`이름/파일.marmot.ts`) .marmot.ts로 끝납니다."),
            );
            return None;
        }
        let Some(specs) = &d.specifiers else {
            self.err(shape("이름 없는 import(부작용 import)는 쓸 수 없습니다"));
            return None;
        };
        let mut names = Vec::new();
        for s in specs {
            match s {
                a::ImportDeclarationSpecifier::ImportSpecifier(x) => {
                    let imported = x.imported.name().as_str().to_string();
                    let local = x.local.name.as_str().to_string();
                    if imported != local {
                        self.err(shape(&format!("`{imported} as {local}`처럼 이름을 바꿔 가져올 수 없습니다")));
                        continue;
                    }
                    names.push((local, sp(x.span)));
                }
                a::ImportDeclarationSpecifier::ImportDefaultSpecifier(x) => {
                    self.err(
                        shape("default import는 쓸 수 없습니다").ts("import x from \"...\" 로 기본값을 가져옵니다."),
                    );
                    let _ = x;
                }
                a::ImportDeclarationSpecifier::ImportNamespaceSpecifier(x) => {
                    self.err(shape("import * as 는 쓸 수 없습니다"));
                    let _ = x;
                }
            }
        }
        Some(Import { names, from, span })
    }

    fn decl(&mut self, d: &a::Declaration, exported: bool, items: &mut Vec<Item>) {
        match d {
            a::Declaration::VariableDeclaration(v) => {
                let span = sp(v.span);
                if v.kind != a::VariableDeclarationKind::Const {
                    let (code, msg) = if v.kind == a::VariableDeclarationKind::Var {
                        ("MARMOT-E112", "var는 없습니다")
                    } else {
                        ("MARMOT-E106", "모듈 전역 값은 const만 됩니다")
                    };
                    self.err(
                        Diagnostic::new(code, span, msg)
                            .ts("모듈 전역 변수를 함수들이 함께 고칩니다.")
                            .hint("모듈 전역은 바뀌지 않는 const입니다. 바뀌는 값은 함수 안의 let에 둡니다.")
                            .edit(Edit::new(Span::new(v.span.start, v.span.start + 3)).t("const")),
                    );
                    return;
                }
                for decl in &v.declarations {
                    let Some((name, nspan)) = self.binding_name(&decl.id) else { continue };
                    self.check_binding_name(&name, nspan);
                    let ty = decl.type_annotation.as_ref().map(|t| self.ty(&t.type_annotation));
                    let Some(init) = &decl.init else {
                        self.err(
                            Diagnostic::new("MARMOT-E101", sp(decl.span), "const에 값이 없습니다")
                                .fix("const NAME = 값;"),
                        );
                        continue;
                    };
                    let value = self.expr(init);
                    items.push(Item::Const(ConstDef { name, exported, ty, value, span: sp(decl.span) }));
                }
            }
            a::Declaration::FunctionDeclaration(f) => {
                if let Some(def) = self.function(f, exported) {
                    items.push(Item::Fn(def));
                }
            }
            a::Declaration::TSTypeAliasDeclaration(t) => {
                let params = self.type_params(t.type_parameters.as_deref());
                if t.declare {
                    self.err(Diagnostic::new("MARMOT-E110", sp(t.span), "declare는 쓸 수 없습니다"));
                }
                let name = t.id.name.as_str().to_string();
                self.check_binding_name(&name, sp(t.id.span));
                let outer = std::mem::replace(&mut self.tparams, params.clone());
                let ty = self.ty(&t.type_annotation);
                self.tparams = outer;
                items.push(Item::Type(TypeDef { name, params, exported, ty, class: None, span: sp(t.span) }));
            }
            a::Declaration::ClassDeclaration(c) => self.class(c, exported, items),
            a::Declaration::TSInterfaceDeclaration(i) => self.err(
                Diagnostic::new("MARMOT-E103", sp(i.span), "interface는 없습니다")
                    .ts("객체 모양을 interface로 적고 extends로 넓힙니다.")
                    .hint("레코드 모양은 type 별칭으로 적습니다.")
                    .fix(format!("type {} = {{ ... }};", i.id.name.as_str())),
            ),
            a::Declaration::TSEnumDeclaration(e) => self.err(
                Diagnostic::new("MARMOT-E110", sp(e.span), "enum은 없습니다")
                    .ts("enum으로 이름 붙은 상수 집합을 만듭니다.")
                    .hint("문자열 리터럴 유니온을 씁니다. switch가 빠진 갈래를 잡아 줍니다.")
                    .fix(format!("type {} = \"A\" | \"B\";", e.id.name.as_str())),
            ),
            a::Declaration::TSExternalModuleDeclaration(m) => self.err(
                Diagnostic::new("MARMOT-E110", sp(m.span), "module 선언은 없습니다").fix("맨 위 선언으로 펼치세요."),
            ),
            a::Declaration::TSNamespaceDeclaration(m) => self.err(
                Diagnostic::new("MARMOT-E110", sp(m.span), "namespace 선언은 없습니다").fix("맨 위 선언으로 펼치세요."),
            ),
            a::Declaration::TSGlobalDeclaration(m) => {
                self.err(Diagnostic::new("MARMOT-E110", sp(m.span), "declare global은 없습니다"))
            }
            a::Declaration::TSImportEqualsDeclaration(m) => {
                self.err(Diagnostic::new("MARMOT-E111", sp(m.span), "import = 는 쓸 수 없습니다"))
            }
        }
    }

    /// `class P<T> implements I { fields; constructor; methods }` without inheritance:
    /// the fields become the record type `P`, the constructor the function `P.new` returning
    /// such a record, and each method `m` the function `P.m(this: P, …)`.
    fn class(&mut self, c: &a::Class, exported: bool, items: &mut Vec<Item>) {
        let span = sp(c.span);
        let Some(id) = &c.id else {
            self.err(Diagnostic::new("MARMOT-E113", span, "이름 없는 class는 쓸 수 없습니다"));
            return;
        };
        let name = id.name.as_str().to_string();
        self.check_binding_name(&name, sp(id.span));
        if c.heritage.is_some() {
            self.err(class_diag(span, "extends(상속)는 없습니다"));
        }
        if c.r#abstract {
            self.err(class_diag(span, "abstract class는 없습니다"));
        }
        if c.declare || !c.decorators.is_empty() {
            self.err(Diagnostic::new("MARMOT-E110", span, "declare·데코레이터는 class에 쓸 수 없습니다"));
        }
        let tparams = self.type_params(c.type_parameters.as_deref());
        let outer = std::mem::replace(&mut self.tparams, tparams.clone());
        let self_ty = if tparams.is_empty() {
            Ty::Named(name.clone())
        } else {
            Ty::App(name.clone(), tparams.iter().map(|p| Ty::Param(p.clone())).collect())
        };
        let mut implements = Vec::new();
        for i in &c.implements {
            let targs: Vec<Ty> = match &i.type_arguments {
                Some(ta) => ta.params.iter().map(|t| self.ty(t)).collect(),
                None => Vec::new(),
            };
            let iname = self.text(sp(i.expression.span())).to_string();
            implements.push((self.named_ty(&iname, targs, sp(i.span)), sp(i.span)));
        }
        // fields: (name, type, initializer, span)
        let mut fields: Vec<(String, Ty, Option<Expr>, Span)> = Vec::new();
        let mut ctor: Option<&a::Function> = None;
        let mut methods: Vec<(String, &a::Function, Span)> = Vec::new();
        for el in &c.body.body {
            let espan = sp(el.span());
            match el {
                a::ClassElement::PropertyDefinition(p) => {
                    if p.r#static {
                        self.err(class_diag(espan, "static 필드는 없습니다").fix("모듈 맨 위 const를 씁니다."));
                        continue;
                    }
                    if p.r#type == a::PropertyDefinitionType::TSAbstractPropertyDefinition
                        || p.r#override
                        || p.declare
                        || p.definite
                    {
                        self.err(class_diag(espan, "abstract·override·declare·! 필드는 없습니다"));
                        continue;
                    }
                    if !matches!(p.accessibility, None | Some(a::TSAccessibility::Public)) {
                        self.err(class_diag(espan, "private·protected는 없습니다"));
                    }
                    if p.optional {
                        self.err(
                            Diagnostic::new("MARMOT-E101", espan, "선택 필드(x?: T)는 없습니다")
                                .fix("x: Option<string>"),
                        );
                    }
                    if matches!(p.key, a::PropertyKey::PrivateIdentifier(_)) {
                        self.err(class_diag(espan, "#비공개 필드는 없습니다"));
                        continue;
                    }
                    let Some(fname) = self.prop_key(&p.key) else { continue };
                    let ty = match &p.type_annotation {
                        Some(t) => self.ty(&t.type_annotation),
                        None => {
                            self.err(
                                Diagnostic::new("MARMOT-E211", espan, format!("필드 `{fname}`에 타입이 없습니다"))
                                    .hint("class 필드의 타입은 항상 적습니다.")
                                    .fix(format!("{fname}: int = 0;")),
                            );
                            Ty::Unknown
                        }
                    };
                    // initializers see no constructor parameters and no `this`
                    let saved =
                        std::mem::replace(&mut self.this, This::Ctor { fields: Vec::new(), assigned: Vec::new() });
                    let init = p.value.as_ref().map(|v| self.expr(v));
                    self.this = saved;
                    fields.push((fname, ty, init, espan));
                }
                a::ClassElement::MethodDefinition(m) => {
                    if m.r#static {
                        self.err(class_diag(espan, "static 메서드는 없습니다").fix("모듈 맨 위 function을 씁니다."));
                        continue;
                    }
                    if m.r#type == a::MethodDefinitionType::TSAbstractMethodDefinition || m.r#override {
                        self.err(class_diag(espan, "abstract·override 메서드는 없습니다"));
                        continue;
                    }
                    if !matches!(m.accessibility, None | Some(a::TSAccessibility::Public)) {
                        self.err(class_diag(espan, "private·protected는 없습니다"));
                    }
                    if !m.decorators.is_empty() || m.optional {
                        self.err(Diagnostic::new("MARMOT-E110", espan, "데코레이터·선택 메서드는 없습니다"));
                    }
                    match m.kind {
                        a::MethodDefinitionKind::Get | a::MethodDefinitionKind::Set => self.err(
                            class_diag(espan, "get·set 접근자는 없습니다").fix("area(): float { ... }  // 보통 메서드"),
                        ),
                        a::MethodDefinitionKind::Constructor => {
                            if ctor.is_some() {
                                self.err(class_diag(espan, "생성자가 두 개 있습니다"));
                            }
                            ctor = Some(&m.value);
                        }
                        a::MethodDefinitionKind::Method => {
                            if matches!(m.key, a::PropertyKey::PrivateIdentifier(_)) {
                                self.err(class_diag(espan, "#비공개 메서드는 없습니다"));
                                continue;
                            }
                            if let Some(mname) = self.prop_key(&m.key) {
                                methods.push((mname, &m.value, espan));
                            }
                        }
                    }
                }
                _ => self.err(class_diag(espan, "static 블록·accessor·색인 시그니처는 class에 없습니다")),
            }
        }
        // constructor parameters marked `readonly`/`public` are fields too
        let mut ctor_params = Vec::new();
        let mut prop_params: Vec<String> = Vec::new();
        if let Some(f) = ctor {
            self.param_props = true;
            ctor_params = self.params(&f.params, true);
            self.param_props = false;
            for (p, lp) in f.params.items.iter().zip(ctor_params.iter()) {
                if p.accessibility.is_some() || p.readonly {
                    prop_params.push(lp.name.clone());
                    fields.push((lp.name.clone(), lp.ty.clone().unwrap_or(Ty::Unknown), None, lp.span));
                }
            }
            if f.r#async || f.generator {
                self.err(Diagnostic::new("MARMOT-E109", sp(f.span), "async 생성자는 없습니다"));
            }
        }
        // TS field initializers do not see constructor parameters: reject the name clash
        // instead of reading the parameter.
        for (_, _, init, fspan) in &fields {
            let Some(init) = init else { continue };
            let mut free = std::collections::BTreeSet::new();
            crate::check::free_vars(init, &mut free);
            if let Some(p) = ctor_params.iter().find(|p| free.contains(&p.name)) {
                self.err(class_diag(
                    *fspan,
                    &format!("필드 초깃값이 생성자 매개변수와 같은 이름 `{}`를 씁니다", p.name),
                ));
            }
        }
        let mut seen: Vec<&str> = Vec::new();
        for (f, _, _, fspan) in &fields {
            if seen.contains(&f.as_str()) {
                self.err(Diagnostic::new("MARMOT-E214", *fspan, format!("필드 `{f}`가 두 번 있습니다")));
            }
            seen.push(f);
        }
        for (m, _, mspan) in &methods {
            if seen.contains(&m.as_str()) || m == "new" {
                self.err(
                    Diagnostic::new("MARMOT-E214", *mspan, format!("메서드 이름 `{m}`가 필드·다른 메서드와 겹칩니다"))
                        .hint("`new`는 생성자를 부르는 이름이라 메서드 이름으로 쓸 수 없습니다."),
                );
            }
            seen.push(m);
        }
        let field_names: Vec<String> = fields.iter().map(|f| f.0.clone()).collect();
        items.push(Item::Type(TypeDef {
            name: name.clone(),
            params: tparams.clone(),
            exported,
            ty: Ty::record(fields.iter().map(|(n, t, _, _)| (n.clone(), t.clone())).collect()),
            class: Some(ClassInfo { implements }),
            span,
        }));

        // constructor: field initializers, parameter properties, then the body
        let mut body: Block = Vec::new();
        let mut assigned: Vec<String> = Vec::new();
        let set = |body: &mut Block, f: &str, ty: &Ty, value: Expr, span: Span| {
            body.push(Stmt {
                kind: StmtKind::Let { name: format!("this.{f}"), rebindable: false, ty: Some(ty.clone()), value },
                span,
            });
        };
        for (f, ty, init, fspan) in &fields {
            if let Some(v) = init {
                set(&mut body, f, ty, v.clone(), *fspan);
                assigned.push(f.clone());
            } else if prop_params.contains(f) {
                set(&mut body, f, ty, Expr::new(ExprKind::Var(f.clone()), *fspan), *fspan);
                assigned.push(f.clone());
            }
        }
        if let Some(f) = ctor {
            let saved = std::mem::replace(&mut self.this, This::Ctor { fields: field_names.clone(), assigned });
            for st in f.body.as_ref().map(|b| &b.statements[..]).unwrap_or(&[]) {
                let sspan = sp(st.span());
                if let Statement::ExpressionStatement(es) = st {
                    if let a::Expression::AssignmentExpression(asg) = &es.expression {
                        if let a::AssignmentTarget::StaticMemberExpression(m) = &asg.left {
                            if matches!(m.object, a::Expression::ThisExpression(_))
                                && asg.operator == AssignmentOperator::Assign
                            {
                                let fname = m.property.name.as_str().to_string();
                                let value = self.expr(&asg.right);
                                let This::Ctor { assigned, .. } = &mut self.this else { unreachable!() };
                                let again = assigned.contains(&fname);
                                assigned.push(fname.clone());
                                match fields.iter().find(|x| x.0 == fname) {
                                    _ if again => self.err(
                                        Diagnostic::new(
                                            "MARMOT-E106",
                                            sspan,
                                            format!("필드 `{fname}`를 두 번 정합니다"),
                                        )
                                        .hint("필드는 생성자에서 한 번만 정합니다."),
                                    ),
                                    None => self.err(
                                        Diagnostic::new(
                                            "MARMOT-E201",
                                            sspan,
                                            format!("필드 `{fname}`는 이 class에 없습니다"),
                                        )
                                        .ts("생성자에서 this에 새 필드를 붙입니다.")
                                        .hint("필드는 class 본문에 타입과 함께 선언합니다.")
                                        .fix(format!("{fname}: string;")),
                                    ),
                                    Some((_, ty, _, _)) => set(&mut body, &fname, &ty.clone(), value, sspan),
                                }
                                continue;
                            }
                        }
                    }
                }
                if let Statement::ReturnStatement(_) = st {
                    self.err(class_diag(sspan, "생성자에서 return은 쓸 수 없습니다"));
                    continue;
                }
                self.stmt(st, &mut body);
            }
            if body.iter().any(stmt_returns) {
                self.err(class_diag(sp(f.span), "생성자에서 return은 쓸 수 없습니다"));
            }
            let done = std::mem::replace(&mut self.this, saved);
            if let This::Ctor { assigned: a, .. } = done {
                assigned = a;
            } else {
                assigned = Vec::new();
            }
        }
        for (f, _, _, fspan) in &fields {
            if !assigned.contains(f) {
                self.err(
                    Diagnostic::new("MARMOT-E119", *fspan, format!("필드 `{f}`를 생성자에서 정하지 않았습니다"))
                        .ts("정하지 않은 필드는 undefined입니다.")
                        .hint("모든 필드는 초깃값을 주거나 생성자에서 this.필드 = 값; 으로 정합니다.")
                        .fix(format!("this.{f} = ...;")),
                );
            }
        }
        let rec = fields
            .iter()
            .map(|(f, _, _, fspan)| RecField::Field(f.clone(), Expr::new(ExprKind::Var(format!("this.{f}")), *fspan)))
            .collect();
        let end = Span::new(span.end.saturating_sub(1), span.end);
        body.push(Stmt { kind: StmtKind::Return(Expr::new(ExprKind::Record(rec), end)), span: end });
        let ctor_span = ctor.map(|f| sp(f.span)).unwrap_or(span);
        items.push(Item::Fn(FnDef {
            name: member_name(&name, "new"),
            tparams: tparams.clone(),
            exported,
            params: ctor_params
                .into_iter()
                .map(|p| Param { name: p.name, ty: p.ty.unwrap_or(Ty::Unknown), span: p.span })
                .collect(),
            ret: self_ty.clone(),
            body,
            external: false,
            span: ctor_span,
        }));

        // methods
        for (mname, f, mspan) in methods {
            if f.r#async || f.generator {
                self.err(Diagnostic::new("MARMOT-E109", mspan, "async 메서드와 generator는 없습니다"));
            }
            let own = self.type_params(f.type_parameters.as_deref());
            let mut all = tparams.clone();
            for p in own {
                if all.contains(&p) {
                    self.err(Diagnostic::new(
                        "MARMOT-E214",
                        mspan,
                        format!("타입 매개변수 `{p}`가 class에도 있습니다"),
                    ));
                } else {
                    all.push(p);
                }
            }
            let outer_m = std::mem::replace(&mut self.tparams, all.clone());
            let params = self.params(&f.params, true);
            let ret = match &f.return_type {
                Some(t) => self.ty(&t.type_annotation),
                None => {
                    self.err(
                        Diagnostic::new("MARMOT-E211", mspan, format!("메서드 `{mname}`에 반환 타입이 없습니다"))
                            .hint("메서드 경계의 타입은 항상 적습니다.")
                            .fix(format!("{mname}(...): int {{ ... }}")),
                    );
                    Ty::Unknown
                }
            };
            let saved = std::mem::replace(&mut self.this, This::Method);
            let body = f.body.as_ref().map(|b| self.block(&b.statements)).unwrap_or_default();
            self.this = saved;
            self.tparams = outer_m;
            let mut ps = vec![Param { name: "this".into(), ty: self_ty.clone(), span: mspan }];
            ps.extend(params.into_iter().map(|p| Param {
                name: p.name,
                ty: p.ty.unwrap_or(Ty::Unknown),
                span: p.span,
            }));
            items.push(Item::Fn(FnDef {
                name: member_name(&name, &mname),
                tparams: all,
                exported,
                params: ps,
                ret,
                body,
                external: false,
                span: mspan,
            }));
        }
        self.tparams = outer;
    }

    /// `<T, U>` of a generic function or alias: plain names only (E116 otherwise).
    fn type_params(&mut self, d: Option<&a::TSTypeParameterDeclaration>) -> Vec<String> {
        let Some(d) = d else { return Vec::new() };
        let mut out: Vec<String> = Vec::new();
        for p in &d.params {
            let name = p.name.name.as_str().to_string();
            if p.constraint.is_some() || p.default.is_some() || p.r#in || p.out || p.r#const {
                self.err(
                    Diagnostic::new("MARMOT-E116", sp(p.span), "타입 매개변수에는 제약·기본값을 쓸 수 없습니다")
                        .ts("T extends Shape, T = string 처럼 제약과 기본값을 줍니다.")
                        .hint("제약 없는 단순한 타입 매개변수만 됩니다. 모양이 필요하면 구체 타입을 받으세요.")
                        .fix("function first<T>(items: T[]): Option<T>"),
                );
            }
            if out.contains(&name) {
                self.err(Diagnostic::new(
                    "MARMOT-E214",
                    sp(p.span),
                    format!("타입 매개변수 `{name}`가 두 번 있습니다"),
                ));
                continue;
            }
            out.push(name);
        }
        out
    }

    fn generics(&mut self, span: Span) {
        self.err(
            Diagnostic::new("MARMOT-E116", span, "화살표 함수에는 타입 매개변수를 쓸 수 없습니다")
                .ts("<T>(x: T) => x 처럼 제네릭 화살표 함수를 씁니다.")
                .hint("제네릭은 맨 위 function과 type에만 씁니다.")
                .fix("function id<T>(x: T): T { return x; }"),
        );
    }

    fn binding_name(&mut self, p: &a::BindingPattern) -> Option<(String, Span)> {
        match p {
            a::BindingPattern::BindingIdentifier(id) => Some((id.name.as_str().to_string(), sp(id.span))),
            other => {
                self.err(
                    Diagnostic::new("MARMOT-E114", sp(other.span()), "구조 분해 선언은 쓸 수 없습니다")
                        .ts("const { a, b } = obj; 처럼 꺼냅니다.")
                        .hint("필드는 점으로 읽습니다. 구조 분해는 Map을 도는 for (const [k, v] of m)에서만 됩니다.")
                        .fix("const a = obj.a;"),
                );
                None
            }
        }
    }

    fn function(&mut self, f: &a::Function, exported: bool) -> Option<FnDef> {
        let span = sp(f.span);
        let Some(id) = &f.id else {
            self.err(Diagnostic::new("MARMOT-E113", span, "이름 없는 함수는 쓸 수 없습니다"));
            return None;
        };
        let name = id.name.as_str().to_string();
        self.check_binding_name(&name, sp(id.span));
        if f.r#async || f.generator {
            self.err(
                Diagnostic::new("MARMOT-E109", span, "async 함수와 generator는 없습니다")
                    .ts("I/O를 async/await로 기다립니다.")
                    .hint("I/O는 동기처럼 씁니다. 능력 메서드가 바로 값을 돌려줍니다.")
                    .fix(format!("function {name}(...) {{ ... }}")),
            );
        }
        let tparams = self.type_params(f.type_parameters.as_deref());
        let outer = std::mem::replace(&mut self.tparams, tparams.clone());
        if let Some(t) = &f.this_param {
            self.err(Diagnostic::new("MARMOT-E103", sp(t.span), "this 매개변수는 없습니다"));
        }
        let params = self.params(&f.params, true);
        let ret = match &f.return_type {
            Some(t) => self.ty(&t.type_annotation),
            None => {
                self.err(
                    Diagnostic::new("MARMOT-E211", sp(id.span), format!("함수 `{name}`에 반환 타입이 없습니다"))
                        .ts("반환 타입을 생략하면 추론합니다.")
                        .hint("함수 경계의 타입은 항상 적습니다. 그래야 오류가 함수 안에서 바로 보입니다.")
                        .fix(format!("function {name}(...): Result<Out, Err> {{ ... }}")),
                );
                Ty::Unknown
            }
        };
        let body = match &f.body {
            Some(b) => self.block(&b.statements),
            // `declare function`: a C function (checked as such by the checker)
            None if f.declare => Vec::new(),
            None => {
                self.err(Diagnostic::new("MARMOT-E110", span, "본문 없는 함수 선언(오버로드)은 쓸 수 없습니다"));
                Vec::new()
            }
        };
        self.tparams = outer;
        Some(FnDef {
            name,
            tparams,
            exported,
            params: params
                .into_iter()
                .map(|p| Param { name: p.name, ty: p.ty.unwrap_or(Ty::Unknown), span: p.span })
                .collect(),
            ret,
            body,
            external: f.declare,
            span,
        })
    }

    /// `require_types`: function declarations need annotations; lambdas may infer them.
    fn params(&mut self, ps: &a::FormalParameters, require_types: bool) -> Vec<LambdaParam> {
        let mut out = Vec::new();
        if let Some(r) = &ps.rest {
            self.err(
                Diagnostic::new("MARMOT-E113", sp(r.span), "나머지 매개변수(...args)는 쓸 수 없습니다")
                    .hint("배열 매개변수를 받으세요.")
                    .fix("function f(items: string[]): ..."),
            );
        }
        for p in &ps.items {
            let span = sp(p.span);
            if p.optional {
                self.err(
                    Diagnostic::new("MARMOT-E101", span, "선택 매개변수(x?: T)는 없습니다")
                        .ts("값을 안 넘기면 undefined가 됩니다.")
                        .hint("없을 수 있는 값은 Option<T>로 받습니다.")
                        .fix("x: Option<string>"),
                );
            }
            if p.initializer.is_some() {
                self.err(
                    Diagnostic::new("MARMOT-E113", span, "기본값 매개변수는 쓸 수 없습니다")
                        .hint("호출하는 쪽에서 값을 넘기거나 Option<T>로 받습니다.")
                        .fix("x: Option<int>  →  const n = unwrapOr(x, 10);"),
                );
            }
            let prop = p.accessibility.is_some() || p.readonly;
            if !p.decorators.is_empty() || p.r#override || (prop && !self.param_props) {
                self.err(Diagnostic::new("MARMOT-E110", span, "매개변수 꾸밈(데코레이터·접근 제한자)은 없습니다"));
            } else if prop && !matches!(p.accessibility, None | Some(a::TSAccessibility::Public)) {
                self.err(class_diag(span, "private·protected는 없습니다"));
            }
            let (name, nspan) = match &p.pattern {
                a::BindingPattern::BindingIdentifier(id) => (id.name.as_str().to_string(), sp(id.span)),
                other => {
                    self.err(
                        Diagnostic::new("MARMOT-E113", sp(other.span()), "매개변수 구조 분해는 쓸 수 없습니다")
                            .fix("function f(input: Input) { const a = input.a; ... }"),
                    );
                    continue;
                }
            };
            self.check_binding_name(&name, nspan);
            let ty = match &p.type_annotation {
                Some(t) => Some(self.ty(&t.type_annotation)),
                None => {
                    if require_types {
                        self.err(
                            Diagnostic::new("MARMOT-E211", nspan, format!("매개변수 `{name}`에 타입이 없습니다"))
                                .hint("함수 매개변수의 타입은 항상 적습니다.")
                                .fix(format!("{name}: string")),
                        );
                    }
                    None
                }
            };
            out.push(LambdaParam { name, ty, span: nspan });
        }
        out
    }

    // ---------- types ----------

    fn ty(&mut self, t: &a::TSType) -> Ty {
        let span = sp(t.span());
        match t {
            a::TSType::TSBooleanKeyword(_) => Ty::Bool,
            a::TSType::TSStringKeyword(_) => Ty::Str,
            a::TSType::TSNumberKeyword(_) => {
                self.err(
                    Diagnostic::new("MARMOT-E105", span, "number 타입은 없습니다")
                        .ts("정수·실수·돈을 모두 number로 씁니다.")
                        .hint("정수는 int, 실수는 float, 돈·정확한 소수는 decimal입니다.")
                        .fix("count: int"),
                );
                Ty::Unknown
            }
            a::TSType::TSAnyKeyword(_)
            | a::TSType::TSUnknownKeyword(_)
            | a::TSType::TSNeverKeyword(_)
            | a::TSType::TSObjectKeyword(_) => {
                self.err(
                    Diagnostic::new("MARMOT-E100", span, format!("`{}` 타입은 없습니다", self.text(span)))
                        .ts("any·unknown으로 타입 검사를 끄거나 미룹니다.")
                        .hint("정확한 타입을 적습니다. 검증 전 JSON은 Json 타입입니다.")
                        .fix("value: Json"),
                );
                Ty::Unknown
            }
            a::TSType::TSNullKeyword(_) | a::TSType::TSUndefinedKeyword(_) | a::TSType::TSVoidKeyword(_) => {
                self.err(
                    Diagnostic::new("MARMOT-E101", span, format!("`{}` 타입은 없습니다", self.text(span)))
                        .ts("T | null 이나 void로 값 없음을 나타냅니다.")
                        .hint("없을 수 있는 값은 Option<T>, 실패할 수 있는 일은 Result<T, E>입니다. 모든 함수는 값을 돌려줍니다.")
                        .fix("Option<string>"),
                );
                Ty::Unknown
            }
            a::TSType::TSArrayType(arr) => Ty::arr(self.ty(&arr.element_type)),
            a::TSType::TSTypeOperatorType(op) if op.operator == a::TSTypeOperatorOperator::Readonly => {
                match &op.type_annotation {
                    a::TSType::TSArrayType(_) => self.ty(&op.type_annotation),
                    _ => {
                        self.err(Diagnostic::new("MARMOT-E110", span, "readonly는 배열 타입 앞에만 씁니다"));
                        Ty::Unknown
                    }
                }
            }
            a::TSType::TSParenthesizedType(p) => self.ty(&p.type_annotation),
            a::TSType::TSUnionType(u) => {
                let is_none =
                    |t: &a::TSType| matches!(t, a::TSType::TSNullKeyword(_) | a::TSType::TSUndefinedKeyword(_));
                let rest: Vec<&a::TSType> = u.types.iter().filter(|t| !is_none(t)).collect();
                if rest.len() < u.types.len() && !rest.is_empty() {
                    // `T | null` is `Option<T>`: one error with the exact type to write
                    let mut e = Edit::new(span).t("Option<");
                    for (i, t) in rest.iter().enumerate() {
                        if i > 0 {
                            e = e.t(" | ");
                        }
                        e = e.s(sp(t.span()));
                    }
                    self.err(
                        Diagnostic::new("MARMOT-E101", span, format!("`{}` 타입은 없습니다", self.text(span)))
                            .ts("T | null 이나 T | undefined로 값 없음을 나타냅니다.")
                            .hint("없을 수 있는 값은 Option<T>입니다: none()·some(값), 꺼낼 때는 o.kind를 확인하거나 unwrapOr(o, 기본값).")
                            .edit(e.t(">")),
                    );
                    let items: Vec<Ty> = rest.iter().map(|t| self.ty(t)).collect();
                    return Ty::opt(Ty::union(items));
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
                            "짝 없는 서로게이트가 든 문자열은 쓸 수 없습니다",
                        ));
                        Ty::Unknown
                    }
                },
                _ => {
                    self.err(
                        Diagnostic::new("MARMOT-E110", span, "문자열이 아닌 리터럴 타입은 쓸 수 없습니다")
                            .hint("리터럴 타입은 문자열만 됩니다 (\"A\" | \"B\").")
                            .fix("type Mode = \"on\" | \"off\";"),
                    );
                    Ty::Unknown
                }
            },
            a::TSType::TSTypeLiteral(lit) => {
                let mut fields: Vec<(String, Ty)> = Vec::new();
                for m in &lit.members {
                    match m {
                        a::TSSignature::TSPropertySignature(p) => {
                            let fspan = sp(p.span);
                            if p.optional {
                                self.err(
                                    Diagnostic::new("MARMOT-E101", fspan, "선택 속성(a?: T)은 없습니다")
                                        .ts("속성이 없으면 undefined입니다.")
                                        .hint("없을 수 있는 속성은 Option<T> 타입으로 적고 항상 채웁니다.")
                                        .fix("note: Option<string>"),
                                );
                            }
                            let Some(name) = self.prop_key(&p.key) else { continue };
                            let ty = match &p.type_annotation {
                                Some(t) => self.ty(&t.type_annotation),
                                None => {
                                    self.err(Diagnostic::new(
                                        "MARMOT-E211",
                                        fspan,
                                        format!("속성 `{name}`에 타입이 없습니다"),
                                    ));
                                    Ty::Unknown
                                }
                            };
                            if fields.iter().any(|(n, _)| *n == name) {
                                self.err(Diagnostic::new(
                                    "MARMOT-E214",
                                    fspan,
                                    format!("속성 `{name}`이 두 번 있습니다"),
                                ));
                                continue;
                            }
                            fields.push((name, ty));
                        }
                        other => self.err(
                            Diagnostic::new(
                                "MARMOT-E110",
                                sp(other.span()),
                                "레코드 타입에는 `이름: 타입` 속성만 씁니다",
                            )
                            .ts("메서드·인덱스 서명([k: string]: T)을 적습니다.")
                            .hint("키가 정해지지 않은 모음은 Map<string, T>입니다.")
                            .fix("Map<string, int>"),
                        ),
                    }
                }
                Ty::record(fields)
            }
            a::TSType::TSTypeReference(r) => {
                let name = match &r.type_name {
                    a::TSTypeName::IdentifierReference(id) => id.name.as_str().to_string(),
                    _ => {
                        self.err(Diagnostic::new("MARMOT-E110", span, "점이 든 타입 이름은 쓸 수 없습니다"));
                        return Ty::Unknown;
                    }
                };
                let args: Vec<Ty> = match &r.type_arguments {
                    Some(ta) => ta.params.iter().map(|t| self.ty(t)).collect(),
                    None => Vec::new(),
                };
                self.named_ty(&name, args, span)
            }
            a::TSType::TSFunctionType(_) => {
                self.err(
                    Diagnostic::new("MARMOT-E113", span, "함수 타입은 쓸 수 없습니다")
                        .ts("콜백을 매개변수로 받습니다.")
                        .hint("함수 값은 표준 함수(map, filter, toSorted ...)에 넘기는 화살표 함수로만 씁니다.")
                        .fix("items.map((x) => x.id)"),
                );
                Ty::Unknown
            }
            a::TSType::TSTupleType(_) => {
                self.err(
                    Diagnostic::new("MARMOT-E110", span, "튜플 타입은 없습니다")
                        .hint("이름 있는 필드의 레코드를 씁니다.")
                        .fix("{ word: string; count: int }"),
                );
                Ty::Unknown
            }
            a::TSType::TSIntersectionType(_) => {
                self.err(
                    Diagnostic::new("MARMOT-E110", span, "교차 타입(A & B)은 없습니다")
                        .hint("필드를 모두 적은 레코드 타입을 새로 만듭니다.")
                        .fix("type Both = { a: int; b: int };"),
                );
                Ty::Unknown
            }
            _ => {
                self.err(
                    Diagnostic::new("MARMOT-E110", span, format!("이 타입 문법은 쓸 수 없습니다: {}", self.text(span)))
                        .ts("조건부·매핑·keyof·typeof·인덱스 타입으로 타입을 계산합니다.")
                        .hint("타입은 int·float·decimal·boolean·string·리터럴·배열·Map·레코드·유니온·Option·Result·Json만 씁니다.")
                        .fix("필요한 모양을 레코드나 유니온으로 직접 적으세요."),
                );
                Ty::Unknown
            }
        }
    }

    fn named_ty(&mut self, name: &str, args: Vec<Ty>, span: Span) -> Ty {
        if self.tparams.iter().any(|p| p == name) {
            if !args.is_empty() {
                self.err(Diagnostic::new(
                    "MARMOT-E212",
                    span,
                    format!("타입 매개변수 `{name}`에는 타입 인자를 줄 수 없습니다"),
                ));
            }
            return Ty::Param(name.to_string());
        }
        let want = |n: usize| n;
        let arity = match name {
            "Option" | "Array" | "ReadonlyArray" | "Table" => want(1),
            "Result" | "Map" | "ReadonlyMap" | "Worker" => want(2),
            "Record" | "Partial" | "Required" | "Pick" | "Omit" | "Readonly" | "Set" | "Promise" => {
                self.err(
                    Diagnostic::new("MARMOT-E110", span, format!("`{name}<...>` 타입은 없습니다"))
                        .hint("키가 정해지지 않은 모음은 Map<K, V>, 모양이 정해진 값은 레코드 타입입니다.")
                        .fix("Map<string, int>"),
                );
                return Ty::Unknown;
            }
            _ => 0,
        };
        if arity == 0 && !args.is_empty() {
            if matches!(name, "int" | "float" | "decimal" | "RegExp") || Cap::from_name(name).is_some() {
                self.err(Diagnostic::new("MARMOT-E212", span, format!("`{name}`에는 타입 인자가 없습니다")));
                return Ty::Unknown;
            }
            // a generic user alias; the checker verifies the name and the count
            return Ty::App(name.to_string(), args);
        }
        if args.len() != arity {
            {
                self.err(Diagnostic::new(
                    "MARMOT-E212",
                    span,
                    format!("`{name}`에는 타입 인자가 {arity}개 필요합니다"),
                ));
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
            "Worker" => {
                let a = next();
                Ty::Worker(Box::new(a), Box::new(next()))
            }
            n => match Cap::from_name(n) {
                Some(c) => Ty::Cap(c),
                None => Ty::named(n),
            },
        }
    }

    fn prop_key(&mut self, k: &a::PropertyKey) -> Option<String> {
        match k {
            a::PropertyKey::StaticIdentifier(id) => Some(id.name.as_str().to_string()),
            a::PropertyKey::StringLiteral(s) => s.value.as_str().map(|v| v.to_string()),
            other => {
                self.err(
                    Diagnostic::new("MARMOT-E114", sp(other.span()), "계산된 속성 이름은 쓸 수 없습니다")
                        .hint("키가 정해지지 않은 모음은 Map입니다.")
                        .fix("map.set(m, key, value)"),
                );
                None
            }
        }
    }

    // ---------- statements ----------

    fn block(&mut self, stmts: &[Statement]) -> Block {
        let mut out = Vec::new();
        for s in stmts {
            self.stmt(s, &mut out);
        }
        out
    }

    fn body(&mut self, s: &Statement) -> Block {
        match s {
            Statement::BlockStatement(b) => self.block(&b.body),
            other => {
                let mut out = Vec::new();
                self.stmt(other, &mut out);
                out
            }
        }
    }

    fn stmt(&mut self, s: &Statement, out: &mut Block) {
        let span = sp(s.span());
        let push = |out: &mut Block, kind: StmtKind| out.push(Stmt { kind, span });
        match s {
            Statement::VariableDeclaration(v) => self.var_decl(v, out),
            Statement::ExpressionStatement(es) => self.expr_stmt(&es.expression, span, out),
            Statement::IfStatement(i) => {
                let cond = self.expr(&i.test);
                let then = self.body(&i.consequent);
                let els = i.alternate.as_ref().map(|e| self.body(e));
                push(out, StmtKind::If { cond, then, els });
            }
            Statement::SwitchStatement(sw) => {
                let kind = self.switch(sw);
                push(out, kind);
            }
            Statement::ForOfStatement(f) => {
                if f.r#await {
                    self.err(Diagnostic::new("MARMOT-E109", span, "for await는 없습니다"));
                }
                let pat = self.for_of_pat(&f.left);
                let iter = self.expr(&f.right);
                let body = self.body(&f.body);
                if let Some(pat) = pat {
                    push(out, StmtKind::ForOf { pat, iter, body });
                }
            }
            Statement::ForStatement(f) => {
                if let Some(kind) = self.for_range(f, span) {
                    push(out, kind);
                }
            }
            Statement::ForInStatement(_) => self.err(
                Diagnostic::new("MARMOT-E402", span, "for...in은 없습니다")
                    .ts("for (const key in obj)로 객체 키를 돕니다.")
                    .hint("Map은 for (const [k, v] of m), 배열은 for (const x of items)로 돕니다.")
                    .fix("for (const key of map.keys(m)) { ... }"),
            ),
            Statement::WhileStatement(_) | Statement::DoWhileStatement(_) => self.err(
                Diagnostic::new("MARMOT-E400", span, "while·do...while은 없습니다 (끝남 보장)")
                    .ts("조건이 거짓이 될 때까지 반복합니다.")
                    .hint("반복은 끝이 정해진 for...of나 for (let i = a; i < b; i++)만 됩니다.")
                    .fix("for (const i of range(0, n)) { ... }"),
            ),
            Statement::ReturnStatement(r) => match &r.argument {
                Some(e) => {
                    let e = self.expr(e);
                    push(out, StmtKind::Return(e));
                }
                None => self.err(
                    Diagnostic::new("MARMOT-E201", span, "값 없는 return은 없습니다")
                        .hint("모든 함수는 값을 돌려줍니다.")
                        .fix("return ok(value);"),
                ),
            },
            Statement::BreakStatement(b) => {
                if b.label.is_some() {
                    self.err(Diagnostic::new("MARMOT-E114", span, "이름표 붙은 break는 쓸 수 없습니다"));
                }
                push(out, StmtKind::Break);
            }
            Statement::ContinueStatement(c) => {
                if c.label.is_some() {
                    self.err(Diagnostic::new("MARMOT-E114", span, "이름표 붙은 continue는 쓸 수 없습니다"));
                }
                push(out, StmtKind::Continue);
            }
            Statement::ThrowStatement(_) | Statement::TryStatement(_) => self.err(
                Diagnostic::new("MARMOT-E102", span, "throw·try는 없습니다")
                    .ts("오류를 던지고 try/catch로 받습니다.")
                    .hint("실패는 Result<T, E> 값으로 돌려주고, 부르는 쪽이 r.kind를 확인합니다.")
                    .fix("return err(\"INVALID_INPUT\");"),
            ),
            Statement::BlockStatement(b) => self.err(
                Diagnostic::new("MARMOT-E114", sp(b.span), "따로 떨어진 블록 { }은 쓸 수 없습니다")
                    .hint("블록은 if·for·switch·함수 본문에만 둡니다.")
                    .fix("중괄호를 지우거나 함수로 나누세요."),
            ),
            Statement::EmptyStatement(_) => {}
            Statement::LabeledStatement(_) => self.err(unsupported(span, "이름표(label:)")),
            Statement::WithStatement(_) => self.err(unsupported(span, "with")),
            Statement::DebuggerStatement(_) => self.err(unsupported(span, "debugger")),
            Statement::FunctionDeclaration(_) => self.err(
                Diagnostic::new("MARMOT-E113", span, "함수 안에 함수를 선언할 수 없습니다")
                    .hint("함수는 모듈 맨 위에 둡니다.")
                    .fix("이 함수를 모듈 맨 위로 옮기세요."),
            ),
            Statement::ClassDeclaration(_) => self.err(
                Diagnostic::new("MARMOT-E119", span, "class는 모듈 맨 위에만 둡니다")
                    .fix("이 class를 모듈 맨 위로 옮기세요."),
            ),
            Statement::TSInterfaceDeclaration(_) => self.err(
                Diagnostic::new("MARMOT-E103", span, "interface는 없습니다").fix("모듈 맨 위에 type 별칭을 쓰세요."),
            ),
            Statement::TSTypeAliasDeclaration(_) => self.err(
                Diagnostic::new("MARMOT-E114", span, "type 선언은 모듈 맨 위에만 둡니다")
                    .fix("이 type을 모듈 맨 위로 옮기세요."),
            ),
            _ => self.err(unsupported(span, "이 문장")),
        }
    }

    fn var_decl(&mut self, v: &a::VariableDeclaration, out: &mut Block) {
        let rebindable = match v.kind {
            a::VariableDeclarationKind::Const => false,
            a::VariableDeclarationKind::Let => true,
            a::VariableDeclarationKind::Var => {
                self.err(
                    Diagnostic::new("MARMOT-E112", sp(v.span), "var는 없습니다")
                        .ts("var는 함수 전체에서 보이는 변수입니다.")
                        .hint("바뀌지 않으면 const, 다시 묶으면 let입니다.")
                        .edit(Edit::new(Span::new(v.span.start, v.span.start + 3)).t("let")),
                );
                true
            }
            _ => {
                self.err(unsupported(sp(v.span), "using"));
                return;
            }
        };
        for d in &v.declarations {
            let Some((name, nspan)) = self.binding_name(&d.id) else { continue };
            self.check_binding_name(&name, nspan);
            let ty = d.type_annotation.as_ref().map(|t| self.ty(&t.type_annotation));
            let Some(init) = &d.init else {
                self.err(
                    Diagnostic::new("MARMOT-E101", sp(d.span), format!("`{name}`에 처음 값이 없습니다"))
                        .ts("let x; 는 undefined로 시작합니다.")
                        .hint("모든 변수는 선언할 때 값을 줍니다.")
                        .fix(format!("let {name} = 0;")),
                );
                continue;
            };
            let value = self.expr(init);
            out.push(Stmt { kind: StmtKind::Let { name, rebindable, ty, value }, span: sp(d.span) });
        }
    }

    fn expr_stmt(&mut self, e: &a::Expression, span: Span, out: &mut Block) {
        match e {
            a::Expression::AssignmentExpression(asg) => {
                let Some(target) = self.assign_target(&asg.left) else {
                    // `q.p.x = v`: one level up, `q.p = { ...q.p, x: v }` (repeat for deeper paths)
                    if let (AssignmentOperator::Assign, a::AssignmentTarget::StaticMemberExpression(m)) =
                        (asg.operator, &asg.left)
                    {
                        if let a::Expression::StaticMemberExpression(inner) = &m.object {
                            let left = sp(asg.left.span());
                            let outer = sp(inner.span);
                            if let Some(d) = self.diags.last_mut().filter(|d| d.code == "MARMOT-E106" && d.span == left)
                            {
                                let e = Edit::new(sp(asg.span))
                                    .s(outer)
                                    .t(" = { ...")
                                    .s(outer)
                                    .t(format!(", {}: ", m.property.name))
                                    .s(sp(asg.right.span()))
                                    .t(" }")
                                    .changing_ts("안쪽 레코드를 새로 만들므로 그것을 붙잡은 다른 곳은 이제 바뀌지 않습니다 (marmot에서 원래 그렇듯)");
                                d.edit = Some(e);
                            }
                        }
                    }
                    return;
                };
                let rhs = self.expr(&asg.right);
                let op = match asg.operator {
                    AssignmentOperator::Assign => None,
                    AssignmentOperator::Addition => Some(BinOp::Add),
                    AssignmentOperator::Subtraction => Some(BinOp::Sub),
                    AssignmentOperator::Multiplication => Some(BinOp::Mul),
                    AssignmentOperator::Remainder => Some(BinOp::Rem),
                    AssignmentOperator::Division => Some(BinOp::Div),
                    AssignmentOperator::LogicalAnd => Some(BinOp::And),
                    AssignmentOperator::LogicalOr => Some(BinOp::Or),
                    AssignmentOperator::LogicalNullish => {
                        self.err(Diagnostic::new("MARMOT-E101", span, "??= 는 없습니다").fix("Option을 쓰세요."));
                        return;
                    }
                    _ => {
                        self.err(unsupported(span, "이 대입 연산자"));
                        return;
                    }
                };
                if let Some(st) = self.assign_to(target, op, rhs, span) {
                    out.push(st);
                }
            }
            a::Expression::UpdateExpression(u) => {
                let Some(target) = self.simple_target(&u.argument) else { return };
                let op = if u.operator == UpdateOperator::Increment { BinOp::Add } else { BinOp::Sub };
                if let Some(st) = self.assign_to(target, Some(op), Expr::new(ExprKind::Int(1), span), span) {
                    out.push(st);
                }
            }
            other => {
                let e = self.expr(other);
                out.push(Stmt { kind: StmtKind::Expr(e), span });
            }
        }
    }

    fn mutation_diag(&self, span: Span) -> Diagnostic {
        Diagnostic::new("MARMOT-E106", span, "값은 만든 뒤 고칠 수 없습니다 (기본 불변)")
            .ts("obj.field = x; arr[i] = x; 로 그 자리에서 고칩니다.")
            .hint("고친 새 값을 만듭니다. 지역 변수는 let으로 다시 묶을 수 있습니다.")
            .fix("const updated = { ...note, title: \"새 제목\" };")
    }

    /// `name = v` / `name op= v`, or a change in place of a local: `p.f = v` becomes
    /// `p = { ...p, f: v }` and `xs[i] = v` becomes `xs = #arr.assign(xs, i, v)`, marked as
    /// mutations (the checker allows them on locals only; `mutation.rs` keeps them TS-equal).
    fn assign_to(&mut self, target: Target, op: Option<BinOp>, rhs: Expr, span: Span) -> Option<Stmt> {
        let var = |n: &str, at: Span| Expr::new(ExprKind::Var(n.to_string()), at);
        let with_op = |old: Expr, rhs: Expr| match op {
            None => rhs,
            Some(op) => {
                // the old value is not written out (`x += v`): its span covers the statement, so
                // the checker does not offer edits built from the operands' source
                let old = Expr { span, ..old };
                Expr::new(ExprKind::Binary(op, Box::new(old), Box::new(rhs)), span)
            }
        };
        let (name, value, mutation) = match target {
            Target::Var(name, at) => {
                let value = with_op(var(&name, at), rhs);
                (name, value, false)
            }
            Target::Field(root, at, field) => {
                let old = Expr::new(ExprKind::Field(Box::new(var(&root, at)), field.clone()), span);
                let value = with_op(old, rhs);
                let rec = ExprKind::Record(vec![RecField::Spread(var(&root, at)), RecField::Field(field, value)]);
                (root, Expr::new(rec, span), true)
            }
            Target::Index(root, at, index) => {
                if op.is_some() {
                    self.err(
                        Diagnostic::new("MARMOT-E106", span, "xs[i] += …·xs[i]++는 없습니다")
                            .ts("xs[i]가 undefined면 NaN이 들어갑니다.")
                            .hint("원소 읽기 xs[i]는 Option입니다. 읽은 값을 열고 xs[i] = 새 값; 으로 넣습니다.")
                            .fix("xs[i] = unwrapOr(xs[i], 0) + 1;"),
                    );
                    return None;
                }
                let call = ExprKind::StdCall {
                    name: "#arr.assign".into(),
                    args: vec![var(&root, at), index, rhs],
                    targs: Vec::new(),
                };
                (root, Expr::new(call, span), true)
            }
        };
        Some(Stmt { kind: StmtKind::Assign { name, value, mutation }, span })
    }

    /// `p.f` / `xs[i]` on a plain name; deeper paths are refused with the one-level rewrite.
    fn member_target(
        &mut self,
        object: &a::Expression,
        field: Option<&str>,
        index: Option<&a::Expression>,
        span: Span,
    ) -> Option<Target> {
        match object {
            a::Expression::Identifier(id) => {
                let (root, at) = (id.name.as_str().to_string(), sp(id.span));
                match (field, index) {
                    (Some(f), _) => Some(Target::Field(root, at, f.to_string())),
                    (_, Some(i)) => Some(Target::Index(root, at, self.expr(i))),
                    _ => None,
                }
            }
            a::Expression::StaticMemberExpression(inner) if field.is_some() => {
                let outer = self.text(sp(inner.span)).to_string();
                let f = field.unwrap_or_default();
                self.err(
                    Diagnostic::new(
                        "MARMOT-E106",
                        span,
                        format!("`{outer}.{f} = …`처럼 두 단계 아래를 바꿀 수 없습니다"),
                    )
                    .ts("안쪽 객체를 그 자리에서 고칩니다(그 객체를 붙잡은 다른 곳도 바뀜).")
                    .hint("한 단계씩 바꿉니다: 안쪽 레코드를 고친 새 값으로 바깥 필드를 바꿉니다.")
                    .fix(format!("{outer} = {{ ...{outer}, {f}: … }};")),
                );
                None
            }
            _ => {
                let d = self.mutation_diag(span);
                self.err(d);
                None
            }
        }
    }

    fn assign_target(&mut self, t: &a::AssignmentTarget) -> Option<Target> {
        match t {
            a::AssignmentTarget::AssignmentTargetIdentifier(id) => {
                Some(Target::Var(id.name.as_str().to_string(), sp(id.span)))
            }
            a::AssignmentTarget::StaticMemberExpression(m)
                if matches!(m.object, a::Expression::ThisExpression(_)) && self.this != This::Outside =>
            {
                let d = if self.this == This::Method {
                    Diagnostic::new("MARMOT-E106", sp(t.span()), "class 필드는 읽기 전용입니다")
                        .ts("메서드에서 this.a = x; 로 그 자리에서 고칩니다.")
                        .hint("고친 값은 새 인스턴스로 돌려줍니다.")
                        .fix("return new Counter(this.count + 1);")
                } else {
                    Diagnostic::new(
                        "MARMOT-E119",
                        sp(t.span()),
                        "this.필드 = 값; 은 생성자 본문 맨 위 단계에서 필드마다 한 번만 씁니다",
                    )
                    .hint("조건에 따라 다른 값이면 조건식으로 한 번에 정합니다.")
                    .fix("this.label = ok ? \"yes\" : \"no\";")
                };
                self.err(d);
                None
            }
            a::AssignmentTarget::StaticMemberExpression(m) => {
                self.member_target(&m.object, Some(m.property.name.as_str()), None, sp(t.span()))
            }
            a::AssignmentTarget::ComputedMemberExpression(m) => {
                self.member_target(&m.object, None, Some(&m.expression), sp(t.span()))
            }
            a::AssignmentTarget::PrivateFieldExpression(_) => {
                let d = self.mutation_diag(sp(t.span()));
                self.err(d);
                None
            }
            other => {
                self.err(unsupported(sp(other.span()), "이 대입 대상"));
                None
            }
        }
    }

    fn simple_target(&mut self, t: &a::SimpleAssignmentTarget) -> Option<Target> {
        match t {
            a::SimpleAssignmentTarget::AssignmentTargetIdentifier(id) => {
                Some(Target::Var(id.name.as_str().to_string(), sp(id.span)))
            }
            a::SimpleAssignmentTarget::StaticMemberExpression(m)
                if !matches!(m.object, a::Expression::ThisExpression(_)) =>
            {
                self.member_target(&m.object, Some(m.property.name.as_str()), None, sp(t.span()))
            }
            a::SimpleAssignmentTarget::ComputedMemberExpression(m) => {
                self.member_target(&m.object, None, Some(&m.expression), sp(t.span()))
            }
            other => {
                let d = self.mutation_diag(sp(other.span()));
                self.err(d);
                None
            }
        }
    }

    fn for_of_pat(&mut self, left: &a::ForStatementLeft) -> Option<ForPat> {
        let a::ForStatementLeft::VariableDeclaration(v) = left else {
            self.err(unsupported(sp(left.span()), "선언 없는 for...of 변수"));
            return None;
        };
        if v.kind != a::VariableDeclarationKind::Const {
            self.err(
                Diagnostic::new("MARMOT-E403", sp(v.span), "for...of 변수는 const로 씁니다")
                    .hint("반복 변수는 다시 묶지 않습니다.")
                    .fix("for (const item of items) { ... }"),
            );
        }
        let d = v.declarations.first()?;
        match &d.id {
            a::BindingPattern::BindingIdentifier(id) => {
                let name = id.name.as_str().to_string();
                self.check_binding_name(&name, sp(id.span));
                Some(ForPat::One(name))
            }
            a::BindingPattern::ArrayPattern(ap) if ap.rest.is_none() && ap.elements.len() == 2 => {
                let mut names = Vec::new();
                for el in ap.elements.iter() {
                    match el {
                        a::ArrayPatternElement::BindingIdentifier(id) => names.push(id.name.as_str().to_string()),
                        _ => {
                            self.err(unsupported(sp(ap.span), "이 구조 분해"));
                            return None;
                        }
                    }
                }
                Some(ForPat::Pair(names[0].clone(), names[1].clone()))
            }
            other => {
                self.err(
                    Diagnostic::new(
                        "MARMOT-E114",
                        sp(other.span()),
                        "for...of의 구조 분해는 [키, 값] 두 이름만 됩니다",
                    )
                    .fix("for (const [word, count] of counts) { ... }"),
                );
                None
            }
        }
    }

    fn for_range(&mut self, f: &a::ForStatement, span: Span) -> Option<StmtKind> {
        let bad = |l: &mut Self| {
            l.err(
                Diagnostic::new("MARMOT-E402", span, "for는 정해진 모양만 됩니다 (끝남 보장)")
                    .ts("for (초기; 조건; 갱신)에 아무 식이나 씁니다.")
                    .hint("for (let i = 시작; i < 끝; i++) 모양이나 for...of만 됩니다.")
                    .fix("for (let i = 0; i < n; i++) { ... }  또는  for (const i of range(0, n)) { ... }"),
            );
            None
        };
        let Some(a::ForStatementInit::VariableDeclaration(init)) = &f.init else { return bad(self) };
        if init.kind != a::VariableDeclarationKind::Let || init.declarations.len() != 1 {
            return bad(self);
        }
        let d = &init.declarations[0];
        let a::BindingPattern::BindingIdentifier(id) = &d.id else { return bad(self) };
        let var = id.name.as_str().to_string();
        let Some(start) = &d.init else { return bad(self) };
        let Some(a::Expression::BinaryExpression(test)) = &f.test else { return bad(self) };
        if test.operator != BinaryOperator::LessThan {
            return bad(self);
        }
        let a::Expression::Identifier(tl) = &test.left else { return bad(self) };
        if tl.name.as_str() != var {
            return bad(self);
        }
        let upd_ok = match &f.update {
            Some(a::Expression::UpdateExpression(u)) => {
                u.operator == UpdateOperator::Increment
                    && matches!(&u.argument, a::SimpleAssignmentTarget::AssignmentTargetIdentifier(i) if i.name.as_str() == var)
            }
            Some(a::Expression::AssignmentExpression(asg)) => {
                asg.operator == AssignmentOperator::Addition
                    && matches!(&asg.left, a::AssignmentTarget::AssignmentTargetIdentifier(i) if i.name.as_str() == var)
                    && matches!(&asg.right, a::Expression::NumericLiteral(n) if n.value == 1.0)
            }
            _ => false,
        };
        if !upd_ok {
            return bad(self);
        }
        if let Some(t) = &d.type_annotation {
            let ty = self.ty(&t.type_annotation);
            if ty != Ty::Int && ty != Ty::Unknown {
                self.err(
                    Diagnostic::new("MARMOT-E201", sp(t.span), "반복 변수는 int입니다").fix(format!("let {var} = 0")),
                );
            }
        }
        self.check_binding_name(&var, sp(id.span));
        let start = self.expr(start);
        let end = self.expr(&test.right);
        let body = self.body(&f.body);
        Some(StmtKind::ForRange { var, start, end, body })
    }

    fn switch(&mut self, sw: &a::SwitchStatement) -> StmtKind {
        let on = self.expr(&sw.discriminant);
        let mut cases: Vec<Case> = Vec::new();
        let mut default: Option<Block> = None;
        let mut pending: Vec<(String, Span)> = Vec::new();
        let mut pending_default = false;
        let n = sw.cases.len();
        for (i, c) in sw.cases.iter().enumerate() {
            let cspan = sp(c.span);
            match &c.test {
                Some(a::Expression::StringLiteral(s)) => match s.value.as_str() {
                    Some(v) => pending.push((v.to_string(), sp(s.span))),
                    None => self.err(Diagnostic::new("MARMOT-E213", sp(s.span), "짝 없는 서로게이트가 든 문자열")),
                },
                Some(other) => self.err(
                    Diagnostic::new("MARMOT-E208", sp(other.span()), "case에는 문자열 리터럴만 씁니다")
                        .ts("case에 아무 식이나 씁니다.")
                        .hint(
                            "switch는 문자열 리터럴 유니온이나 판별 유니온의 kind를 나눕니다. 다른 조건은 if로 씁니다.",
                        )
                        .fix("case \"paid\":"),
                ),
                None => pending_default = true,
            }
            if c.consequent.is_empty() {
                if i + 1 == n {
                    self.err(
                        Diagnostic::new("MARMOT-E208", cspan, "마지막 case에 본문이 없습니다")
                            .fix("case \"x\": return ...;"),
                    );
                }
                continue;
            }
            let mut body =
                if c.consequent.len() == 1 || matches!(c.consequent.get(1), Some(Statement::BreakStatement(_))) {
                    match &c.consequent[0] {
                        Statement::BlockStatement(b) => {
                            let mut out = self.block(&b.body);
                            if c.consequent.len() == 2 {
                                out.push(Stmt { kind: StmtKind::Break, span: sp(c.consequent[1].span()) });
                            }
                            out
                        }
                        _ => self.block(&c.consequent),
                    }
                } else {
                    self.block(&c.consequent)
                };
            if matches!(body.last(), Some(Stmt { kind: StmtKind::Break, .. })) {
                body.pop();
            } else if !block_exits(&body) && i + 1 != n {
                self.err(
                    Diagnostic::new("MARMOT-E208", cspan, "case가 아래로 흘러 내려갑니다")
                        .ts("break를 빼면 다음 case로 이어집니다.")
                        .hint("각 case는 return이나 break로 끝납니다. 같은 일을 하는 case는 case \"a\": case \"b\": 처럼 붙여 씁니다.")
                        .fix("break;"),
                );
            }
            if pending_default {
                if !pending.is_empty() {
                    self.err(Diagnostic::new("MARMOT-E208", cspan, "default와 case를 한 본문에 붙일 수 없습니다"));
                }
                if default.is_some() {
                    self.err(Diagnostic::new("MARMOT-E208", cspan, "default가 두 번 있습니다"));
                }
                default = Some(body);
                pending.clear();
                pending_default = false;
            } else {
                cases.push(Case { labels: std::mem::take(&mut pending), body, span: cspan });
            }
        }
        StmtKind::Switch { on, cases, default }
    }

    // ---------- expressions ----------

    fn expr(&mut self, e: &a::Expression) -> Expr {
        let span = sp(e.span());
        let kind = match e {
            a::Expression::BooleanLiteral(b) => ExprKind::Bool(b.value),
            a::Expression::NumericLiteral(n) => {
                return self.number(n.value, n.raw.map(|r| r.as_str()).unwrap_or(""), span, false)
            }
            a::Expression::StringLiteral(s) => match s.value.as_str() {
                Some(v) => ExprKind::Str(v.to_string()),
                None => {
                    self.err(Diagnostic::new("MARMOT-E213", span, "짝 없는 서로게이트가 든 문자열은 쓸 수 없습니다"));
                    ExprKind::Str(String::new())
                }
            },
            a::Expression::TemplateLiteral(t) => {
                let mut quasis = Vec::new();
                for q in &t.quasis {
                    match q.value.cooked.and_then(|c| c.as_str()) {
                        Some(c) => quasis.push(c.to_string()),
                        None => {
                            self.err(Diagnostic::new(
                                "MARMOT-E213",
                                sp(q.span),
                                "템플릿 문자열의 이스케이프가 잘못됐습니다",
                            ));
                            quasis.push(String::new());
                        }
                    }
                }
                let exprs = t.expressions.iter().map(|x| self.expr(x)).collect();
                ExprKind::Template { quasis, exprs }
            }
            a::Expression::RegExpLiteral(r) => {
                if !r.regex.flags.is_empty() {
                    self.err(
                        Diagnostic::new("MARMOT-E115", span, "정규식 플래그는 쓸 수 없습니다")
                            .ts("/x/g, /x/i 처럼 플래그를 붙입니다.")
                            .hint("플래그 없는 정규식만 됩니다. 대소문자는 먼저 toLowerCase()로 맞춥니다.")
                            .fix("/^[a-z]+$/.test(s.toLowerCase())"),
                    );
                }
                ExprKind::Regex { pattern: r.regex.pattern.text.as_str().to_string() }
            }
            a::Expression::Identifier(id) => {
                let name = id.name.as_str();
                // `Math.floor(x)`, `Number.isInteger(x)`, `Math.PI`: namespaces (the checker reads them)
                if FORBIDDEN_GLOBALS.contains(&name) && name != "Math" && name != "Number" {
                    self.err(global_diag(name, span));
                }
                ExprKind::Var(name.to_string())
            }
            a::Expression::NullLiteral(_) => {
                self.err(
                    Diagnostic::new("MARMOT-E101", span, "이 언어에는 null이 없습니다")
                        .ts("값이 없으면 null을 씁니다.")
                        .hint("없을 수 있는 값은 Option<T>입니다. 없음은 none(), 있음은 some(값)입니다.")
                        .fix("return none();"),
                );
                ExprKind::Var("null".into())
            }
            a::Expression::ThisExpression(_) if self.this == This::Method => ExprKind::Var("this".into()),
            a::Expression::ThisExpression(_) if self.this != This::Outside => {
                self.err(
                    Diagnostic::new("MARMOT-E119", span, "생성자 안에서는 this를 값으로 쓸 수 없습니다")
                        .ts("생성자에서 this를 넘기거나 메서드를 부릅니다.")
                        .hint("생성자는 필드를 정하기만 합니다. 필드는 정한 뒤 this.a로 읽습니다. 계산은 함수로 빼서 그 결과를 필드에 넣습니다.")
                        .fix("this.total = sum(items);"),
                );
                ExprKind::Var("this".into())
            }
            a::Expression::ThisExpression(_) | a::Expression::Super(_) => {
                self.err(
                    Diagnostic::new("MARMOT-E103", span, "this·super는 없습니다")
                        .hint("값은 매개변수로 받습니다.")
                        .fix("function rename(note: Note, title: string): Note { ... }"),
                );
                ExprKind::Var("this".into())
            }
            a::Expression::NewExpression(n)
                if matches!(&n.callee, a::Expression::Identifier(id)
                    if !matches!(id.name.as_str(), "Map" | "Set" | "Date" | "RegExp" | "Error")
                        && !FORBIDDEN_GLOBALS.contains(&id.name.as_str())) =>
            {
                let callee = self.text(sp(n.callee.span())).to_string();
                let targs: Vec<Ty> = match &n.type_arguments {
                    Some(ta) => ta.params.iter().map(|t| self.ty(t)).collect(),
                    None => Vec::new(),
                };
                let args = self.args(&n.arguments);
                ExprKind::Call { name: member_name(&callee, "new"), args, targs }
            }
            // `new Map<K, V>()` is an empty Map, `new Map(m)` a copy (TS copies the entries; a
            // value is copied anyway when one side changes it)
            a::Expression::NewExpression(n)
                if matches!(&n.callee, a::Expression::Identifier(id) if id.name.as_str() == "Map")
                    && n.arguments.len() <= 1
                    && !n.arguments.iter().any(|x| matches!(x, a::Argument::SpreadElement(_))) =>
            {
                let targs: Vec<Ty> = match &n.type_arguments {
                    Some(ta) => ta.params.iter().map(|t| self.ty(t)).collect(),
                    None => Vec::new(),
                };
                let args = self.args(&n.arguments);
                let name = if args.is_empty() { "map.empty" } else { "#map.copy" };
                ExprKind::StdCall { name: name.into(), args, targs }
            }
            a::Expression::NewExpression(n) => {
                let callee = self.text(sp(n.callee.span())).to_string();
                let (hint, fix) = match callee.as_str() {
                    "Map" => (
                        "new Map()은 빈 Map, new Map(m)은 복사입니다. 쌍의 배열로 만드는 것은 없습니다.",
                        "const counts = new Map<string, int>();",
                    ),
                    "Set" => (
                        "집합 대신 Map<string, boolean>이나 배열의 includes를 씁니다.",
                        "const seen: Map<string, boolean> = map.empty();",
                    ),
                    "Date" => ("시각은 clock: Clock 능력의 clock.nowMs()로 얻습니다.", "const now = clock.nowMs();"),
                    "RegExp" => ("정규식은 리터럴로 씁니다.", "/^[a-z]+$/.test(s)"),
                    "Error" => ("오류는 Result의 err(...)로 돌려줍니다.", "return err(\"INVALID\");"),
                    _ => ("값은 레코드 리터럴로 만듭니다.", "const p: Point = { x: 1, y: 2 };"),
                };
                self.err(
                    Diagnostic::new("MARMOT-E103", span, format!("new {callee}(...)는 없습니다"))
                        .ts("new로 객체를 만듭니다.")
                        .hint(hint)
                        .fix(fix),
                );
                ExprKind::Var("new".into())
            }
            a::Expression::ArrayExpression(arr) => {
                let mut items = Vec::new();
                for el in &arr.elements {
                    match el {
                        a::ArrayExpressionElement::SpreadElement(s) => {
                            items.push(ArrElem::Spread(self.expr(&s.argument)))
                        }
                        a::ArrayExpressionElement::Elision(el) => {
                            self.err(unsupported(sp(el.span), "빈 칸 있는 배열([1, , 2])"))
                        }
                        other => {
                            if let Some(x) = other.as_expression() {
                                items.push(ArrElem::Item(self.expr(x)));
                            }
                        }
                    }
                }
                ExprKind::Array(items)
            }
            a::Expression::ObjectExpression(o) => {
                let mut fields = Vec::new();
                for p in &o.properties {
                    match p {
                        a::ObjectPropertyKind::ObjectProperty(prop) => {
                            let Some(name) = self.prop_key(&prop.key) else { continue };
                            let value = self.expr(&prop.value);
                            fields.push(RecField::Field(name, value));
                        }
                        a::ObjectPropertyKind::SpreadProperty(s) => {
                            fields.push(RecField::Spread(self.expr(&s.argument)))
                        }
                        a::ObjectPropertyKind::MethodProperty(m) => self.err(
                            Diagnostic::new("MARMOT-E113", sp(m.span), "레코드에 메서드·get·set을 둘 수 없습니다")
                                .hint("동작은 모듈 맨 위 함수로 씁니다.")
                                .fix("function area(s: Shape): float { ... }"),
                        ),
                    }
                }
                ExprKind::Record(fields)
            }
            a::Expression::StaticMemberExpression(m)
                if matches!(m.object, a::Expression::ThisExpression(_)) && matches!(self.this, This::Ctor { .. }) =>
            {
                let f = m.property.name.as_str().to_string();
                if let This::Ctor { fields, assigned } = &self.this {
                    if !assigned.contains(&f) {
                        let msg = if fields.contains(&f) {
                            format!("필드 `{f}`를 정하기 전에 읽습니다")
                        } else {
                            format!("필드 `{f}`는 이 class에 없습니다")
                        };
                        self.err(
                            Diagnostic::new("MARMOT-E119", span, msg)
                                .hint("생성자에서는 먼저 this.필드 = 값; 으로 정하고 그 뒤에 읽습니다.")
                                .fix(format!("this.{f} = ...;")),
                        );
                    }
                }
                ExprKind::Var(format!("this.{f}"))
            }
            a::Expression::StaticMemberExpression(m) => {
                if m.optional {
                    self.optional_chain(span);
                }
                let obj = self.expr(&m.object);
                ExprKind::Field(Box::new(obj), m.property.name.as_str().to_string())
            }
            a::Expression::ComputedMemberExpression(m) => {
                if m.optional {
                    self.optional_chain(span);
                }
                let obj = self.expr(&m.object);
                let idx = self.expr(&m.expression);
                ExprKind::Index(Box::new(obj), Box::new(idx))
            }
            a::Expression::PrivateFieldExpression(_) => {
                self.err(Diagnostic::new("MARMOT-E103", span, "#private 필드는 없습니다"));
                ExprKind::Var("this".into())
            }
            a::Expression::CallExpression(c) => return self.call(c, span),
            a::Expression::ChainExpression(_) => {
                self.optional_chain(span);
                ExprKind::Var("undefined".into())
            }
            a::Expression::BinaryExpression(b) => {
                let op = match b.operator {
                    BinaryOperator::Addition => BinOp::Add,
                    BinaryOperator::Subtraction => BinOp::Sub,
                    BinaryOperator::Multiplication => BinOp::Mul,
                    BinaryOperator::Division => BinOp::Div,
                    BinaryOperator::Remainder => BinOp::Rem,
                    BinaryOperator::LessThan => BinOp::Lt,
                    BinaryOperator::LessEqualThan => BinOp::Le,
                    BinaryOperator::GreaterThan => BinOp::Gt,
                    BinaryOperator::GreaterEqualThan => BinOp::Ge,
                    BinaryOperator::StrictEquality => BinOp::Eq,
                    BinaryOperator::StrictInequality => BinOp::Ne,
                    BinaryOperator::Equality | BinaryOperator::Inequality => {
                        let strict = if b.operator == BinaryOperator::Equality { "===" } else { "!==" };
                        let mut d =
                            Diagnostic::new("MARMOT-E104", span, format!("`{}`는 없습니다", b.operator.as_str()))
                                .ts("==는 타입을 바꿔 가며 비교합니다 (\"1\" == 1 이 참).")
                                .hint(format!("항상 {strict}를 씁니다. 두 쪽 타입이 같아야 합니다."))
                                .fix(format!("a {strict} b"));
                        // the operator itself, between the operands (comments aside)
                        let (from, to) = (b.left.span().end as usize, b.right.span().start as usize);
                        if let Some(at) = self.src.get(from..to).and_then(|t| t.find(b.operator.as_str())) {
                            let at = (from + at) as u32;
                            d = d.edit(Edit::new(Span::new(at, at + 2)).t(strict));
                        }
                        self.err(d);
                        if b.operator == BinaryOperator::Equality {
                            BinOp::Eq
                        } else {
                            BinOp::Ne
                        }
                    }
                    BinaryOperator::In | BinaryOperator::Instanceof => {
                        self.err(
                            Diagnostic::new("MARMOT-E114", span, format!("`{}` 연산자는 없습니다", b.operator.as_str()))
                                .ts("값의 종류를 실행 중에 확인합니다.")
                                .hint("타입이 이미 정해져 있습니다. 갈래는 판별 유니온의 kind로 나눕니다. 사전 키는 m.has(k)입니다.")
                                .fix("if (shape.kind === \"circle\") { ... }"),
                        );
                        BinOp::Eq
                    }
                    other => {
                        self.err(unsupported(span, &format!("`{}` 연산자", other.as_str())));
                        BinOp::Add
                    }
                };
                let l = self.expr(&b.left);
                let r = self.expr(&b.right);
                ExprKind::Binary(op, Box::new(l), Box::new(r))
            }
            a::Expression::LogicalExpression(lg) => {
                let op = match lg.operator {
                    LogicalOperator::And => BinOp::And,
                    LogicalOperator::Or => BinOp::Or,
                    LogicalOperator::Coalesce => {
                        self.err(
                            Diagnostic::new("MARMOT-E101", span, "`??`는 없습니다")
                                .ts("null이나 undefined면 오른쪽 값을 씁니다.")
                                .hint("Option<T>는 unwrapOr(o, 기본값)으로 엽니다.")
                                .fix("unwrapOr(counts.get(word), 0)"),
                        );
                        BinOp::Or
                    }
                };
                let l = self.expr(&lg.left);
                let r = self.expr(&lg.right);
                ExprKind::Binary(op, Box::new(l), Box::new(r))
            }
            a::Expression::UnaryExpression(u) => match u.operator {
                UnaryOperator::UnaryNegation => {
                    if let a::Expression::NumericLiteral(n) = &u.argument {
                        return self.number(n.value, n.raw.map(|r| r.as_str()).unwrap_or(""), span, true);
                    }
                    ExprKind::Unary(UnOp::Neg, Box::new(self.expr(&u.argument)))
                }
                UnaryOperator::LogicalNot => ExprKind::Unary(UnOp::Not, Box::new(self.expr(&u.argument))),
                UnaryOperator::UnaryPlus => {
                    self.err(
                        Diagnostic::new("MARMOT-E204", span, "단항 +로 숫자로 바꿀 수 없습니다")
                            .ts("+\"42\"는 42가 됩니다.")
                            .hint("글을 정수로 바꾸려면 toInt(s), 결과는 Option<int>입니다.")
                            .fix("toInt(text)"),
                    );
                    return self.expr(&u.argument);
                }
                UnaryOperator::Typeof => {
                    self.err(
                        Diagnostic::new("MARMOT-E114", span, "typeof는 없습니다")
                            .ts("typeof x === \"string\"으로 종류를 확인합니다.")
                            .hint("타입이 이미 정해져 있습니다. 검증 전 JSON은 Json의 kind로 나눕니다.")
                            .fix("if (v.kind === \"string\") { ... }"),
                    );
                    ExprKind::Str(String::new())
                }
                UnaryOperator::Void => {
                    self.err(Diagnostic::new("MARMOT-E101", span, "void 연산자는 없습니다"));
                    ExprKind::Var("undefined".into())
                }
                UnaryOperator::Delete => {
                    let d = self.mutation_diag(span);
                    self.err(d);
                    ExprKind::Bool(true)
                }
                UnaryOperator::BitwiseNot => {
                    self.err(unsupported(span, "`~` 연산자"));
                    ExprKind::Int(0)
                }
            },
            a::Expression::UpdateExpression(_) => {
                self.err(
                    Diagnostic::new("MARMOT-E106", span, "식 안의 ++·--는 쓸 수 없습니다")
                        .hint("다시 묶기는 문장으로 씁니다.")
                        .fix("count = count + 1;"),
                );
                ExprKind::Int(0)
            }
            a::Expression::AssignmentExpression(_) => {
                self.err(
                    Diagnostic::new("MARMOT-E114", span, "식 안의 대입은 쓸 수 없습니다")
                        .hint("대입은 한 줄 문장으로 씁니다.")
                        .fix("x = 1;"),
                );
                ExprKind::Int(0)
            }
            a::Expression::ConditionalExpression(c) => {
                let t = self.expr(&c.test);
                let a1 = self.expr(&c.consequent);
                let b1 = self.expr(&c.alternate);
                ExprKind::Cond(Box::new(t), Box::new(a1), Box::new(b1))
            }
            a::Expression::ParenthesizedExpression(p) => return self.expr(&p.expression),
            a::Expression::ArrowFunctionExpression(_) | a::Expression::FunctionExpression(_) => {
                self.err(
                    Diagnostic::new("MARMOT-E113", span, "함수 값은 표준 함수의 인자로만 씁니다")
                        .ts("함수를 변수에 담거나 돌려줍니다.")
                        .hint("이름 있는 함수는 모듈 맨 위에 function으로 선언합니다. 화살표 함수는 items.map(...) 같은 호출의 인자로만 씁니다.")
                        .fix("function double(x: int): int { return x * 2; }"),
                );
                ExprKind::Int(0)
            }
            a::Expression::ClassExpression(_) => {
                self.err(
                    Diagnostic::new("MARMOT-E119", span, "class 식은 없습니다")
                        .fix("모듈 맨 위에 class 선언을 쓰세요."),
                );
                ExprKind::Int(0)
            }
            a::Expression::AwaitExpression(_) | a::Expression::YieldExpression(_) => {
                self.err(
                    Diagnostic::new("MARMOT-E109", span, "await·yield는 없습니다")
                        .hint("I/O는 동기처럼 씁니다.")
                        .fix("const text = fs.readText(path);"),
                );
                ExprKind::Int(0)
            }
            a::Expression::TSAsExpression(_)
            | a::Expression::TSSatisfiesExpression(_)
            | a::Expression::TSTypeAssertion(_)
            | a::Expression::TSNonNullExpression(_)
            | a::Expression::TSInstantiationExpression(_) => {
                self.err(
                    Diagnostic::new("MARMOT-E110", span, "타입 단언(as, !, satisfies, <T>x)은 없습니다")
                        .ts("as로 타입 검사기를 설득합니다.")
                        .hint("타입은 바꿀 수 없습니다. 변수에 타입을 적거나 Option·Json을 kind로 나눠 엽니다.")
                        .fix("const n: int = 0;"),
                );
                return match e {
                    a::Expression::TSAsExpression(x) => self.expr(&x.expression),
                    a::Expression::TSSatisfiesExpression(x) => self.expr(&x.expression),
                    a::Expression::TSNonNullExpression(x) => self.expr(&x.expression),
                    a::Expression::TSTypeAssertion(x) => self.expr(&x.expression),
                    _ => Expr::new(ExprKind::Int(0), span),
                };
            }
            a::Expression::SequenceExpression(_) => {
                self.err(unsupported(span, "쉼표 연산자"));
                ExprKind::Int(0)
            }
            a::Expression::TaggedTemplateExpression(_) => {
                self.err(unsupported(span, "태그 템플릿"));
                ExprKind::Int(0)
            }
            a::Expression::BigIntLiteral(_) => {
                self.err(
                    Diagnostic::new("MARMOT-E114", span, "BigInt 리터럴은 없습니다")
                        .hint("정수는 int(64비트), 더 큰 정확한 수는 decimal입니다.")
                        .fix("dec.lit(\"123456789012345678901\")"),
                );
                ExprKind::Int(0)
            }
            _ => {
                self.err(unsupported(span, "이 식"));
                ExprKind::Int(0)
            }
        };
        Expr::new(kind, span)
    }

    fn optional_chain(&mut self, span: Span) {
        self.err(
            Diagnostic::new("MARMOT-E101", span, "`?.`는 없습니다")
                .ts("값이 null·undefined면 undefined가 됩니다.")
                .hint("값은 항상 있습니다. 없을 수 있는 값은 Option<T>이고 kind로 엽니다.")
                .fix("if (found.kind === \"some\") { use(found.value); }"),
        );
    }

    fn number(&mut self, value: f64, raw: &str, span: Span, neg: bool) -> Expr {
        let is_float = !raw.starts_with("0x")
            && !raw.starts_with("0X")
            && (raw.contains('.') || raw.contains('e') || raw.contains('E'));
        let v = if neg { -value } else { value };
        if is_float {
            return Expr::new(ExprKind::Float(v), span);
        }
        // exact from the source text (an f64 loses digits past 2^53)
        let text: String = raw.chars().filter(|c| *c != '_').collect();
        let lower = text.to_ascii_lowercase();
        let parsed = if let Some(h) = lower.strip_prefix("0x") {
            i128::from_str_radix(h, 16).ok()
        } else if let Some(o) = lower.strip_prefix("0o") {
            i128::from_str_radix(o, 8).ok()
        } else if let Some(b) = lower.strip_prefix("0b") {
            i128::from_str_radix(b, 2).ok()
        } else {
            lower.parse::<i128>().ok()
        };
        match parsed.map(|n| if neg { -n } else { n }).and_then(|n| i64::try_from(n).ok()) {
            // TS reads the literal as a double: beyond 2^53 it may round
            Some(n) if v.fract() == 0.0 && (n as f64) as i128 != i128::from(n) => {
                let rounded = n as f64;
                let mut d = Diagnostic::new(
                    "MARMOT-E213",
                    span,
                    format!(
                        "TS에서 {}{raw}는 {rounded}가 됩니다 (2^53을 넘는 정수는 double이 정확히 담지 못함)",
                        if neg { "-" } else { "" }
                    ),
                )
                .ts("수는 double 하나라 큰 정수를 조용히 반올림합니다.")
                .hint("int는 TS 수가 정확히 담는 값만 씁니다. 더 큰 정확한 수는 decimal을 씁니다.");
                d = match i64::try_from(rounded as i128) {
                    // the value TS reads: same meaning, now written exactly
                    Ok(_) => d.edit(Edit::new(span).t(format!("{rounded}"))),
                    Err(_) => d.fix(format!("dec.lit(\"{n}\")")),
                };
                self.err(d);
                Expr::new(ExprKind::Int(0), span)
            }
            Some(n) if v.fract() == 0.0 => Expr::new(ExprKind::Int(n), span),
            _ => {
                self.err(
                    Diagnostic::new("MARMOT-E213", span, "int는 64비트 정수(−2^63 ~ 2^63−1)입니다")
                        .hint("더 큰 정확한 수는 decimal을 씁니다.")
                        .fix("dec.lit(\"123456789012345678901234567890\")"),
                );
                Expr::new(ExprKind::Int(0), span)
            }
        }
    }

    fn call(&mut self, c: &a::CallExpression, span: Span) -> Expr {
        if c.optional {
            self.optional_chain(span);
        }
        let targs: Vec<Ty> = match &c.type_arguments {
            Some(ta) => ta.params.iter().map(|t| self.ty(t)).collect(),
            None => Vec::new(),
        };
        let args = self.args(&c.arguments);
        let kind = match &c.callee {
            a::Expression::Identifier(id) => {
                let name = id.name.as_str();
                if FORBIDDEN_GLOBALS.contains(&name) {
                    let mut d = global_diag(name, sp(id.span));
                    // `String(x)` is the template `${x}` (both use ToString)
                    if let (true, [arg]) = (name == "String", c.arguments.as_slice()) {
                        if !matches!(arg, a::Argument::SpreadElement(_)) {
                            d = d.edit(Edit::new(span).t("`${").s(sp(arg.span())).t("}`"));
                        }
                    }
                    self.err(d);
                }
                ExprKind::Call { name: name.to_string(), args, targs }
            }
            a::Expression::StaticMemberExpression(m) => {
                if m.optional {
                    self.optional_chain(span);
                }
                let recv = self.expr(&m.object);
                ExprKind::Method { recv: Box::new(recv), name: m.property.name.as_str().to_string(), args, targs }
            }
            a::Expression::Super(_) => {
                self.err(Diagnostic::new("MARMOT-E103", span, "super는 없습니다"));
                ExprKind::Int(0)
            }
            other => {
                self.err(
                    Diagnostic::new("MARMOT-E113", sp(other.span()), "함수 값을 부를 수 없습니다")
                        .hint("모듈 맨 위에 선언한 함수나 표준 함수만 부릅니다.")
                        .fix("doThing(x)"),
                );
                ExprKind::Int(0)
            }
        };
        Expr::new(kind, span)
    }

    fn args(&mut self, arguments: &[a::Argument]) -> Vec<Expr> {
        let mut args = Vec::new();
        for arg in arguments {
            match arg {
                a::Argument::SpreadElement(s) => self.err(unsupported(sp(s.span), "인자 펼치기(...args)")),
                a::Argument::ArrowFunctionExpression(f) => args.push(self.lambda(f)),
                other => {
                    if let Some(x) = other.as_expression() {
                        args.push(self.expr(x));
                    }
                }
            }
        }
        args
    }

    fn lambda(&mut self, f: &a::ArrowFunctionExpression) -> Expr {
        let span = sp(f.span);
        if f.r#async {
            self.err(Diagnostic::new("MARMOT-E109", span, "async 화살표 함수는 없습니다"));
        }
        if f.type_parameters.is_some() {
            self.generics(span);
        }
        let params = self.params(&f.params, false);
        let ret = f.return_type.as_ref().map(|t| self.ty(&t.type_annotation));
        let body = match &f.body {
            a::ArrowFunctionBody::FunctionBody(b) => LambdaBody::Block(self.block(&b.statements)),
            other => match other.as_expression() {
                Some(x) => LambdaBody::Expr(Box::new(self.expr(x))),
                None => LambdaBody::Block(Vec::new()),
            },
        };
        Expr::new(ExprKind::Lambda { params, ret, body }, span)
    }
}

/// Does this block always leave by `return` or `continue` (syntactically)?
/// Whether a statement (outside arrow functions) contains `return`.
fn stmt_returns(s: &Stmt) -> bool {
    match &s.kind {
        StmtKind::Return(_) => true,
        StmtKind::If { then, els, .. } => then.iter().any(stmt_returns) || els.iter().flatten().any(stmt_returns),
        StmtKind::Switch { cases, default, .. } => {
            cases.iter().flat_map(|c| c.body.iter()).any(stmt_returns) || default.iter().flatten().any(stmt_returns)
        }
        StmtKind::ForOf { body, .. } | StmtKind::ForRange { body, .. } => body.iter().any(stmt_returns),
        _ => false,
    }
}

pub fn block_exits(b: &Block) -> bool {
    b.iter().any(stmt_exits)
}

fn stmt_exits(s: &Stmt) -> bool {
    match &s.kind {
        StmtKind::Return(_) | StmtKind::Continue => true,
        StmtKind::If { then, els: Some(e), .. } => block_exits(then) && block_exits(e),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codes(src: &str) -> Vec<&'static str> {
        parse_and_lower("t.marmot.ts", src).diags.iter().map(|d| d.code).collect()
    }

    #[test]
    fn accepts_plain_subset() {
        let src = r#"
type State = "A" | "B";
type Line = { sku: string; qty: int };
export function f(lines: Line[], s: State): Result<int, "EMPTY"> {
  let total = 0;
  for (const l of lines) { total = total + l.qty; }
  for (let i = 0; i < 3; i++) { total += i; }
  switch (s) { case "A": return ok(total); case "B": { return err("EMPTY"); } }
}
"#;
        assert_eq!(codes(src), Vec::<&str>::new());
    }

    #[test]
    fn rejects_forbidden_syntax_with_codes() {
        let cases: &[(&str, &str)] = &[
            ("function f(x: any): int { return 1; }", "MARMOT-E100"),
            ("function f(): int { const x = null; return 1; }", "MARMOT-E101"),
            ("function f(x: Option<int>): int { return x?.value; }", "MARMOT-E101"),
            ("function f(): int { throw 1; }", "MARMOT-E102"),
            ("class A extends B {}", "MARMOT-E119"),
            ("interface A { x: int }", "MARMOT-E103"),
            ("function f(a: int): boolean { return a == 1; }", "MARMOT-E104"),
            ("function f(a: number): int { return 1; }", "MARMOT-E105"),
            ("function f(a: int[]): int { a.push(1); return 1; }", ""),
            ("type P = { x: int }; type Q = { p: P }; function f(q: Q): int { q.p.x = 1; return 1; }", "MARMOT-E106"),
            ("function f(): int { return parseInt(\"1\"); }", "MARMOT-E108"),
            ("async function f(): int { return 1; }", "MARMOT-E109"),
            ("enum E { A }", "MARMOT-E110"),
            ("function f(a: int): int { return a as int; }", "MARMOT-E110"),
            ("import { x } from \"y\";", "MARMOT-E111"),
            ("function f(): int { var x = 1; return x; }", "MARMOT-E112"),
            ("const g = (x: int) => x;", "MARMOT-E113"),
            ("function f(): boolean { return /a/g.test(\"a\"); }", "MARMOT-E115"),
            ("function f<T extends string>(x: T): T { return x; }", "MARMOT-E116"),
            ("function f(: int {", "MARMOT-E199"),
            ("function f(): int { console.log(1); return 1; }", "MARMOT-E300"),
            ("function f(): int { while (true) {} return 1; }", "MARMOT-E400"),
            ("function f(): int { for (let i = 0; i < 3; i += 2) {} return 1; }", "MARMOT-E402"),
        ];
        for (src, want) in cases {
            let got = codes(src);
            if want.is_empty() {
                continue;
            }
            assert!(got.contains(want), "{src}: want {want}, got {got:?}");
        }
    }

    #[test]
    fn switch_fallthrough_is_reported() {
        let src = r#"type S = "a" | "b";
function f(s: S): int { let n = 0; switch (s) { case "a": n = 1; case "b": return 2; } return n; }"#;
        assert!(codes(src).contains(&"MARMOT-E208"));
    }
}
