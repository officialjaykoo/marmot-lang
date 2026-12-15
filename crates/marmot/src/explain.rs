//! `marmot explain E209`: the page of one error code (`docs/errors/E209.md`). Generated list; a test checks it covers every code.

pub const PAGES: &[(&str, &str)] = &[
    ("MARMOT-E100", include_str!("../../../docs/errors/E100.md")),
    ("MARMOT-E101", include_str!("../../../docs/errors/E101.md")),
    ("MARMOT-E102", include_str!("../../../docs/errors/E102.md")),
    ("MARMOT-E103", include_str!("../../../docs/errors/E103.md")),
    ("MARMOT-E104", include_str!("../../../docs/errors/E104.md")),
    ("MARMOT-E106", include_str!("../../../docs/errors/E106.md")),
    ("MARMOT-E107", include_str!("../../../docs/errors/E107.md")),
    ("MARMOT-E108", include_str!("../../../docs/errors/E108.md")),
    ("MARMOT-E109", include_str!("../../../docs/errors/E109.md")),
    ("MARMOT-E110", include_str!("../../../docs/errors/E110.md")),
    ("MARMOT-E111", include_str!("../../../docs/errors/E111.md")),
    ("MARMOT-E112", include_str!("../../../docs/errors/E112.md")),
    ("MARMOT-E113", include_str!("../../../docs/errors/E113.md")),
    ("MARMOT-E114", include_str!("../../../docs/errors/E114.md")),
    ("MARMOT-E115", include_str!("../../../docs/errors/E115.md")),
    ("MARMOT-E116", include_str!("../../../docs/errors/E116.md")),
    ("MARMOT-E117", include_str!("../../../docs/errors/E117.md")),
    ("MARMOT-E118", include_str!("../../../docs/errors/E118.md")),
    ("MARMOT-E119", include_str!("../../../docs/errors/E119.md")),
    ("MARMOT-E199", include_str!("../../../docs/errors/E199.md")),
    ("MARMOT-E200", include_str!("../../../docs/errors/E200.md")),
    ("MARMOT-E201", include_str!("../../../docs/errors/E201.md")),
    ("MARMOT-E203", include_str!("../../../docs/errors/E203.md")),
    ("MARMOT-E204", include_str!("../../../docs/errors/E204.md")),
    ("MARMOT-E205", include_str!("../../../docs/errors/E205.md")),
    ("MARMOT-E206", include_str!("../../../docs/errors/E206.md")),
    ("MARMOT-E207", include_str!("../../../docs/errors/E207.md")),
    ("MARMOT-E208", include_str!("../../../docs/errors/E208.md")),
    ("MARMOT-E209", include_str!("../../../docs/errors/E209.md")),
    ("MARMOT-E210", include_str!("../../../docs/errors/E210.md")),
    ("MARMOT-E211", include_str!("../../../docs/errors/E211.md")),
    ("MARMOT-E212", include_str!("../../../docs/errors/E212.md")),
    ("MARMOT-E213", include_str!("../../../docs/errors/E213.md")),
    ("MARMOT-E214", include_str!("../../../docs/errors/E214.md")),
    ("MARMOT-E215", include_str!("../../../docs/errors/E215.md")),
    ("MARMOT-E217", include_str!("../../../docs/errors/E217.md")),
    ("MARMOT-E218", include_str!("../../../docs/errors/E218.md")),
    ("MARMOT-E300", include_str!("../../../docs/errors/E300.md")),
    ("MARMOT-E301", include_str!("../../../docs/errors/E301.md")),
    ("MARMOT-E302", include_str!("../../../docs/errors/E302.md")),
    ("MARMOT-E303", include_str!("../../../docs/errors/E303.md")),
    ("MARMOT-E400", include_str!("../../../docs/errors/E400.md")),
    ("MARMOT-E401", include_str!("../../../docs/errors/E401.md")),
    ("MARMOT-E402", include_str!("../../../docs/errors/E402.md")),
    ("MARMOT-E403", include_str!("../../../docs/errors/E403.md")),
    ("MARMOT-E404", include_str!("../../../docs/errors/E404.md")),
    ("MARMOT-E405", include_str!("../../../docs/errors/E405.md")),
    ("MARMOT-E406", include_str!("../../../docs/errors/E406.md")),
];

/// The page for `code`, written `E209`, `e209`, `209` or `MARMOT-E209`.
pub fn page(code: &str) -> Option<&'static str> {
    let digits: String = code.chars().filter(|c| c.is_ascii_digit()).collect();
    let full = format!("MARMOT-E{digits}");
    PAGES.iter().find(|(c, _)| *c == full).map(|(_, p)| *p)
}
