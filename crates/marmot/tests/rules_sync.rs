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

/// Every code has a page, and each hand-written page's `bad` example gives that code while the
/// `good` one is clean. A page that is not a stub must have both examples (never skipped).
#[test]
fn error_pages_exist_and_their_examples_hold() {
    assert_eq!(marmot::explain::PAGES.len(), marmot::diag::CODES.len());
    let mut checked = 0;
    for (code, _) in marmot::diag::CODES {
        // line endings do not matter (a Windows checkout has CRLF)
        let page = marmot::explain::page(code).unwrap_or_else(|| panic!("no page for {code}")).replace("\r\n", "\n");
        assert!(page.starts_with(&format!("# {code}")), "{code}");
        let block = |tag: &str| -> Option<String> {
            let open = if tag.contains(' ') { format!("```{tag}\n") } else { format!("```ts {tag}\n") };
            let start = page.find(&open)? + open.len();
            let end = page[start..].find("\n```")?;
            Some(page[start..start + end].to_string())
        };
        let stub = page.contains("**Fix.** Follow the `fix`");
        let (bad, good) = (block("bad"), block("good"));
        if stub {
            assert!(bad.is_none() && good.is_none(), "{code}: a stub page has no examples");
            continue;
        }
        let (Some(bad), Some(good)) = (bad, good) else {
            panic!("{code}: a written page needs a bad and a good example")
        };
        // a page with a `json marmot.json` block checks its examples with those permissions
        let policy =
            block("json marmot.json").map(|m| marmot::effects::Policy::parse("marmot.json", &m).expect("policy"));
        let check = |src: &str| {
            let read = |p: &str| if p == "t.marmot.ts" { Ok(src.to_string()) } else { Err(p.to_string()) };
            marmot::check_program_with("t.marmot.ts", &read, policy.as_ref()).expect("loads").diags.concat()
        };
        let got = check(&bad);
        assert!(
            got.iter().any(|d| d.code == *code),
            "{code}: bad example gives {:?}",
            got.iter().map(|d| d.code).collect::<Vec<_>>()
        );
        let got = check(&good);
        assert!(
            got.iter().all(|d| d.warning),
            "{code}: good example gives {:?}",
            got.iter().map(|d| (d.code, &d.message)).collect::<Vec<_>>()
        );
        checked += 1;
    }
    assert_eq!(checked, 18, "the number of hand-written error pages changed: update this count");
}
