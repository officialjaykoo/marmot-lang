# MarmotLang for VS Code

Editor support for MarmotLang (`.marmot.ts`), from the `marmot` verifier itself (`marmot lsp`):

- errors as you type, with the TS habit, how it works here, and the fix
- the type under the cursor (hover), function and method signatures
- go to definition (functions, classes, methods, constants, local variables), across imports
- completion: fields and methods after `x.`, std namespaces after `str.` and the like, names in scope

Coloring uses VS Code's own TypeScript grammar (MarmotLang is a TypeScript subset).

## Install (local, not on the Marketplace)

1. Build `marmot` (`cargo build --release` in the repository) and put it on `PATH`, or set
   `marmot.serverPath` to the full path of `marmot`.
2. `npm install && npm run package` in `editors/vscode` makes `marmot-lang.vsix`.
3. `code --install-extension marmot-lang.vsix`.
