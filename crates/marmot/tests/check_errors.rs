//! Each verifier rule rejects a small program with its error code (and nothing else crashes).

/// The checker with every official feature on (the packages' own tests build and run programs).
fn check_source(file: &str, src: &str) -> marmot::Checked {
    marmot::check_source_ext(file, src, &marmot::program::Extensions::all_official())
}

fn codes(src: &str) -> Vec<&'static str> {
    check_source("t.marmot.ts", src).diags.iter().map(|d| d.code).collect()
}

fn assert_code(src: &str, code: &str) {
    let got = codes(src);
    assert!(got.contains(&code), "want {code}\n--- source ---\n{src}\n--- got --- {got:?}");
}

fn assert_clean(src: &str) {
    let d = check_source("t.marmot.ts", src).diags;
    assert!(
        d.is_empty(),
        "want no errors\n--- source ---\n{src}\n--- got --- {:?}",
        d.iter().map(|d| (d.code, &d.message)).collect::<Vec<_>>()
    );
}

const PRELUDE: &str = r#"
type Point = { x: int; y: int };
type Shape = { kind: "circle"; r: float } | { kind: "square"; side: float };
type Mode = "on" | "off";
"#;

fn with_prelude(body: &str) -> String {
    format!("{PRELUDE}\n{body}")
}

#[test]
fn names_and_types() {
    let cases: &[(&str, &str)] = &[
        ("function f(): int { return missing; }", "MARMOT-E200"),
        ("function f(): Nope { return 1; }", "MARMOT-E200"),
        ("function f(): int { const x: int = \"a\"; return x; }", "MARMOT-E201"),
        ("function f(): int { return 1 / 2; }", "MARMOT-E201"),
        ("function f(a: int): int { return a * 1.5; }", "MARMOT-E201"),
        ("function f(a: decimal, b: decimal): decimal { return a + b; }", "MARMOT-E203"),
        ("function f(a: decimal, b: decimal): boolean { return a < b; }", "MARMOT-E203"),
        ("function f(xs: int[]): string { return \"n=\" + xs; }", "MARMOT-E204"),
        ("function f(p: Point): int { if (p) { return 1; } return 0; }", "MARMOT-E204"),
        ("function f(a: string | undefined): boolean { return a || false; }", "MARMOT-E204"),
        ("function f(d: decimal): string { return `${d}`; }", "MARMOT-E204"),
        ("function f(p: Point): int { return p.z; }", "MARMOT-E205"),
        ("function f(xs: int[]): int { const k = xs.keys(); return 0; }", "MARMOT-E205"),
        ("function f(o: Option<int>): int { return o.value; }", "MARMOT-E206"),
        ("function f(r: Result<int, string>): int { return r.value; }", "MARMOT-E206"),
        ("function f(s: Shape): float { return s.r; }", "MARMOT-E206"),
        ("function g(): Result<int, string> { return ok(1); } function f(): int { g(); return 1; }", "MARMOT-E207"),
        ("function f(m: Mode): int { switch (m) { case \"on\": return 1; } }", "MARMOT-E208"),
        ("function f(m: Mode): int { switch (m) { case \"on\": return 1; default: return 0; } }", "MARMOT-E208"),
        ("function f(s: string): int { switch (s) { case \"a\": return 1; } return 0; }", "MARMOT-E208"),
        ("function f(m: Mode): int { switch (m) { case \"on\": return 1; case \"of\": return 0; case \"off\": return 2; } }", "MARMOT-E208"),
        ("function f(a: Point, b: Point): boolean { return a === b; }", "MARMOT-E209"),
        ("function f(a: int[], b: int[]): boolean { return a === b; }", "MARMOT-E209"),
        ("function f(): int { const x = 1; x = 2; return x; }", "MARMOT-E210"),
        ("function f(n: int): int { n = 2; return n; }", "MARMOT-E210"),
        ("function f(): int { const xs = []; return 0; }", "MARMOT-E211"),
        ("function f(): int { const o = none(); return 0; }", "MARMOT-E211"),
        ("function g(a: int): int { return a; } function f(): int { return g(1, 2); }", "MARMOT-E212"),
        ("function f(): decimal { return dec.lit(\"1.2.3\"); }", "MARMOT-E213"),
        ("function f(): int { const a = 1; const a = 2; return a; }", "MARMOT-E214"),
        ("type Option = { x: int };", "MARMOT-E214"),
        ("function f(xs: int[]): int[] { xs.push(1); return xs; }", "MARMOT-E106"),
        ("function f(m: Map<string, int>): int { m.set(\"a\", 1); return 0; }", "MARMOT-E106"),
        ("function f(xs: int[]): int[] { return xs.sort((a, b) => a - b); }", "MARMOT-E106"),
        ("function f(s: string): string { return s[0]; }", "MARMOT-E107"),
        ("function f(s: string): Option<string> { return s[0]; }", "MARMOT-E107"),
        ("function f(m: Mode): boolean { return m === \"onn\"; }", "MARMOT-E201"),
        ("function f(p: Point): Point { return { x: 1 }; }", "MARMOT-E201"),
        ("function f(p: Point): Point { return { x: 1, y: 2, z: 3 }; }", "MARMOT-E201"),
        ("function f(x: int): Option<int> { return \"a\"; }", "MARMOT-E201"),
        ("function f(): int { const r = /a/; return 0; }", "MARMOT-E115"),
        ("function f(): int { 1 + 2; return 0; }", "MARMOT-E114"),
    ];
    for (body, code) in cases {
        assert_code(&with_prelude(body), code);
    }
}

#[test]
fn effects_and_termination() {
    let cases: &[(&str, &str)] = &[
        ("function f(fs: Fs): int { const g = fs; return 0; }", "MARMOT-E301"),
        ("type Deps = { fs: Fs };", "MARMOT-E302"),
        ("function f(fs: Fs): Fs { return fs; }", "MARMOT-E301"),
        ("function f(fs: Fs): int[] { const xs = [fs]; return []; }", "MARMOT-E301"),
        ("function f(x: int): int { if (x > 0) { return 1; } }", "MARMOT-E404"),
        ("function f(xs: int[]): int[] { return xs.map((x) => { if (x > 0) { return x; } }); }", "MARMOT-E404"),
        ("function f(fs: Fs): int { fs.writeString(\"a\", \"b\"); return 0; }", "MARMOT-E207"),
        ("function f(n: Net): int { return 0; } function g(): int { const d = Date.now(); return 0; }", "MARMOT-E300"),
    ];
    for (body, code) in cases {
        assert_code(&with_prelude(body), code);
    }
}

#[test]
fn narrowing_and_inference_are_accepted() {
    assert_clean(&with_prelude(
        r#"
function area(s: Shape): float {
  switch (s.kind) {
    case "circle":
      return 3.14 * s.r * s.r;
    case "square":
      return s.side * s.side;
  }
}
function first(xs: int[]): int {
  const head = xs[0];
  if (head.kind === "none") {
    return 0;
  }
  return head.value;
}
function either(o: Option<int>, p: Option<int>): int {
  if (o.kind === "none" || p.kind === "none") return 0;
  return o.value + p.value;
}
function ternary(o: Option<string>): string {
  return o.kind === "some" && o.value !== "" ? o.value : "empty";
}
function counts(words: string[]): Map<string, int> {
  let m: Map<string, int> = map.empty();
  for (const w of words) {
    m = map.set(m, w, unwrapOr(m.get(w), 0) + 1);
  }
  return m;
}
function sum(m: Map<string, int>): int {
  let total = 0;
  for (const [k, v] of m) {
    total += v;
  }
  for (let i = 0; i < 3; i++) {
    total = total + i;
  }
  for (const i of range(0, 2)) {
    total++;
  }
  return total;
}
function parse(text: string): Result<int, "BAD"> {
  const n = toInt(text);
  if (n.kind === "none") return err("BAD");
  return ok(n.value);
}
function chain(text: string): Result<int, "BAD"> {
  const r = parse(text);
  if (r.kind === "err") return r;
  return ok(r.value * 2);
}
function sameMode(a: Mode, b: Mode): boolean {
  return a === b && equals({ x: 1, y: 2 }, { x: 1, y: 2 });
}
"#,
    ));
}

