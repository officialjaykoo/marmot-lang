//! The one-page rules summary and the verifier must list exactly the same error codes.

#[test]
fn rules_summary_lists_exactly_the_verifier_codes() {
    let doc = include_str!("../../../docs/errors/README.md");
    let mut in_doc: Vec<String> = Vec::new();
    for (i, _) in doc.match_indices("MARMOT-E") {
        let code: String = doc[i..].chars().take(11).collect();
        if code[8..].chars().all(|c| c.is_ascii_digit()) && !in_doc.contains(&code) {
            in_doc.push(code);
        }
    }
    in_doc.sort();
    let mut in_code: Vec<String> = marmot::diag::CODES.iter().map(|(c, _)| c.to_string()).collect();
    in_code.sort();
    assert_eq!(in_doc, in_code, "the error code table in docs/errors/README.md differs from diag::CODES");
}

/// Every code has a page, and each page's `bad` example gives that code while the `good` one is clean.
#[test]
fn error_pages_exist_and_their_examples_hold() {
    assert_eq!(marmot::explain::PAGES.len(), marmot::diag::CODES.len());
    for (code, _) in marmot::diag::CODES {
        let page = marmot::explain::page(code).unwrap_or_else(|| panic!("no page for {code}"));
        assert!(page.starts_with(&format!("# {code}")), "{code}");
        let block = |tag: &str| -> Option<String> {
            let start = page.find(&format!("```ts {tag}\n"))? + tag.len() + 7;
            let end = page[start..].find("\n```")?;
            Some(page[start..start + end].to_string())
        };
        if let (Some(bad), Some(good)) = (block("bad"), block("good")) {
            let got = marmot::check_source("t.marmot.ts", &bad).diags;
            assert!(
                got.iter().any(|d| d.code == *code),
                "{code}: bad example gives {:?}",
                got.iter().map(|d| d.code).collect::<Vec<_>>()
            );
            let got = marmot::check_source("t.marmot.ts", &good).diags;
            assert!(
                got.iter().all(|d| d.warning),
                "{code}: good example gives {:?}",
                got.iter().map(|d| (d.code, &d.message)).collect::<Vec<_>>()
            );
        }
    }
}
