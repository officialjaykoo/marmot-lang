//! `marmot explain E209`: the page of one error code (`docs/errors/E209.md`). Generated list; a test checks it covers every code.

pub const PAGES: &[(&str, &str)] = &[
    ("MARMOT-E100", include_str!("../../../docs/errors/EE100.md")),
    ("MARMOT-E101", include_str!("../../../docs/errors/EE101.md")),
    ("MARMOT-E102", include_str!("../../../docs/errors/EE102.md")),
    ("MARMOT-E103", include_str!("../../../docs/errors/EE103.md")),
    ("MARMOT-E104", include_str!("../../../docs/errors/EE104.md")),
    ("MARMOT-E106", include_str!("../../../docs/errors/EE106.md")),
    ("MARMOT-E107", include_str!("../../../docs/errors/EE107.md")),
    ("MARMOT-E108", include_str!("../../../docs/errors/EE108.md")),
    ("MARMOT-E109", include_str!("../../../docs/errors/EE109.md")),
    ("MARMOT-E110", include_str!("../../../docs/errors/EE110.md")),
    ("MARMOT-E111", include_str!("../../../docs/errors/EE111.md")),
    ("MARMOT-E112", include_str!("../../../docs/errors/EE112.md")),
    ("MARMOT-E113", include_str!("../../../docs/errors/EE113.md")),
    ("MARMOT-E114", include_str!("../../../docs/errors/EE114.md")),
    ("MARMOT-E115", include_str!("../../../docs/errors/EE115.md")),
    ("MARMOT-E116", include_str!("../../../docs/errors/EE116.md")),
    ("MARMOT-E117", include_str!("../../../docs/errors/EE117.md")),
    ("MARMOT-E118", include_str!("../../../docs/errors/EE118.md")),
    ("MARMOT-E119", include_str!("../../../docs/errors/EE119.md")),
    ("MARMOT-E199", include_str!("../../../docs/errors/EE199.md")),
    ("MARMOT-E200", include_str!("../../../docs/errors/EE200.md")),
    ("MARMOT-E201", include_str!("../../../docs/errors/EE201.md")),
    ("MARMOT-E203", include_str!("../../../docs/errors/EE203.md")),
    ("MARMOT-E204", include_str!("../../../docs/errors/EE204.md")),
    ("MARMOT-E205", include_str!("../../../docs/errors/EE205.md")),
    ("MARMOT-E206", include_str!("../../../docs/errors/EE206.md")),
    ("MARMOT-E207", include_str!("../../../docs/errors/EE207.md")),
    ("MARMOT-E208", include_str!("../../../docs/errors/EE208.md")),
    ("MARMOT-E209", include_str!("../../../docs/errors/EE209.md")),
    ("MARMOT-E210", include_str!("../../../docs/errors/EE210.md")),
    ("MARMOT-E211", include_str!("../../../docs/errors/EE211.md")),
    ("MARMOT-E212", include_str!("../../../docs/errors/EE212.md")),
    ("MARMOT-E213", include_str!("../../../docs/errors/EE213.md")),
    ("MARMOT-E214", include_str!("../../../docs/errors/EE214.md")),
    ("MARMOT-E215", include_str!("../../../docs/errors/EE215.md")),
    ("MARMOT-E217", include_str!("../../../docs/errors/EE217.md")),
    ("MARMOT-E218", include_str!("../../../docs/errors/EE218.md")),
    ("MARMOT-E300", include_str!("../../../docs/errors/EE300.md")),
    ("MARMOT-E301", include_str!("../../../docs/errors/EE301.md")),
    ("MARMOT-E302", include_str!("../../../docs/errors/EE302.md")),
    ("MARMOT-E303", include_str!("../../../docs/errors/EE303.md")),
    ("MARMOT-E400", include_str!("../../../docs/errors/EE400.md")),
    ("MARMOT-E401", include_str!("../../../docs/errors/EE401.md")),
    ("MARMOT-E402", include_str!("../../../docs/errors/EE402.md")),
    ("MARMOT-E403", include_str!("../../../docs/errors/EE403.md")),
    ("MARMOT-E404", include_str!("../../../docs/errors/EE404.md")),
    ("MARMOT-E405", include_str!("../../../docs/errors/EE405.md")),
    ("MARMOT-E406", include_str!("../../../docs/errors/EE406.md")),
];

/// The page for `code`, written `E209`, `e209`, `209` or `MARMOT-E209`.
pub fn page(code: &str) -> Option<&'static str> {
    let digits: String = code.chars().filter(|c| c.is_ascii_digit()).collect();
    let full = format!("MARMOT-E{digits}");
    PAGES.iter().find(|(c, _)| *c == full).map(|(_, p)| *p)
}