/// Common mistakes seeded into a correct program must each be caught.
#[test]
fn seeded_mistakes_in_a_correct_program_are_caught() {
    let good = r#"
type Item = { sku: string; qty: int; price: decimal };
type Err = "EMPTY" | "BAD_QTY";
export function total(items: Item[], coupon: Option<string>): Result<decimal, Err> {
  if (items.length === 0) {
    return err("EMPTY");
  }
  let sum = dec.fromInt(0);
  for (const it of items) {
    if (it.qty < 1) {
      return err("BAD_QTY");
    }
    sum = dec.add(sum, dec.mul(dec.fromInt(it.qty), it.price));
  }
  if (coupon.kind === "some" && coupon.value === "HALF") {
    return ok(dec.mul(sum, dec.lit("0.5")));
  }
  return ok(sum);
}
"#;
    assert_clean(good);
    let seeds: &[(&str, &str, &str)] = &[
        ("return err(\"EMPTY\");", "return err(\"EMPTYY\");", "MARMOT-E201"),
        ("coupon.kind === \"some\" && coupon.value === \"HALF\"", "coupon.value === \"HALF\"", "MARMOT-E206"),
        ("dec.add(sum, dec.mul(dec.fromInt(it.qty), it.price))", "sum + it.qty * it.price", "MARMOT-E203"),
        ("if (it.qty < 1) {", "if (it) {", "MARMOT-E204"),
        ("  return ok(sum);\n}", "}", "MARMOT-E404"),
        ("Option<string>", "string | null | undefined", "MARMOT-E101"),
        ("let sum = dec.fromInt(0);", "const sum = dec.fromInt(0);", "MARMOT-E210"),
        ("for (const it of items) {", "for (const it in items) {", "MARMOT-E402"),
        ("return err(\"BAD_QTY\");", "throw \"BAD_QTY\";", "MARMOT-E201"),
        ("items.length === 0", "items.length == 0", "MARMOT-E104"),
    ];
    for (from, to, code) in seeds {
        assert!(good.contains(from), "seed source not found: {from}");
        assert_code(&good.replacen(from, to, 1), code);
    }
}

#[test]
fn recursion_and_entry_shapes() {
    let cases: &[(&str, &str)] = &[
        // self-recursion needs a shrinking argument (E405); so does a cycle of functions
        ("function f(n: int): int { return f(n - 1); }", "MARMOT-E405"),
        ("function a(n: int): int { return b(n); }\nfunction b(n: int): int { return a(n); }", "MARMOT-E405"),
        ("function a(xs: int[]): int[] { return xs.map((x) => a([x]).length); }", "MARMOT-E405"),
        ("export function main(fs: Fs): Exit { return { code: 0, stdout: \"\", stderr: \"\" }; }", "MARMOT-E215"),
        ("export function main(cli: Cli): int { return 0; }", "MARMOT-E215"),
        (
            "export function main(cli: Cli, x: int): Exit { return { code: x, stdout: \"\", stderr: \"\" }; }",
            "MARMOT-E215",
        ),
        // HTTP server entry: first parameter HttpRequest, the rest capabilities, returns HttpResponse
        ("export function handle(req: HttpRequest, n: int): HttpResponse { return { status: 200, body: json.encode(n) }; }", "MARMOT-E215"),
        ("export function handle(req: HttpRequest): Exit { return { code: 0, stdout: \"\", stderr: \"\" }; }", "MARMOT-E215"),
    ];
    for (body, code) in cases {
        assert_code(&with_prelude(body), code);
    }
    let msg = check_source(
        "t.marmot.ts",
        "function a(n: int): int { return b(n); }\nfunction b(n: int): int { return a(n); }",
    )
    .diags
    .into_iter()
    .find(|d| d.code == "MARMOT-E405")
    .map(|d| d.message)
    .unwrap_or_default();
    assert!(msg.contains("a, b") && msg.contains("b(n)"), "functions of the cycle missing: {msg}");
    assert_clean(&with_prelude(
        r#"
export function main(cli: Cli, fs: Fs): Exit {
  return { code: cli.args.length, stdout: "", stderr: "" };
}
function twice(n: int): int {
  return n + n;
}
function four(n: int): int {
  return twice(twice(n));
}
"#,
    ));
}

/// Self-recursion is accepted when one argument shrinks on every self-call (found by the checker,
/// or written as `decreases(…)`), and rejected (E405) with the argument named otherwise.
#[test]
fn decreasing_recursion() {
    let tree = "type Tree = { kind: \"leaf\"; value: int } | { kind: \"node\"; left: Tree; right: Tree };\n\
                type Dir = { name: string; subdirs: Dir[] };\n\
                type List = { head: int; tail: Option<List> };\n";
    let accepted = [
        // a child of a union, narrowed by switch / if
        "function sum(t: Tree): int { switch (t.kind) { case \"leaf\": return t.value; case \"node\": return sum(t.left) + sum(t.right); } }",
        "function depth(t: Tree): int { if (t.kind === \"node\") { return 1 + depth(t.left); } return 0; }",
        // elements of an array field: arrow function, for...of, reduce
        "function count(d: Dir): int { return 1 + d.subdirs.map((s) => count(s)).reduce((a, b) => a + b, 0); }",
        "function names(d: Dir): string[] { let out = [d.name]; for (const s of d.subdirs) { out = [...out, ...names(s)]; } return out; }",
        "function count2(d: Dir): int { return d.subdirs.reduce((acc, s) => acc + count2(s), 1); }",
        // an Option field's value, through a const
        "function len(l: List): int { const t = l.tail; if (t.kind === \"some\") { return 1 + len(t.value); } return 1; }",
        // shorter array / string after a length check
        "function total(xs: int[]): int { if (xs.length === 0) { return 0; } return unwrapOr(xs.at(0), 0) + total(xs.slice(1)); }",
        "function rev(s: string): string { return s === \"\" ? \"\" : `${rev(s.slice(1))}${s.charAt(0)}`; }",
        "function initLen(xs: int[]): int { return xs.length > 0 ? 1 + initLen(xs.slice(0, -1)) : 0; }",
        // int guarded >= 0 / > 0, then n - 1 / n - 2
        "function fact(n: int): int { if (n <= 0) { return 1; } return n * fact(n - 1); }",
        "function fib(n: int): int { return n < 2 ? n : fib(n - 1) + fib(n - 2); }",
        "function even(n: int): boolean { return n <= 0 || !even(n - 1); }",
        // counting up to a bound
        "function upto(i: int, hi: int): int { if (i >= hi) { return 0; } return 1 + upto(i + 1, hi); }",
        "function lenFrom(xs: int[], i: int): int { return i < xs.length ? 1 + lenFrom(xs, i + 1) : 0; }",
        // halving, splitting a range, remainder
        "function bits(n: int): int { return n >= 1 ? 1 + bits(intDiv(n, 2)) : 0; }",
        "function find(xs: int[], t: int, lo: int, hi: int): int { if (lo >= hi) { return -1; } const mid = lo + intDiv(hi - lo, 2); const v = unwrapOr(xs.at(mid), 0); if (v === t) { return mid; } return v < t ? find(xs, t, mid + 1, hi) : find(xs, t, lo, mid); }",
        "function gcd(a: int, b: int): int { if (b <= 0) { return a; } return gcd(b, a % b); }",
        // a written measure the checker does not guess (two indexes move)
        "function merge(xs: int[], ys: int[], i: int, j: int): int[] { decreases(xs.length + ys.length - i - j); if (i >= xs.length || j >= ys.length) { return []; } return unwrapOr(xs.at(i), 0) < unwrapOr(ys.at(j), 0) ? merge(xs, ys, i + 1, j) : merge(xs, ys, i, j + 1); }",
    ];
    for src in accepted {
        assert_clean(&with_prelude(&format!("{tree}{src}")));
    }
    // (source, words the message must contain: the call and the argument)
    let rejected: &[(&str, &[&str])] = &[
        ("function f(n: int): int { return n === 0 ? 0 : f(n - 1); }", &["f(n - 1)", "`n`", "n >= 0"]),
        ("function f(n: int): int { if (n > 10) { return 0; } return f(n + 1); }", &["f(n + 1)", "`n`", "does not decrease"]),
        ("function f(n: int, s: string): int { return f(n, s); }", &["f(n, s)", "`n`", "`s`", "passed unchanged"]),
        ("function f(xs: int[]): int { return f(xs.slice(1)); }", &["f(xs.slice(1))", "`xs`", "xs.length >= 1"]),
        ("function f(t: Tree): int { return t.kind === \"node\" ? f(t) : 0; }", &["f(t)", "`t`", "passed unchanged"]),
        ("function f(a: Tree, b: Tree): int { return a.kind === \"node\" ? f(b, a.left) : 0; }", &["f(b, a.left)", "`b`", "`a.left`"]),
        ("function f(a: int, b: int): int { if (a <= 0 || b <= 0) { return 0; } return f(a - 1, b + 1) + f(a + 1, b - 1); }", &["different arguments"]),
        ("function f(lo: int, hi: int): int { decreases(hi - lo); if (lo >= hi) { return 0; } return f(lo, hi + 1); }", &["f(lo, hi + 1)", "decreases(hi - lo)"]),
        ("function f(n: int): int { decreases(n); return f(n - 1); }", &["f(n - 1)", "n >= 0"]),
        ("function f(n: int): int { if (n <= 0) { return 0; } decreases(n); return f(n - 1); }", &["first statement"]),
        ("function g(n: int): int { return decreases(n); }", &["first statement"]),
        ("function f(xs: int[]): int { decreases(xs.at(0)); return 0; }", &["cannot read"]),
        ("function ack(m: int, n: int): int { if (m <= 0) { return n + 1; } if (n <= 0) { return ack(m - 1, 1); } return ack(m - 1, ack(m, n - 1)); }", &["different arguments"]),
    ];
    for (src, words) in rejected {
        let diags = check_source("t.marmot.ts", &with_prelude(&format!("{tree}{src}"))).diags;
        let msg = diags.iter().find(|d| d.code == "MARMOT-E405").map(|d| d.message.clone());
        let Some(msg) = msg else { panic!("no MARMOT-E405 for {src}: {diags:?}") };
        for w in *words {
            assert!(msg.contains(w), "message for {src} lacks {w}: {msg}");
        }
    }
}

