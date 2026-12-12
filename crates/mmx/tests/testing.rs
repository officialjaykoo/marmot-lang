//! `mmx test`: in `*.test.mmx.ts`, functions named `test...` must be `(): Check[]`.

fn codes(file: &str, src: &str) -> Vec<&'static str> {
    mmx::check_source(file, src).diags.iter().map(|d| d.code).collect()
}

#[test]
fn test_function_shape() {
    let ok = "function testAdd(): Check[] { return [assertEqual(1 + 1, 2), assertTrue(true)]; }\nfunction helper(x: int): int { return x; }\n";
    assert!(codes("a.test.mmx.ts", ok).is_empty(), "{:?}", codes("a.test.mmx.ts", ok));
    assert!(codes("a.test.mmx.ts", "function testA(x: int): Check[] { return []; }").contains(&"MMX-E215"));
    assert!(codes("a.test.mmx.ts", "function testA(): boolean { return true; }").contains(&"MMX-E215"));
    // outside test files a `test...` name is an ordinary function
    assert!(codes("a.mmx.ts", "function testA(): boolean { return true; }").is_empty());
    // assertEqual needs both sides of the same type
    assert!(
        codes("a.test.mmx.ts", "function testA(): Check[] { return [assertEqual(1, \"1\")]; }").contains(&"MMX-E201")
    );
}
