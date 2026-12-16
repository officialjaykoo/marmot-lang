# MarmotLang rules on one page

marmot is a subset of TypeScript syntax. Write it like TS; only the rules below differ. **A rule that is not here is not in the checker either.** Any TS syntax marmot accepts gives the same result as TS/Node; what would behave differently is a compile error with a fix. The table of accepted TS syntax and its meaning is `docs/ts-syntax.md`. Design reference: `docs/spec/08-redesign.md` (the owner's design record, in Korean; everything an agent needs is on this page and in `docs/ts-syntax.md`).

The rules are split by topic. Read only the file you need (an error message names it).

- [1. Files and commands](rules/01-files-and-commands.md)
- [2. Types](rules/02-types.md)
- [3. Differences from TS](rules/03-differences-from-ts.md)
- [4. Standard functions (argument order as written)](rules/04-standard-functions.md)
- [5. Capabilities, effects and permissions (the only way to side effects)](rules/05-capabilities.md)
- [6. Entry points](rules/06-entry-points.md)
- [7. What is guaranteed and what is not](rules/07-guarantees.md)
- [8. Reading run-time errors (message, values, call chain)](rules/08-runtime-errors.md)
- [9. Naming rules (how names are chosen; read before adding or renaming a function)](rules/09-naming.md)
- [10. Packages, official packages (sqlite, http-server, tensor) and native code](rules/10-packages.md)
- [11. Workers: threads that share nothing (new Worker, postMessage, transfer, receive, errors)](rules/11-workers.md)
- [Error codes](errors/README.md): one file per code, `marmot explain E209`
- [Standard function reference](reference/README.md)