/// Functions that call each other: one parameter position has to get smaller at every call
/// between them (a warning when it is not shown; an error when no path of any returns).
#[test]
fn mutual_recursion() {
    let tree = "type Tree = { value: int; kids: Forest };\ntype Forest = { items: Tree[] };\n";
    let accepted = [
        "function isEven(n: int): boolean { if (n <= 0) { return n === 0; } return isOdd(n - 1); }\nfunction isOdd(n: int): boolean { if (n <= 0) { return false; } return isEven(n - 1); }",
        "function sumTree(t: Tree): int { return t.value + sumForest(t.kids); }\nfunction sumForest(f: Forest): int { let s = 0; for (const t of f.items) { s += sumTree(t); } return s; }",
        // not shown to end, but one function has a base case: a warning, not an error
        "function c(n: int): int { if (n > 100) { return 0; } return d(n + 1); }\nfunction d(n: int): int { return c(n); }",
        // three functions, a length measure
        "function a(xs: int[]): int { return xs.length === 0 ? 0 : b(xs.slice(1)); }\nfunction b(xs: int[]): int { return xs.length === 0 ? 1 : c(xs.slice(1)); }\nfunction c(xs: int[]): int { return xs.length === 0 ? 2 : a(xs.slice(1)); }",
    ];
    for src in accepted {
        let diags = check_source("t.marmot.ts", &with_prelude(&format!("{tree}{src}"))).diags;
        let bad: Vec<_> =
            diags.iter().filter(|d| d.code == "MARMOT-E405" && !d.warning || d.code == "MARMOT-E401").collect();
        assert!(bad.is_empty(), "{src}: {bad:?}");
    }
    // (source, is it an error?, words)
    let rejected: &[(&str, bool, &[&str])] = &[
        ("function isEven(n: int): boolean { if (n === 0) { return true; } return isOdd(n - 1); }\nfunction isOdd(n: int): boolean { if (n === 0) { return false; } return isEven(n - 1); }", false, &["isOdd(n - 1)", "n >= 0"]),
        ("function a(n: int): int { return b(n); }\nfunction b(n: int): int { return a(n); }", true, &["a, b", "passed unchanged"]),
        ("function a(n: int): int { if (n <= 0) { return 0; } return b(n + 1); }\nfunction b(n: int): int { if (n <= 0) { return 1; } return a(n - 1); }", false, &["b(n + 1)", "does not decrease"]),
        // each call decreases some parameter, but not one position in all of them
        ("function a(m: int, n: int): int { if (m <= 0 || n <= 0) { return 0; } return b(m - 1, n); }\nfunction b(m: int, n: int): int { if (m <= 0 || n <= 0) { return 1; } return a(m, n - 1); }", false, &["no one parameter position"]),
    ];
    for (src, is_error, words) in rejected {
        let diags = check_source("t.marmot.ts", &with_prelude(src)).diags;
        let Some(d) = diags.iter().find(|d| d.code == "MARMOT-E405") else { panic!("no E405 for {src}: {diags:?}") };
        assert_eq!(!d.warning, *is_error, "{src}: {d:?}");
        for w in *words {
            assert!(d.message.contains(w), "message for {src} lacks {w}: {}", d.message);
        }
    }
    // a worker started inside a cycle stays E401
    assert_code(
        &with_prelude("function a(n: int, workers: Workers): int { if (n <= 0) { return 0; } return b(n - 1, workers); }\nfunction b(n: int, workers: Workers): int { const w = workers.start(a, workers); return n; }"),
        "MARMOT-E401",
    );
}

/// `while` and `do…while` run as in TS. A loop the checker shows to end is clean; one it
/// cannot show is a warning (E400, the program still builds), never an error.
#[test]
fn loops_end_or_warn() {
    let ended = [
        "function f(n: int): int { let i = 0; while (i < n) { i++; } return i; }",
        "function f(xs: int[]): int { let i = 0; let s = 0; while (i < xs.length) { s += unwrapOr(xs.at(i), 0); i += 1; } return s; }",
        "function f(n: int): int { let k = n; let c = 0; do { c++; k--; } while (k > 0); return c; }",
        "function f(n: int): int { let x = n; let d = 0; while (x > 0) { x = intDiv(x, 10); d++; } return d; }",
        "function f(n: int): int { let i = 0; while (i < n) { i++; if (i === 3) { continue; } } return i; }",
        "function f(n: int): int { let i = n; while (i >= 0 && i < 100) { i = i - 2; } return i; }",
        // a worklist: pop shortens the array while it is not empty
        "function f(xs: int[]): int { const w = [...xs]; let s = 0; while (w.length > 0) { const t = w.pop(); s += unwrapOr(t, 0); } return s; }",
        "function f(s: string): int { let t = s; let n = 0; while (t.length > 0) { t = t.slice(1); n++; } return n; }",
        // binary search: the range shrinks on both sides
        "function f(xs: int[], v: int): int { let lo = 0; let hi = xs.length; while (lo < hi) { const mid = lo + intDiv(hi - lo, 2); const x = unwrapOr(xs.at(mid), 0); if (x === v) { return mid; } if (x < v) { lo = mid + 1; } else { hi = mid; } } return -1; }",
        "function f(xs: int[], v: int): int { let lo = 0; let hi = xs.length - 1; while (lo <= hi) { const mid = lo + intDiv(hi - lo, 2); const x = unwrapOr(xs.at(mid), 0); if (x < v) { lo = mid + 1; } else { hi = mid - 1; } } return lo; }",
        // a written measure, and one in a do...while
        "function f(n: int): int { let i = 0; let j = 0; while (i < n && j < n) { decreases(2 * n - i - j); if (i < j) { i++; } else { j++; } } return i + j; }",
        "function f(n: int): int { let i = 0; do { decreases(n - i); i++; } while (i < n); return i; }",
        // while (true): leaves by break or return, or runs until the program stops
        "function f(n: int): int { let i = 0; while (true) { if (i >= n) { break; } i++; } return i; }",
        "function f(n: int): int { let i = 0; while (true) { i++; if (i > n) { return i; } } }",
        "function f(log: Log): int { while (true) { log.info(\"tick\"); } }",
        // a nested loop that does not touch the measure
        "function f(n: int): int { let i = 0; let s = 0; while (i < n) { let j = 0; while (j < i) { j++; s++; } i++; } return s; }",
        "function f(): int { while (false) { } return 0; }",
    ];
    for src in ended {
        assert_clean(&with_prelude(src));
    }
    // (source, words the warning must contain)
    let warned: &[(&str, &[&str])] = &[
        ("function f(n: int): int { let x = n; while (x !== 1) { x = x % 2 === 0 ? intDiv(x, 2) : 3 * x + 1; } return x; }", &["no `<`"]),
        ("function f(n: int): int { let i = 0; while (i < n) { i--; } return i; }", &["`n - i` may not have decreased"]),
        ("function f(n: int, b: boolean): int { let i = 0; while (i < n) { if (b) { continue; } i++; } return i; }", &["where `continue`"]),
        ("function f(n: int): int { let i = 0; while (i < n) { i = g(i); } return i; }\nfunction g(x: int): int { return x + 1; }", &["cannot follow how `i`"]),
        ("function f(n: int): int { let i = 0; while (i < n) { for (const k of range(0, 2)) { i = i + k; } } return i; }", &["cannot follow how `i`"]),
        ("function f(xs: int[]): int { const w = [...xs]; while (w.length > 0) { w.push(1); w.pop(); } return 0; }", &["`w.length` may not have decreased"]),
        ("function f(xs: int[]): int { let w = [...xs]; while (w.length > 0) { w.sort((a, b) => a - b); w = w.filter((x) => x > 1); } return 0; }", &["length of `w`"]),
        ("function f(n: int): int { let i = 0; while (i < n) { decreases(i); i++; } return i; }", &["`i` is at least 0"]),
    ];
    for (src, words) in warned {
        let diags = check_source("t.marmot.ts", &with_prelude(src)).diags;
        let Some(d) = diags.iter().find(|d| d.code == "MARMOT-E400") else {
            panic!("no MARMOT-E400 for {src}: {diags:?}")
        };
        assert!(d.warning, "E400 must be a warning: {src}");
        assert!(diags.iter().all(|d| d.warning), "only warnings expected for {src}: {diags:?}");
        for w in *words {
            assert!(d.message.contains(w), "message for {src} lacks {w}: {}", d.message);
        }
    }
    // a measure that cannot be read is an error (the note itself is wrong)
    let bad =
        "function f(xs: int[]): int { let i = 0; while (i < 3) { decreases(unwrapOr(xs.at(0), 0)); i++; } return i; }";
    let diags = check_source("t.marmot.ts", &with_prelude(bad)).diags;
    assert!(diags.iter().any(|d| d.code == "MARMOT-E400" && !d.warning), "{diags:?}");
    // a `decreases` later in a loop body is in the wrong place
    assert_code(
        &with_prelude("function f(n: int): int { let i = 0; while (i < n) { i++; decreases(n - i); } return i; }"),
        "MARMOT-E405",
    );
}

