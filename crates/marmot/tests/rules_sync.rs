//! The one-page rules summary and the verifier must list exactly the same error codes.

#[test]
fn rules_summary_lists_exactly_the_verifier_codes() {
    let doc = include_str!("../../../docs/marmot-rules.md");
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
    assert_eq!(in_doc, in_code, "the error code table in docs/marmot-rules.md differs from diag::CODES");
}
