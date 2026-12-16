// Hooks a native package may fill in (see ext.rs).

/// What a package that keeps a database gives the core: the runtime opens a "unit" (an HTTP
/// request, a worker message) around compiled code so that the unit's database calls are one
/// transaction.
pub(crate) struct UnitHooks {
    /// A unit begins (nothing is locked until its first database call).
    pub(crate) begin: fn(),
    /// The unit's transaction ends: commit (`keep`) or roll back; `still`: the unit goes on.
    pub(crate) release: fn(keep: bool, still: bool) -> Result<(), String>,
}

pub(crate) static UNIT_HOOKS: std::sync::OnceLock<UnitHooks> = std::sync::OnceLock::new();

pub(crate) fn unit_begin() {
    if let Some(h) = UNIT_HOOKS.get() {
        (h.begin)();
    }
}

/// Ends the unit's transaction (`COMMIT` when `keep`, else `ROLLBACK`); the unit goes on
/// (`still`) or ends. Without a database package: nothing to do.
pub(crate) fn unit_release(keep: bool, still: bool) -> Result<(), String> {
    match UNIT_HOOKS.get() {
        Some(h) => (h.release)(keep, still),
        None => Ok(()),
    }
}

pub(crate) fn unit_end() -> Result<(), String> {
    unit_release(true, false)
}
