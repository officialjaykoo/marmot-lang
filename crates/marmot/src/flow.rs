//! Small control-flow helpers on Marmot IR.

use crate::ir::{Block, StmtKind};

/// Is there a `break` that leaves the enclosing `switch` case or loop (not one inside a nested
/// loop or switch)?
pub fn has_top_break(b: &Block) -> bool {
    b.iter().any(|s| match &s.kind {
        StmtKind::Break => true,
        StmtKind::If { then, els, .. } => has_top_break(then) || els.as_ref().is_some_and(has_top_break),
        StmtKind::Try { body, catch, finally } => {
            has_top_break(body)
                || catch.as_ref().is_some_and(|c| has_top_break(&c.body))
                || finally.as_ref().is_some_and(has_top_break)
        }
        _ => false,
    })
}

/// Can control leave a loop with this body: a reachable `break` of this loop (not one of a
/// nested loop, nor one that ends a `switch` case) or a reachable `return`. Statements after
/// an unconditional `break`, `continue` or `return` are not reachable.
pub fn loop_can_leave(body: &Block) -> bool {
    leaves(body, true)
}

/// `own_break`: a `break` here leaves the loop being asked about.
fn leaves(b: &Block, own_break: bool) -> bool {
    for s in b {
        match &s.kind {
            StmtKind::Return(_) | StmtKind::Throw(_) => return true,
            StmtKind::Break => return own_break,
            StmtKind::Continue => return false,
            StmtKind::If { then, els, .. } => {
                if leaves(then, own_break) || els.as_ref().is_some_and(|e| leaves(e, own_break)) {
                    return true;
                }
                if jumps(then) && els.as_ref().is_some_and(jumps) {
                    return false;
                }
            }
            StmtKind::Switch { cases, default, .. } => {
                if cases.iter().any(|c| leaves(&c.body, false)) || default.as_ref().is_some_and(|d| leaves(d, false)) {
                    return true;
                }
            }
            StmtKind::ForOf { body, .. } | StmtKind::ForRange { body, .. } | StmtKind::While { body, .. } => {
                if leaves(body, false) {
                    return true;
                }
            }
            StmtKind::Try { body, catch, finally } => {
                if leaves(body, own_break)
                    || catch.as_ref().is_some_and(|c| leaves(&c.body, own_break))
                    || finally.as_ref().is_some_and(|f| leaves(f, own_break))
                {
                    return true;
                }
            }
            StmtKind::Let { .. } | StmtKind::Assign { .. } | StmtKind::Expr(_) => {}
        }
    }
    false
}

/// The block always ends in `break`, `continue` or `return` (so nothing after it runs).
fn jumps(b: &Block) -> bool {
    match b.last().map(|s| &s.kind) {
        Some(StmtKind::Return(_) | StmtKind::Break | StmtKind::Continue | StmtKind::Throw(_)) => true,
        Some(StmtKind::If { then, els: Some(e), .. }) => jumps(then) && jumps(e),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use crate::ir::Stmt;

    fn body(src: &str) -> crate::ir::Block {
        let m = crate::syntax::parse_and_lower("t.marmot.ts", src).module;
        let Some(f) = m.items.iter().find_map(|it| match it {
            crate::ir::Item::Fn(f) => Some(f),
            _ => None,
        }) else {
            panic!("no function")
        };
        let Some(Stmt { kind: crate::ir::StmtKind::While { body, .. }, .. }) = f.body.first() else {
            panic!("no loop")
        };
        body.clone()
    }

    #[test]
    fn finds_the_ways_out_of_a_loop() {
        let can = |src: &str| super::loop_can_leave(&body(src));
        assert!(can("function f(x: int): int { while (true) { if (x > 1) { break; } } return 1; }"));
        assert!(can("function f(x: int): int { while (true) { if (x > 1) { return 2; } } }"));
        assert!(!can("function f(x: int): int { while (true) { continue; break; } }"));
        assert!(!can("function f(x: int): int { while (true) { for (const y of [1]) { break; } } }"));
        assert!(!can(
            "type S = \"a\" | \"b\"; function f(s: S): int { while (true) { switch (s) { case \"a\": break; case \"b\": break; } } }"
        ));
    }
}
