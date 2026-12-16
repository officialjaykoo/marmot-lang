//! import/export: several files, cycles, and checks that cross file boundaries.

use std::collections::HashMap;

fn check(files: &[(&str, &str)]) -> marmot::program::Program {
    let map: HashMap<String, String> = files.iter().map(|(p, s)| (p.to_string(), s.to_string())).collect();
    let read = |p: &str| map.get(p).cloned().ok_or_else(|| "missing".to_string());
    marmot::check_program(files[0].0, &read).expect("entry readable")
}

fn codes(p: &marmot::program::Program) -> Vec<(String, &'static str)> {
    p.files.iter().zip(p.diags.iter()).flat_map(|(f, ds)| ds.iter().map(|d| (f.id.clone(), d.code))).collect()
}

const LIB: &str = r#"
export type Line = { sku: string; qty: int };
type Secret = { x: int };
export function total(lines: Line[]): int {
  let n = 0;
  for (const l of lines) {
    n = n + l.qty;
  }
  return n;
}
export function save(fs: Fs, text: string): Result<int, FsError> {
  return fs.writeString("out.txt", text);
}
function hidden(): int {
  return 1;
}
export const LIMIT = 10;
"#;

#[test]
fn imports_types_functions_and_consts() {
    let p = check(&[
        (
            "app/main.marmot.ts",
            r#"
import { Line, total, save, LIMIT } from "./lib/lines.marmot.ts";
type Line2 = { sku: string };
export function main(cli: Cli, fs: Fs): Exit {
  const lines: Line[] = [{ sku: "a", qty: 2 }];
  const saved = save(fs, `${total(lines)}`);
  if (saved.kind === "err") return { code: 1, stdout: "", stderr: saved.error };
  return { code: total(lines) > LIMIT ? 1 : 0, stdout: "", stderr: "" };
}
"#,
        ),
        ("app/lib/lines.marmot.ts", LIB),
    ]);
    assert!(codes(&p).is_empty(), "{:?}", p.diags);
    let ids: Vec<&str> = p.files.iter().map(|f| f.id.as_str()).collect();
    assert_eq!(ids, vec!["main.marmot.ts", "lib/lines.marmot.ts"]);
    // imports are checked before the files that use them
    assert_eq!(p.order, vec![1, 0]);
}

#[test]
fn import_errors() {
    let main = |body: &str| format!("{body}\nexport function f(): int {{ return 0; }}\n");
    let cases: &[(&str, &str)] = &[
        (r#"import { hidden } from "./lib.marmot.ts";"#, "MARMOT-E118"),
        (r#"import { nothing } from "./lib.marmot.ts";"#, "MARMOT-E118"),
        (r#"import { total } from "./missing.marmot.ts";"#, "MARMOT-E118"),
        (r#"import { total as t } from "./lib.marmot.ts";"#, "MARMOT-E111"),
        (r#"import * as lib from "./lib.marmot.ts";"#, "MARMOT-E111"),
        (r#"import { total } from "lodash";"#, "MARMOT-E111"),
        (r#"import { total } from "./lib.marmot.ts"; function total(): int { return 0; }"#, "MARMOT-E214"),
    ];
    for (imp, code) in cases {
        let src = main(imp);
        let p = check(&[("main.marmot.ts", &src), ("lib.marmot.ts", LIB)]);
        let got = codes(&p);
        assert!(got.iter().any(|(_, c)| c == code), "want {code} for {imp}, got {got:?}");
    }
}

#[test]
fn checks_cross_file_boundaries() {
    // wrong argument type for an imported function
    let p = check(&[
        ("main.marmot.ts", "import { total } from \"./lib.marmot.ts\";\nfunction f(): int { return total([1, 2]); }\n"),
        ("lib.marmot.ts", LIB),
    ]);
    assert!(codes(&p).iter().any(|(f, c)| f == "main.marmot.ts" && *c == "MARMOT-E201"), "{:?}", codes(&p));
    // a capability can only come from the caller's own parameters
    let p = check(&[
        (
            "main.marmot.ts",
            "import { save } from \"./lib.marmot.ts\";\nfunction f(): int { const r = save(fs, \"x\"); return 0; }\n",
        ),
        ("lib.marmot.ts", LIB),
    ]);
    assert!(!codes(&p).is_empty(), "using fs without having it must fail");
    // same type name in two files is fine; they are different types
    let p = check(&[
        (
            "main.marmot.ts",
            "import { total } from \"./lib.marmot.ts\";\ntype Line = { name: string };\nfunction f(l: Line): int { return total([{ sku: l.name, qty: 1 }]); }\n",
        ),
        ("lib.marmot.ts", LIB),
    ]);
    assert!(codes(&p).is_empty(), "{:?}", codes(&p));
    let p = check(&[
        ("main.marmot.ts", "import { total } from \"./lib.marmot.ts\";\ntype Line = { name: string };\nfunction f(l: Line): int { return total([l]); }\n"),
        ("lib.marmot.ts", LIB),
    ]);
    assert!(codes(&p).iter().any(|(_, c)| *c == "MARMOT-E201"), "{:?}", codes(&p));
}

#[test]
fn cycles_and_recursion_across_files() {
    let p = check(&[
        ("a.marmot.ts", "import { b } from \"./b.marmot.ts\";\nexport function a(): int { return b(); }\n"),
        ("b.marmot.ts", "import { a } from \"./a.marmot.ts\";\nexport function b(): int { return a(); }\n"),
    ]);
    let got = codes(&p);
    assert!(got.contains(&("b.marmot.ts".to_string(), "MARMOT-E117")), "{got:?}");
    let msg = p.diags[1].iter().find(|d| d.code == "MARMOT-E117").map(|d| d.message.clone()).unwrap_or_default();
    assert!(msg.contains("a.marmot.ts -> b.marmot.ts -> a.marmot.ts"), "{msg}");

    // imports never form a cycle, so a call chain through files always ends
    let p = check(&[
        (
            "main.marmot.ts",
            "import { ping } from \"./ping.marmot.ts\";\nexport function start(n: int): int { return ping(n); }\n",
        ),
        (
            "ping.marmot.ts",
            "import { pong } from \"./pong.marmot.ts\";\nexport function ping(n: int): int { return pong(n); }\n",
        ),
        ("pong.marmot.ts", "export function pong(n: int): int { return n; }\n"),
    ]);
    assert!(codes(&p).is_empty(), "{:?}", codes(&p));
}