/// Recursion not shown to end is a warning; recursion where every path calls itself again
/// can never end and is an error.
#[test]
fn recursion_warning_or_error() {
    let severity = |src: &str| {
        let diags = check_source("t.marmot.ts", src).diags;
        let d = diags.iter().find(|d| d.code == "MARMOT-E405").unwrap_or_else(|| panic!("no E405 for {src}"));
        (d.warning, d.message.clone())
    };
    for src in [
        "function f(n: int): int { return n === 0 ? 0 : f(n - 1); }",
        "function f(n: int): int { if (n > 10) { return 0; } return f(n + 1); }",
        "function f(xs: int[]): int { return xs.map((x) => f([x])).length; }",
        "function f(n: int): int { let s = 0; for (const i of range(0, n)) { s += f(i); } return s; }",
    ] {
        assert!(severity(src).0, "want a warning: {src}");
    }
    for src in [
        "function f(n: int): int { return f(n - 1); }",
        "function f(n: int): int { const m = f(n + 1); if (m > 0) { return m; } return 0; }",
        "function f(n: int): int { if (n > 0) { return f(n - 1) + 1; } return f(n + 1); }",
        "class A { n(): int { return this.n(); } }",
    ] {
        let (warning, msg) = severity(src);
        assert!(!warning, "want an error: {src}");
        assert!(msg.contains("can never return"), "{msg}");
    }
}

/// TS's changes in place are allowed on local values (Swift-style value semantics) where TS
/// would give the same results: nothing else can hold the value (E217), and no loop depends on
/// it while it changes (E403).
#[test]
fn local_changes_agree_with_ts() {
    let base = "type P = { x: int; tags: string[] };\nfunction id(xs: int[]): int[] { return xs; }\n\
                function sum(xs: int[]): int { return xs.reduce((a, b) => a + b, 0); }\n";
    let accepted = [
        "function f(): int[] { const xs: int[] = []; for (const i of range(0, 3)) { xs.push(i); } xs.unshift(9); xs.sort((a, b) => a - b); xs.reverse(); xs.splice(1, 1); return xs; }",
        "function f(): P { const p: P = { x: 1, tags: [] }; p.x = 2; p.x += 3; p.x++; p.tags = [...p.tags, \"a\"]; return p; }",
        "function f(): int[] { let xs = [1, 2]; xs[0] = 5; xs[xs.length] = 6; return xs; }",
        "function f(): Option<int> { const xs = [1, 2]; const last = xs.pop(); xs.shift(); return last; }",
        "function f(): int { const m = new Map<string, int>(); m.set(\"a\", 1); m.delete(\"a\"); m.clear(); return m.size; }",
        "function f(a: int[]): int { const xs = [...a]; xs.push(1); return xs.length + a.length; }",
        "function f(a: int[]): int { const xs = a.filter((x) => x > 0); xs.push(1); return xs.length; }",
        "function f(p: P): int { const q = { ...p }; q.x = 0; return q.x + p.x; }",
        "function f(): int { const xs = [1]; xs.push(2); const ys = xs; return ys.length; }",
        "function f(): int { const xs: int[] = []; let t = 0; for (const i of range(0, 3)) { xs.push(i); t = t + sum(xs); } return t; }",
        "function f(): string { const xs = [\"b\", \"a\"]; xs.sort(); return `${xs.join(\",\")}${xs.length}`; }",
        // copies of the elements, or results that cannot hold the array, are not aliases
        "function f(): int { const xs = [1, 2]; const ys = xs.filter((x) => x > 1); const zs = [...xs]; xs.push(3); return ys.length + zs.length; }",
        "function f(): int { const m = new Map<string, int[]>(); const ks = map.keys(m); const t = equals(ks, []); m.set(\"a\", [1]); return t ? m.size : 0; }",
        // a function whose every return is a new value gives a value nobody else holds
        "function mk(n: int): int[] { const out: int[] = []; if (n > 0) { out.push(n); return out; } return [0]; }\nfunction f(): int { const xs = mk(2); xs.push(1); return xs.length; }",
    ];
    for src in accepted {
        assert_clean(&with_prelude(&format!("{base}{src}")));
    }
    let rejected: &[(&str, &str, &str)] = &[
        ("function f(xs: int[]): int { xs.push(1); return xs.length; }", "MARMOT-E106", "parameter `xs`"),
        ("function f(): int { const xss = [[1]]; for (const xs of xss) { xs.push(2); } return 0; }", "MARMOT-E106", "loop variable"),
        ("function f(a: int[]): int { const xs = a; xs.push(2); return xs.length; }", "MARMOT-E217", "`xs` is changed, but"),
        ("function f(p: P): int { const ts = p.tags; ts.push(\"x\"); return ts.length; }", "MARMOT-E217", "`ts` is changed, but"),
        ("function f(): int { const xs = id([1]); xs.push(2); return xs.length; }", "MARMOT-E217", "`xs` is changed, but"),
        ("function g(a: int[]): int[] { if (a.length > 0) { return a; } return []; }\nfunction f(a: int[]): int { const xs = g(a); xs.push(2); return xs.length; }", "MARMOT-E217", "`xs` is changed, but"),
        ("function g(n: int): int[] { decreases(n); if (n <= 0) { return []; } return g(n - 1); }\nfunction f(): int { const xs = g(2); xs.push(2); return xs.length; }", "MARMOT-E217", "`xs` is changed, but"),
        ("function f(): int { const xs = [1]; const ys = xs; xs.push(2); return ys.length; }", "MARMOT-E217", "after it was stored elsewhere"),
        ("function f(): int { const xs = [1]; const o = some(xs); xs.push(2); return o.kind === \"some\" ? o.value.length : 0; }", "MARMOT-E217", "after it was stored elsewhere"),
        ("function f(): int { const xs = [1]; const r: Result<int[], string> = ok(xs); xs.push(2); return 0; }", "MARMOT-E217", "after it was stored elsewhere"),
        ("function f(): int { const xs = [1]; const n: Option<int[]> = none(); const ys = unwrapOr(n, xs); xs.push(2); return ys.length; }", "MARMOT-E217", "after it was stored elsewhere"),
        ("function f(): int { const xs = [1]; const ys = [xs, [5]].filter((a) => a.length > 0); xs.push(2); return ys.length; }", "MARMOT-E217", "after it was stored elsewhere"),
        ("function f(): int { const xs = [1]; const ys = [...[xs]]; xs.push(2); return ys.length; }", "MARMOT-E217", "after it was stored elsewhere"),
        ("function f(): int { const xs = [1]; const box = { items: xs }; xs.push(2); return box.items.length; }", "MARMOT-E217", "after it was stored elsewhere"),
        ("function f(): int { const xs: int[] = []; let ys: int[] = []; for (const i of range(0, 3)) { ys = id(xs); xs.push(i); } return ys.length; }", "MARMOT-E217", "after it was stored elsewhere"),
        ("function f(): int { const xs: int[] = []; let all: int[][] = []; for (const i of range(0, 3)) { xs.push(i); all = [...all, xs]; } return all.length; }", "MARMOT-E217", "after it was stored elsewhere"),
        ("function f(): int { const xs = [1, 2]; for (const x of xs) { xs.push(x); } return xs.length; }", "MARMOT-E403", "for (… of xs)"),
        ("type U = { id: int; name: string };\nfunction f(u: U): string { return JSON.stringify(u); }", "MARMOT-E108", "no known key order"),
        ("type U = { id: int; name: string };\nfunction f(u: U): string { return JSON.stringify({ ...u, x: 1 }); }", "MARMOT-E108", "no known key order"),
        ("function f(): string { return JSON.stringify([{ a: 1, b: 2 }, { b: 3, a: 4 }]); }", "MARMOT-E108", "different orders"),
        ("function f(m: Map<string, int>): string { return JSON.stringify(m); }", "MARMOT-E108", "Map"),
        ("function f(x: int | undefined): string { return JSON.stringify(x); }", "MARMOT-E108", "undefined"),
        ("function f(): string { const u = { a: 1, b: [1] }; u.b = [2]; return JSON.stringify(u); }", "MARMOT-E108", "no known key order"),
        ("function f(): string { return JSON.stringify({ a: 1 }, (k, v) => v); }", "MARMOT-E108", "replacer"),
        ("function f(): int { const out: int[] = []; const ys = [1].map((x) => { out.push(x); return x; }); return ys.length; }", "MARMOT-E210", "outer variable `out`"),
        ("function f(): int { const xs = [3, 1]; const s = xs.sort(); return s.length; }", "MARMOT-E106", "sort"),
        ("function f(p: P): int { const q = { p }; q.p.x = 2; return 0; }", "MARMOT-E106", "two levels"),
        ("class C { n: int = 0; }\nfunction f(): int { const c = new C(); c.n = 2; return c.n; }", "MARMOT-E106", "class"),
    ];
    for (src, code, words) in rejected {
        let diags = check_source("t.marmot.ts", &with_prelude(&format!("{base}{src}"))).diags;
        let d = diags.iter().find(|d| d.code == *code);
        let Some(d) = d else { panic!("no {code} for {src}: {diags:?}") };
        assert!(d.message.contains(words), "message for {src} lacks {words}: {}", d.message);
    }
}

