//! Small control-flow helpers on Marmot IR.

use crate::ir::{Block, StmtKind};

/// Is there a `break` that leaves the enclosing `switch` case (not one inside a nested loop or switch)?
pub fn has_top_break(b: &Block) -> bool {
    b.iter().any(|s| match &s.kind {
        StmtKind::Break => true,
        StmtKind::If { then, els, .. } => has_top_break(then) || els.as_ref().is_some_and(has_top_break),
        _ => false,
    })
}
