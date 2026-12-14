//! `marmot test`: in `*.test.marmot.ts`, functions named `test...` must be `(): Check[]`.

fn codes(file: &str, src: &str) -> Vec<&'static str> {
    marmot::check_source(file, src).diags.iter().map(|d| d.code).collect()
}

#[test]
fn test_function_shape() {
    let ok = "function testAdd(): Check[] { return [assertEqual(1 + 1, 2), assertTrue(true)]; }\nfunction helper(x: int): int { return x; }\n";
    assert!(codes("a.test.marmot.ts", ok).is_empty(), "{:?}", codes("a.test.marmot.ts", ok));
    assert!(codes("a.test.marmot.ts", "function testA(x: int): Check[] { return []; }").contains(&"MARMOT-E215"));
    assert!(codes("a.test.marmot.ts", "function testA(): boolean { return true; }").contains(&"MARMOT-E215"));
    // outside test files a `test...` name is an ordinary function
    assert!(codes("a.marmot.ts", "function testA(): boolean { return true; }").is_empty());
    // assertEqual needs both sides of the same type
    assert!(codes("a.test.marmot.ts", "function testA(): Check[] { return [assertEqual(1, \"1\")]; }")
        .contains(&"MARMOT-E201"));
}