#[test]
fn effects_report_lists_inferred_effects_per_function() {
    let src = r#"
function pure(n: int): int {
  return n + 1;
}
function save(db: Db): string {
  return crypto.randomUUID();
}
export function main(cli: Cli, fs: Fs): Exit {
  return { code: pure(0), stdout: "", stderr: "" };
}
"#;
    let read = |_: &str| Ok(src.to_string());
    let prog = marmot::check_program_ext("t.marmot.ts", &read, None, &marmot::program::Extensions::all_official())
        .expect("loads");
    assert!(prog.diags.iter().all(|d| d.is_empty()));
    // what the functions do, not which capabilities they hold: `db` and `fs` are unused
    let report: String = marmot::effects_report(&prog).into_iter().map(|(_, t)| t).collect();
    assert_eq!(report, "main(cli, fs): (pure)\npure(n): (pure)\nsave(db): rand\n");
}

#[test]
fn int64_literals_and_string_length() {
    // int is stored in 64 bits but holds only numbers TS holds exactly (doubles): a literal TS
    // would round is an error that names the rounded value
    assert_clean("function f(): int { return 9007199254740992 + 1152921504606846976 - 9007199254740991; }");
    assert_clean("function f(): int { return -9223372036854775808; }");
    assert_code("function f(): int { return 9223372036854775807; }", "MARMOT-E213");
    assert_code("function f(): int { return 0x7fffffffffffffff; }", "MARMOT-E213");
    assert_code("function f(): int { return 9223372036854775808; }", "MARMOT-E213");
    assert_code("function f(): int { return -9223372036854775809; }", "MARMOT-E213");
    let d = check_source("t.marmot.ts", "function f(): int { return 9007199254740993; }").diags;
    assert!(d[0].message.contains("9007199254740992"), "{}", d[0].message);
    // .length is the UTF-16 length, as in TS; str.charCount counts code points
    assert_clean("function f(s: string): int { return s.length + str.charCount(s); }");
    assert_code("function f(s: string): Option<string> { return s[0]; }", "MARMOT-E107");
}

#[test]
fn http_entry_and_match() {
    assert_clean(
        "export function handle(req: HttpRequest, db: Db): HttpResponse { \
         const m = http.match(req, \"GET\", \"/todos/:id\"); \
         if (m.kind === \"some\") { return http.json(200, json.encode(m.value.id)); } \
         if (req.headers.has(\"x-empty\")) { return http.empty(204); } \
         const r = http.text(404, `${req.query.size}`); \
         return { ...r, headers: map.set(r.headers, \"x-why\", \"none\") }; }",
    );
}

#[test]
fn ts_builtins_same_name() {
    // supported: same name, same behavior as TS (positions are UTF-16)
    assert_clean(
        "function f(s: string, xs: int[], ws: string[]): string { \
         const a = s.slice(1) + s.slice(-2, 9) + s.substring(1) + s.padStart(5) + s.padEnd(5, \"*\") + s.repeat(2); \
         const b = s.indexOf(\"x\") + s.lastIndexOf(\"x\") + xs.indexOf(1) + xs.findIndex((x) => x > 1); \
         const c = xs.toSpliced(1, 1, 7, 8).concat([1], xs).with(0, 2).toReversed().flatMap((x) => [x, x]); \
         const d = Math.max(1, 2) + Math.abs(-3) + xs.reduce((acc, x) => acc + x, 0) + c.length; \
         const e = Math.floor(Math.PI) + Math.pow(2.0, 0.5) + Math.hypot() + Number.EPSILON; \
         return `${a}${b}${d}${e}${Number.isInteger(e)}${(1.5).toFixed(1)}${ws.toSorted().join()}`; }",
    );
}

#[test]
fn ts_builtins_forbidden_with_alternatives() {
    let cases: &[(&str, &str)] = &[
        // mutating methods: rejected, the error names the ES2023 copy (toSorted, toSpliced, with, ...)
        ("function f(xs: int[]): int { return xs.pop(); }", "MARMOT-E106"),
        ("function f(xs: int[]): int[] { return xs.reverse(); }", "MARMOT-E106"),
        ("function f(xs: int[]): int[] { return xs.splice(0, 1); }", "MARMOT-E106"),
        ("function f(xs: int[]): int[] { return xs.fill(0); }", "MARMOT-E106"),
        ("function f(xs: int[]): int { return xs.unshift(1); }", "MARMOT-E106"),
        // no hidden comparator: toSorted() without one is for string[] only
        ("function f(xs: int[]): int[] { return xs.toSorted(); }", "MARMOT-E212"),
        // global I/O and parsers
        ("function f(): float { return Math.random(); }", "MARMOT-E300"),
        ("function f(): number { return Number.parseInt(1); }", "MARMOT-E201"),
        ("function f(): float { return Math.PI(); }", "MARMOT-E205"),
        ("function f(): float { return Math.TAU; }", "MARMOT-E205"),
        ("function f(): float { return Math.nope(1.0); }", "MARMOT-E205"),
        ("function f(): int { return Math.abs(\"x\"); }", "MARMOT-E201"),
        ("function f(s: string): string { return s.substr(1, 2); }", "MARMOT-E205"),
        ("function f(xs: int[]): int { return xs.flat().length; }", "MARMOT-E205"),
        ("function f(xs: int[]): int { const k = xs.keys(); return 0; }", "MARMOT-E205"),
        ("function f(xs: int[][]): string { return xs.join(); }", "MARMOT-E204"),
    ];
    for (src, code) in cases {
        assert_code(src, code);
    }
    // the error for a mutating method shows the copying alternative
    let d = check_source("t.marmot.ts", "function f(xs: int[]): int[] { return xs.sort((a, b) => a - b); }").diags;
    let text = format!("{:?}", d.iter().map(|d| (&d.message, &d.hint, &d.fix)).collect::<Vec<_>>());
    assert!(text.contains("toSorted"), "{text}");
}

#[test]
fn immutability_is_enforced() {
    // a value never changes where others can see it: parameters, loop variables, module values,
    // fields of fields and strings stay as they are (local changes: `local_changes_agree_with_ts`)
    let cases: &[(&str, &str)] = &[
        ("function f(): int { const x = 1; x = 2; return x; }", "MARMOT-E210"),
        ("function f(): int { const x = 1; x += 1; return x; }", "MARMOT-E210"),
        ("function f(): int { const x = 1; x++; return x; }", "MARMOT-E210"),
        ("function f(n: int): int { n = 2; return n; }", "MARMOT-E210"),
        (
            "function f(xs: int[]): int { let s = 0; for (const x of xs) { x = 1; s = s + x; } return s; }",
            "MARMOT-E403",
        ),
        ("function f(p: Point): Point { p.x = 1; return p; }", "MARMOT-E106"),
        ("function f(xs: int[][]): int[][] { xs[0][0] = 1; return xs; }", "MARMOT-E106"),
        ("function f(xs: int[]): int[] { xs.length = 0; return xs; }", "MARMOT-E106"),
        ("function f(s: string): string { s[0] = \"a\"; return s; }", "MARMOT-E106"),
        ("function f(p: Point): Point { delete p.x; return p; }", "MARMOT-E106"),
        ("function f(xs: int[]): int[] { xs.push(1); return xs; }", "MARMOT-E106"),
        ("function f(m: Map<string, int>): Map<string, int> { m.delete(\"a\"); return m; }", "MARMOT-E106"),
        ("let counter = 0; function f(): int { return 0; }", "MARMOT-E106"),
        ("function f(): int { let a = 1; [a] = [2, 3]; return a; }", "MARMOT-E114"),
        ("function f(xs: int[]): int[] { let n = 0; return xs.map((x) => (n = x)); }", "MARMOT-E210"),
        ("function f(p: Point): Point { Object.assign(p, { x: 2 }); return p; }", "MARMOT-E108"),
        ("function f(): int { var x = 1; return x; }", "MARMOT-E112"),
        // an arrow function returns a value; it cannot rebind a variable outside it
        ("function f(xs: int[]): int[] { let n = 0; return xs.map((x) => { n = n + x; return n; }); }", "MARMOT-E210"),
        (
            "function f(xs: int[]): int[] { let c = 0; return xs.filter((a) => { c += 1; return a > 0; }); }",
            "MARMOT-E210",
        ),
        // capabilities cannot be shared through other names
        ("function f(fs: Fs): int { const g = fs; return 0; }", "MARMOT-E301"),
        ("function f(fs: Fs): int { const xs = [fs]; return 0; }", "MARMOT-E301"),
    ];
    for (src, code) in cases {
        assert_code(&with_prelude(src), code);
    }
    // rebinding a local `let` (also one declared inside the arrow function) is fine
    assert_clean(
        "function f(xs: int[]): int[] { let n = 0; for (const x of xs) { n = n + x; } \
         return xs.map((x) => { let y = x; for (const z of xs) { y = y + z; } return y + n; }); }",
    );
}

