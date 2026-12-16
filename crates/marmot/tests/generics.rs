//! User generics: simple type parameters on functions, records and unions.

fn codes(src: &str) -> Vec<&'static str> {
    marmot::check_source("t.marmot.ts", src).diags.iter().map(|d| d.code).collect()
}

const GOOD: &str = r#"
type Pair<A, B> = { first: A; second: B };
type Tree<T> = { kind: "leaf"; value: T } | { kind: "pair"; left: T; right: T };
type Box<T> = { value: T };

function swap<A, B>(p: Pair<A, B>): Pair<B, A> {
  return { first: p.second, second: p.first };
}
function firstOr<T>(xs: T[], fallback: T): T {
  return unwrapOr(xs[0], fallback);
}
function leaves<T>(t: Tree<T>): T[] {
  switch (t.kind) {
    case "leaf":
      return [t.value];
    case "pair":
      return [t.left, t.right];
  }
}
function mapBox<T, U>(b: Box<T>, xs: U[]): Box<U[]> {
  return { value: xs };
}
function same<T>(a: T, b: T): boolean {
  return equals(a, b);
}
function use(): int {
  const p: Pair<int, string> = { first: 1, second: "a" };
  const q = swap(p);
  const s: string = q.first;
  const n = firstOr([3, 4], 0);
  const words = firstOr<string>([], "none");
  const t: Tree<int> = { kind: "pair", left: 1, right: 2 };
  const all = leaves(t);
  const empty = map.empty<string, int>();
  const b = mapBox({ value: true }, ["x"]);
  return n + all.length + str.charCount(s) + str.charCount(words) + b.value.length + (same(p, p) ? 1 : 0) + (empty.has("a") ? 1 : 0);
}
"#;

#[test]
fn generic_programs_check() {
    let d = marmot::check_source("t.marmot.ts", GOOD).diags;
    assert!(d.is_empty(), "{:?}", d.iter().map(|d| (d.code, &d.message)).collect::<Vec<_>>());
}

#[test]
fn generic_mistakes_are_caught() {
    let cases: &[(&str, &str)] = &[
        // T is opaque inside the function
        ("function f<T>(x: T): int { return x + 1; }", "MARMOT-E201"),
        ("function f<T>(x: T): int { return x.size; }", "MARMOT-E205"),
        // T is one type at each call
        ("function same<T>(a: T, b: T): boolean { return equals(a, b); }\nfunction g(): boolean { return same(1, \"a\"); }", "MARMOT-E201"),
        // wrong result type after instantiation
        ("type Box<T> = { value: T };\nfunction g(): string { const b: Box<int> = { value: 1 }; return b.value; }", "MARMOT-E201"),
        // arity of type arguments
        ("type Box<T> = { value: T };\nfunction g(b: Box): int { return 0; }", "MARMOT-E212"),
        ("type Box<T> = { value: T };\nfunction g(b: Box<int, int>): int { return 0; }", "MARMOT-E212"),
        ("function id<T>(x: T): T { return x; }\nfunction g(): int { return id<int, int>(1); }", "MARMOT-E212"),
        ("function g(): int { return toInt<int>(\"1\").kind === \"some\" ? 1 : 0; }", "MARMOT-E212"),
        // still not allowed
        ("function f<T extends string>(x: T): T { return x; }", "MARMOT-E116"),
        ("function f(xs: int[]): int[] { return xs.map(<T>(x: T) => x); }", "MARMOT-E116"),
        // cannot infer
        ("function make<T>(): T[] { return []; }\nfunction g(): int { const xs = make(); return 0; }", "MARMOT-E211"),
        // the boundary needs concrete types
        ("function f<T>(x: T): Json { return json.encode(x); }", "MARMOT-E201"),
    ];
    for (src, code) in cases {
        let got = codes(src);
        assert!(got.contains(code), "want {code}\n{src}\ngot {got:?}");
    }
}
