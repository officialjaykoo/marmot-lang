# TS syntax in marmot

marmot reads TypeScript. **Any TS syntax marmot accepts gives the same result as TS/Node.** Syntax that would behave differently is refused at compile time with an error code and a fix (an exact edit `marmot fix` applies, or a one-line replacement). This page lists what is accepted and what it means, then what is refused and its fix. Rules and error codes: `docs/marmot-rules.md`. Standard functions: `docs/reference/`.

The table is checked: `tests/diff/*.marmot.ts` are plain TS programs that `crates/marmot-cli/tests/node_diff.rs` runs under both Node and marmot (also with the leak and reference-count checks) and whose output must be equal.

- [Accepted (same meaning as TS)](syntax/accepted.md)
- [Refused, with the fix](syntax/refused.md)