#[test]
fn db_find_by_checks_field_and_value() {
    let pre = "type T = { id: string; done: boolean; rank: int; tags: string[] };\n";
    let f =
        |body: &str| format!("{pre}function f(db: Db): int {{ const t: Table<T> = table(\"t\"); {body} return 0; }}");
    assert_clean(&f("const a = db.findBy(t, \"done\", true); const b = db.findBy(t, \"rank\", 2);"));
    assert_code(&f("const a = db.findBy(t, \"nope\", true);"), "MARMOT-E205");
    assert_code(&f("const a = db.findBy(t, \"done\", 1);"), "MARMOT-E201");
    assert_code(&f("const a = db.findBy(t, \"tags\", \"x\");"), "MARMOT-E201");
    assert_code(&f("const k = \"done\"; const a = db.findBy(t, k, true);"), "MARMOT-E201");
}

#[test]
fn json_decode_needs_a_data_type() {
    let pre = "type T = { a: int; k: \"x\" | \"y\"; n: Option<string> };\n";
    assert_clean(&format!(
        "{pre}function f(s: string): string {{ const r = json.decode<T>(s); const q: Result<T[], string> = json.decode(s); return r.kind; }}"
    ));
    assert_code(
        &format!("{pre}function f<X>(s: string): string {{ const r = json.decode<X>(s); return r.kind; }}"),
        "MARMOT-E201",
    );
    assert_code(
        &format!(
            "{pre}function f(s: string, db: Db): string {{ const r = json.decode<{{ d: Db }}>(s); return r.kind; }}"
        ),
        "MARMOT-E201",
    );
    assert_code("function f(s: string): string { const r = json.decode(s); return r.kind; }", "MARMOT-E211");
}

#[test]
fn test_functions_take_nothing_or_db() {
    let codes = |src: &str| -> Vec<&'static str> {
        check_source("t.test.marmot.ts", src).diags.iter().map(|d| d.code).collect()
    };
    assert_eq!(
        codes("function testA(): Check[] { return []; }\nfunction testB(db: Db): Check[] { return []; }"),
        Vec::<&str>::new()
    );
    assert_eq!(codes("function testFiles(fs: Fs): Check[] { return []; }"), ["MARMOT-E215"]);
    assert_eq!(codes("function testN(n: int): Check[] { return []; }"), ["MARMOT-E215"]);
}

#[test]
fn narrowing_follows_field_paths() {
    let pre = "type S = { kind: \"a\"; n: int } | { kind: \"b\"; s: string };\ntype W = { inner: { s: S } };\n";
    assert_clean(&format!(
        "{pre}function f(w: W): int {{ if (w.inner.s.kind === \"a\") {{ return w.inner.s.n; }} return w.inner.s.s.length; }}"
    ));
    assert_clean(&format!(
        "{pre}function f(w: W): int {{ switch (w.inner.s.kind) {{ case \"a\": return w.inner.s.n; case \"b\": return 0; }} }}"
    ));
    // a `let` can be bound again, so its paths are not narrowed
    let bad = format!(
        "{pre}function f(x: W): int {{ let w = x; if (w.inner.s.kind === \"a\") {{ return w.inner.s.n; }} return 0; }}"
    );
    assert!(!codes(&bad).is_empty(), "let paths must not narrow");
}

#[test]
fn route_parameters_are_record_fields() {
    let f = |body: &str| format!("function f(req: HttpRequest): string {{ {body} }}");
    assert_clean(&f(
        "const m = http.match(req, \"GET\", \"/u/:user/posts/:post\"); if (m.kind === \"some\") { return m.value.user + m.value.post; } return \"\";",
    ));
    assert_code(&f("const m = http.match(req, \"GET\", \"/u/:user\"); if (m.kind === \"some\") { return m.value.post; } return \"\";"), "MARMOT-E205");
    assert_code(&f("const p = \"/u/:user\"; const m = http.match(req, \"GET\", p); return \"\";"), "MARMOT-E201");
    assert_code(&f("const m = http.match(req, \"GET\", \"/:a/:a\"); return \"\";"), "MARMOT-E201");
}

#[test]
fn c_functions_need_ffi_and_c_types() {
    assert_clean(
        "declare function strlen(ffi: Ffi, s: string): int;\nfunction f(ffi: Ffi): int { return strlen(ffi, \"ab\"); }",
    );
    assert_code("declare function strlen(s: string): int;", "MARMOT-E303");
    assert_code("declare function f(ffi: Ffi, xs: int[]): int;", "MARMOT-E303");
    assert_code("declare function f(ffi: Ffi): Option<int>;", "MARMOT-E303");
    assert_code("declare function f<T>(ffi: Ffi, x: int): int;", "MARMOT-E303");
}

#[test]
fn classes_without_inheritance() {
    let ok = r#"
type Sized = { h: int; w: int };
class Box implements Sized {
  readonly w: int;
  constructor(w: int, readonly h: int) { this.w = w; }
  area(): int { return this.w * this.h; }
  grow(): Box { return new Box(this.w + 1, this.h); }
}
function f(b: Sized): int { return b.w; }
export function main(cli: Cli): Exit {
  const b = new Box(2, 3).grow();
  return { code: f(b) + b.area() - 12, stdout: "", stderr: "" };
}
"#;
    assert_clean(ok);
    let base = "class P { constructor(readonly x: int) {} get(): int { return this.x; } }\n";
    let cases: &[(&str, &str)] = &[
        ("class A extends P {}", "MARMOT-E119"),
        ("abstract class A { x: int = 1; }", "MARMOT-E119"),
        ("class A { static n: int = 1; }", "MARMOT-E119"),
        ("class A { private x: int = 1; }", "MARMOT-E119"),
        ("class A { get x(): int { return 1; } }", "MARMOT-E119"),
        ("class A { x: int; }", "MARMOT-E119"),
        ("class A { x: int; constructor(ok: boolean) { if (ok) { this.x = 1; } } }", "MARMOT-E119"),
        ("class A { x: int; constructor() { this.x = 1; this.x = 2; } }", "MARMOT-E106"),
        ("class A { constructor(readonly x: int) {} set(): int { this.x = 2; return 1; } }", "MARMOT-E106"),
        ("class A { x: int; constructor() { f(this); this.x = 1; } }", "MARMOT-E119"),
        ("class A { x: int; y: int; constructor() { this.y = this.x; this.x = 1; } }", "MARMOT-E119"),
        ("class A { x: int; constructor() { this.x = 1; return; } }", "MARMOT-E119"),
        ("class A { x: int = n; constructor(n: int) {} }", "MARMOT-E119"),
        // values of a class come only from `new` (a plain record lacks the methods in TS)
        ("function f(): P { return { x: 1 }; }", "MARMOT-E201"),
        ("type Q = { x: int };\nfunction f(q: Q): P { return q; }", "MARMOT-E201"),
        ("function f(): int { return unwrapOr(json.decode<P>(\"{}\"), new P(0)).x; }", "MARMOT-E201"),
        ("type Q = { x: int };\nfunction f(): Q { return new Q(1); }", "MARMOT-E103"),
        ("function f(p: P): int { return p.missing(); }", "MARMOT-E205"),
        ("function f(): int { return new P(1).get(2); }", "MARMOT-E212"),
        ("type W = { y: int };\nclass A implements W { x: int = 1; }", "MARMOT-E201"),
        ("class A { n(): int { return this.n(); } }", "MARMOT-E405"),
    ];
    for (src, code) in cases {
        assert_code(&format!("{base}{src}"), code);
    }
}

#[test]
fn workers_copy_plain_data_between_threads() {
    let base = "function sq(n: int): int { return n * n; }\nfunction get(u: string, net: Net): int { return 1; }\n";
    let ok = "export function main(cli: Cli, workers: Workers, net: Net): Exit {\n  const w = workers.start(sq);\n  workers.postMessage(w, 2);\n  const g = workers.start(get, net);\n  workers.postMessage(g, \"x\");\n  const r = workers.receive(w);\n  const s = workers.receive(g);\n  return { code: r.kind === \"ok\" && s.kind === \"ok\" ? 0 : 1, stdout: \"\", stderr: \"\" };\n}\n";
    assert_clean(&format!("{base}{ok}"));
    let cases: &[(&str, &str)] = &[
        // the handler is a top-level function name, not an arrow function or a variable
        ("function f(workers: Workers): int { const w = workers.start((n: int) => n); return 0; }", "MARMOT-E113"),
        ("function f(workers: Workers): int { const sq = 1; const w = workers.start(sq); return 0; }", "MARMOT-E113"),
        // its capabilities are passed to start
        ("function f(workers: Workers): int { const w = workers.start(get); return 0; }", "MARMOT-E113"),
        // messages are typed
        ("function f(workers: Workers): int { const w = workers.start(sq); workers.postMessage(w, \"a\"); return 0; }", "MARMOT-E201"),
        // only plain data crosses threads (no capabilities, workers, classes)
        ("function g(fs: Fs): int { return 1; }\nfunction f(workers: Workers): int { const w = workers.start(g); return 0; }", "MARMOT-E201"),
        ("class P { constructor(readonly x: int) {} }\nfunction h(p: P): int { return p.x; }\nfunction f(workers: Workers): int { const w = workers.start(h); return 0; }", "MARMOT-E201"),
        // starting a worker needs the capability
        ("function f(): int { const w = workers.start(sq); return 0; }", "MARMOT-E200"),
        // a worker cannot be forged from a record
        ("function f(workers: Workers): int { workers.postMessage({ id: 0 }, 1); return 0; }", "MARMOT-E201"),
        // the answer is a Result to look at
        ("function f(workers: Workers): int { const w = workers.start(sq); workers.receive(w); return 0; }", "MARMOT-E207"),
        // a worker calling its own starter is recursion
        ("function loop(n: int, workers: Workers): int { const w = workers.start(loop, workers); return n; }", "MARMOT-E401"),
    ];
    for (src, code) in cases {
        assert_code(&format!("{base}{src}"), code);
    }
}

#[test]
fn exact_edits_keep_the_ts_meaning() {
    // (source, text after one round of edits)
    let cases = [
        ("function f(a: int): boolean { return a != 1; }", "function f(a: int): boolean { return a !== 1; }"),
        (
            "async function f(xs: int[]): Promise<int> { return await xs.length; }",
            "function f(xs: int[]): int { return xs.length; }",
        ),
        ("function f(): int { return 9007199254740993; }", "function f(): int { return 9007199254740992; }"),
        (
            "function f(a: int[]): int { const xs = a; xs.push(1); return xs.length; }",
            "function f(a: int[]): int { const xs = [...a]; xs.push(1); return xs.length; }",
        ),
        (
            "function f(m: Map<string, int>): int { const n = m; n.clear(); return n.size; }",
            "function f(m: Map<string, int>): int { const n = new Map(m); n.clear(); return n.size; }",
        ),
        // the batch-3 refusals each carry an exact edit
        (
            "function f(r: Result<int, string>): int { if (!r.ok) { return 0; } return r.value; }",
            "function f(r: Result<int, string>): int { if (!(r.kind === \"ok\")) { return 0; } return r.value; }",
        ),
        (
            "function f(n: int): string { const s: string = n; return s; }",
            "function f(n: int): string { const s: string = `${n}`; return s; }",
        ),
        (
            "function f(n: int): Result<int, string> { return n; }",
            "function f(n: int): Result<int, string> { return ok(n); }",
        ),
        (
            "function f(s: string | undefined): string { const t: string = s; return t; }",
            "function f(s: string | undefined): string { const t: string = s ?? \"\"; return t; }",
        ),
    ];
    for (src, want) in cases {
        let diags = check_source("t.marmot.ts", src).diags;
        let (got, n) = marmot::diag::apply_edits(src, &diags);
        assert!(n > 0, "no edit for {src}: {diags:?}");
        assert_eq!(got, want);
        assert_clean(&got);
    }
    // no edit where the operands are not written out or the meaning would change
    let none = ["function f(a: int): int { let t = 6; t /= a; return t; }"];
    for src in none {
        let diags = check_source("t.marmot.ts", src).diags;
        assert!(!diags.is_empty(), "{src}");
        assert!(diags.iter().all(|d| d.edit.is_none()), "edit for {src}: {diags:?}");
    }
}

#[test]
fn closures_capture_like_ts() {
    assert_clean(
        "function add(n: int): (x: int) => int { return (x: int): int => x + n; }\n\
         function use(xs: int[], k: int): int[] { const f = add(k); function g(x: int): int { return f(x) * k; } return xs.map(g); }",
    );
    // a captured `let` rebound afterwards or inside a function value is shared, as in TS
    assert_clean("function f(): int { let x = 1; const g = (): int => x; x = 2; return g(); }");
    assert_clean(
        "function f(): int[] { let t = 0; const fs: (() => int)[] = []; for (const k of [1, 2]) { fs.push((): int => t + k); t += k; } return fs.map((g) => g()); }",
    );
    assert_clean("function f(): () => int { let n = 0; return () => n++; }");
    assert_clean(
        "function f(xs: int[]): int { let t = 0; xs.forEach((x, i) => { if (i > 1) { return; } t += x; }); return t; }",
    );
    assert_clean("function f(): () => void { let s = \"\"; return (): void => { s += \"x\"; }; }");
    // changed in place after a capture: another name may hold the same array in TS
    assert_code(
        "function f(): int { let xs = [1]; const g = (): int => xs.length; xs.push(2); return g(); }",
        "MARMOT-E218",
    );
    // a shared variable that holds a function value (a reference cycle)
    assert_code(
        "function f(): int { let h = (): int => 1; const g = (): int => h(); h = (): int => 2; return g(); }",
        "MARMOT-E218",
    );
    assert_code(
        "function f(): () => void { let h = (): int => 1; return (): void => { h = (): int => 2; }; }",
        "MARMOT-E218",
    );
    // a sort comparison calls are Node's, but standard callbacks other than sort run in place
    assert_code(
        "function f(xs: int[]): int { let n = 0; xs.map((x) => { n += x; return x; }); return n; }",
        "MARMOT-E210",
    );
    assert_code("function f(x: void): int { return 1; }", "MARMOT-E101");
    assert_code("function f(g: () => int, h: () => int): boolean { return g === h; }", "MARMOT-E209");
    assert_code("function f(x: int | (() => int)): int { return 1; }", "MARMOT-E113");
    assert_code("type R = { f: (r: R) => int };", "MARMOT-E406");
    assert_code("function f(g: () => int): string { return json.encode({ g }); }", "MARMOT-E201");
    assert_code("function f(): int { const g = (x) => x; return 1; }", "MARMOT-E211");
}

#[test]
fn exceptions_are_errors() {
    assert_clean(
        "class Bad extends Error { code: int; constructor(code: int) { super(\"bad\"); this.name = \"Bad\"; this.code = code; } }\n\
         function f(n: int): int { if (n < 0) { throw new Bad(n); } return n; }\n\
         function g(n: int): int { try { return f(n); } catch (e) { if (e instanceof Bad) { return e.code; } throw e; } }",
    );
    assert_code("function f(): int { throw \"x\"; }", "MARMOT-E201");
    assert_code("function f(n: int): boolean { return n instanceof Error; }", "MARMOT-E114");
    assert_code("class A {} class B extends A {}", "MARMOT-E119");
    assert_code("class B extends Error { constructor() { this.name = \"B\"; super(\"x\"); } }", "MARMOT-E119");
    assert_code("function f(): int { for (const x of [1]) { try { break; } finally { } } return 1; }", "MARMOT-E102");
    // an arrow function given to a standard function runs inside it: it cannot throw
    assert_code(
        "function f(n: int): int { if (n < 0) { throw new Error(\"neg\"); } return n; }\n\
         function g(xs: int[]): int[] { return xs.map((x) => f(x)); }",
        "MARMOT-E102",
    );
}

#[test]
fn ts_valid_comparisons_and_loops_are_accepted() {
    // `T | null` / `T | undefined` against a plain value (TS: false for the missing value)
    for body in [
        "function f(c: string | null): boolean { return c === \"A\"; }",
        "function f(c: string | null): boolean { return c !== \"A\"; }",
        "function f(c: number | undefined): boolean { return c === 3; }",
        "function f(c: boolean | null): boolean { return true === c; }",
        "function f(c: \"a\" | \"b\" | null, d: \"a\" | \"b\"): boolean { return c === d; }",
        "function f(a: string | null, b: string | null): boolean { return a === b; }",
        // a string is iterated by code point, as in TS
        "function f(s: string): int { let n = 0; for (const c of s) { if (c === \"a\") { n += 1; } } return n; }",
        "function f(s: string): string[] { return [...s]; }",
        "function f(m: Map<string, int>): string[] { return [...m.keys()]; }",
        "function f(m: Map<string, int>): int { let t = 0; for (const [k, v] of m.entries()) { t += v; } return t; }",
        "function f(xs: int[]): int[] { return xs.slice().sort((a, b) => a - b); }",
        "function f(xs: int[]): int[] { return [...xs].reverse(); }",
        // regular expressions in replace
        "function f(s: string): string { return s.replace(/\\/+$/, \"\"); }",
        "function f(s: string): string { return s.replaceAll(/a+/g, \"b\"); }",
        // bounds guards make `xs[i]` a plain value; `??` on it is accepted
        "function f(xs: int[]): int { return xs.length > 0 ? xs[0] : 0; }",
        "function f(xs: int[]): int { if (xs.length === 0) { return 0; } return xs[xs.length - 1]; }",
        "function f(xs: string[], i: int): string { if (i >= 0 && i < xs.length) { return xs[i] ?? \"\"; } return \"\"; }",
        "function f(s: string): string { let b = s; while (b.length > 1 && b.endsWith(\"/\")) { b = b.slice(0, b.length - 1); } return b; }",
    ] {
        assert_clean(body);
    }
    // still refused, each with its own message
    let got = |src: &str| check_source("t.marmot.ts", src).diags;
    let d = got("function f(c: string | null, d: string | undefined): boolean { return c === d; }");
    assert!(d.iter().any(|x| x.code == "MARMOT-E209" && x.message.contains("cannot be compared")), "{d:?}");
    let d = got("function f(r: Result<int, string>): int { if (!r.ok) { return 0; } return r.value + r.value; }");
    assert_eq!(d.iter().map(|x| x.code).collect::<Vec<_>>(), vec!["MARMOT-E205"], "no E206 follow-on: {d:?}");
    let d = got("function f(s: string): int { for (const [a, b] of s) { return a.length; } return 0; }");
    assert_eq!(d.iter().map(|x| x.code).collect::<Vec<_>>(), vec!["MARMOT-E402"], "no E200 follow-on: {d:?}");
    let d = got(&with_prelude("function f(p: Point, q: Point): boolean { return p === q; }"));
    assert!(d.iter().any(|x| x.code == "MARMOT-E209" && x.message.contains("records")), "{d:?}");
}

/// Typed arrays (batch 4): what would run differently from TS is refused with a fix; the
/// accepted forms check clean.
#[test]
fn bit_sets_refuse_what_differs() {
    let cases: &[(&str, &str)] = &[
        ("function f(): int { const b = new BitSet(3); const c = b.set(0, true); return 0; }", "MARMOT-E106"),
        ("function f(b: BitSet): void { b.set(0, true); }", "MARMOT-E106"),
        (
            "function f(): int { let b = new BitSet(3); const c = b; b.set(0, true); return c.countOnes(); }",
            "MARMOT-E217",
        ),
        ("function f(): int { const b = new BitSet(\"a\"); return 0; }", "MARMOT-E201"),
        ("function f(): int { const b = new BitSet(3, 1); return 0; }", "MARMOT-E201"),
        ("function f(): int { let b = new BitSet(3); b.set(true, 1); return 0; }", "MARMOT-E201"),
        ("function f(): boolean { const b = new BitSet(3); return b.has(1); }", "MARMOT-E205"),
        ("function f(): boolean { const b = new BitSet(3); return b[1]; }", "MARMOT-E205"),
        ("function f(a: BitSet, b: BitSet): boolean { return equals(a, b); }", "MARMOT-E201"),
        ("function f(a: BitSet): string { return `${a}`; }", "MARMOT-E204"),
    ];
    for (src, code) in cases {
        assert_code(src, code);
    }
    assert_clean(
        "function f(n: int): int {
           let b = new BitSet(n, true);
           b.set(0, false);
           const c = b.clone();
           b.set(1, false);
           return b.countOnes() + (c.get(1) ? 1 : c.length);
         }",
    );
}

#[test]
fn typed_arrays_refuse_what_differs() {
    let cases: &[(&str, &str)] = &[
        ("function f(t: Int32Array): Int32Array { return t.subarray(1); }", "MARMOT-E205"),
        ("function f(t: Int32Array): int { return t.buffer; }", "MARMOT-E205"),
        ("function f(t: Int32Array): int { const u = t.map((x: int) => x * 2); return 0; }", "MARMOT-E205"),
        (
            "function f(): int { let t = new Int32Array(2); t.sort((a: int, b: int) => b - a); return 0; }",
            "MARMOT-E205",
        ),
        ("function f(a: Int32Array, b: Int32Array): boolean { return a === b; }", "MARMOT-E209"),
        ("function f(a: Int32Array, b: Int32Array): boolean { return equals(a, b); }", "MARMOT-E201"),
        ("type H = { d: Float64Array }; function f(a: H): Json { return json.encode(a); }", "MARMOT-E201"),
        ("function f(a: Int32Array): string { return JSON.stringify(a); }", "MARMOT-E108"),
        ("function f(a: Int32Array): string { return `${a}`; }", "MARMOT-E204"),
        ("function f(): int { const t = new Int32Array([\"a\"]); return 0; }", "MARMOT-E201"),
        ("function f(): int { const m = new Map<Int32Array, int>(); return 0; }", "MARMOT-E201"),
        ("function f(): int { const m = new Map<int[], int>(); return 0; }", "MARMOT-E201"),
        ("function f(a: Int32Array, b: Float64Array): number { return simd.dot(a, b); }", "MARMOT-E201"),
        ("function f(t: Int32Array): void { t[0] = 1; }", "MARMOT-E106"),
        ("function f(): int { const a = new Int32Array(2); const b = a; b[0] = 5; return a[0] ?? 0; }", "MARMOT-E217"),
    ];
    for (src, code) in cases {
        assert_code(src, code);
    }
    assert_clean(
        "function f(xs: number[]): number {
           const t = Float64Array.from(xs);
           const u = new Uint8Array(t.length);
           for (let i = 0; i < t.length; i++) u[i] = t[i];
           u.fill(3, 1);
           let s = 0;
           for (const x of u) s += x;
           return s + simd.sum(t) + (t.at(-1) ?? 0) + t.indexOf(2) + [...u].length;
         }",
    );
}

/// `TextEncoder`/`TextDecoder` accept what TS runs the same and refuse what would differ.
#[test]
fn text_codecs_refuse_what_differs() {
    let cases: &[(&str, &str)] = &[
        ("function f(): int { const e = new TextEncoder(\"utf-16\"); return 0; }", "MARMOT-E205"),
        ("function f(): int { const d = new TextDecoder(\"latin1\"); return 0; }", "MARMOT-E205"),
        ("function f(l: string): int { const d = new TextDecoder(l); return 0; }", "MARMOT-E205"),
        ("function f(): int { const d = new TextDecoder(\"utf-8\", { fatal: true }); return 0; }", "MARMOT-E205"),
        ("function f(): int { const d = new TextDecoder(\"utf-8\", { stream: true }); return 0; }", "MARMOT-E205"),
        (
            "function f(): int { const e = new TextEncoder(); e.encodeInto(\"a\", new Uint8Array(1)); return 0; }",
            "MARMOT-E205",
        ),
        ("function f(a: TextEncoder, b: TextEncoder): boolean { return equals(a, b); }", "MARMOT-E201"),
        ("function f(): int { const d = new TextDecoder(); return d.decode(new Uint8Array(1)); }", "MARMOT-E201"),
        ("function f(): Uint8Array { return new TextEncoder().encode(1); }", "MARMOT-E201"),
    ];
    for (src, code) in cases {
        assert_code(src, code);
    }
    assert_clean(
        "function f(s: string): string {
           const enc = new TextEncoder();
           const dec = new TextDecoder(\"UTF-8\", { ignoreBOM: true, fatal: false });
           return dec.decode(enc.encode(s)) + new TextDecoder().decode();
         }",
    );
}

/// `VecDeque`, `BinaryHeap`, `BTreeMap`: keys are strings or numbers, a change is a statement on
/// a local variable, and the values are not data.
#[test]
fn std_collections_follow_the_array_rules() {
    let cases: &[(&str, &str)] = &[
        ("function f(): int { const m = new BTreeMap<boolean, int>(); return m.length; }", "MARMOT-E201"),
        ("function f(m: BTreeMap<{ a: int }, int>): int { return m.length; }", "MARMOT-E201"),
        ("function f(): int { let d = new VecDeque<int>(); const n = d.pushBack(1); return 0; }", "MARMOT-E106"),
        ("function f(): int { let d = new VecDeque<int>(); d.push(1); return 0; }", "MARMOT-E106"),
        (
            "function f(): int { let d = new VecDeque<int>(); const a = d; d.pushBack(1); return a.length; }",
            "MARMOT-E217",
        ),
        ("function f(a: VecDeque<int>, b: VecDeque<int>): boolean { return equals(a, b); }", "MARMOT-E201"),
        ("function f(): int { let d = new VecDeque<int>(); d.pushBack(\"a\"); return 0; }", "MARMOT-E201"),
        ("function f(fs: Fs): int { const r = fs.jsonLines<(x: int) => int>(\"a\"); return 0; }", "MARMOT-E201"),
    ];
    for (src, code) in cases {
        assert_code(src, code);
    }
    assert_clean(
        "function f(): int { let d = new VecDeque<int>(); d.pushBack(1); const x = d.popFront(); \
         let h = new BinaryHeap<string>(); h.push(1, \"a\"); const c = d.clone(); d.pushFront(2); \
         return (x ?? 0) + c.length + d.length + h.length; }",
    );
}

/// What an official package gives is E305 without the package (the package's own tests run the
/// programs), and nothing else is reported for the same name in one file.
#[test]
fn official_package_names_need_their_package() {
    let none = marmot::program::Extensions::default();
    let codes_of = |src: &str| -> Vec<&'static str> {
        marmot::check_source_ext("t.marmot.ts", src, &none).diags.iter().map(|d| d.code).collect()
    };
    for src in [
        "function f(db: Db): int { return 1; }",
        "export function handle(req: HttpRequest): HttpResponse { return http.text(200, \"x\"); }",
        "function f(a: Float64Array): Float64Array { return simd.matmulFast(a, a, 1, 1, 1); }",
        "function f(): number { const t = tensor.zeros(1, 1); return tensor.sum(t); }",
        "function f(a: Tensor<[2, 2]>): int { return 1; }",
    ] {
        assert!(codes_of(src).contains(&"MARMOT-E305"), "{src}: {:?}", codes_of(src));
    }
    let d = marmot::check_source_ext("t.marmot.ts", "function f(db: Db): int { return 1; }", &none).diags;
    let hint = d.iter().find(|d| d.code == "MARMOT-E305").and_then(|d| d.hint.clone()).unwrap_or_default();
    assert!(hint.contains("marmot add https://github.com/officialjaykoo/marmot-sqlite@v0.1.0 --as sqlite"), "{hint}");
    // without the names there is nothing to report
    assert!(!codes_of("function f(): int { return 1; }").contains(&"MARMOT-E305"));
}
