// MarmotLang for VS Code: starts `marmot lsp` (standard input and output) for `.marmot.ts` files.
// The language server is the verifier itself, so editor errors are exactly `marmot check` errors.
import * as vscode from "vscode";
import { LanguageClient, LanguageClientOptions, ServerOptions } from "vscode-languageclient/node";

let client: LanguageClient | undefined;

export async function activate(context: vscode.ExtensionContext): Promise<void> {
  const command = vscode.workspace.getConfiguration("marmot").get<string>("serverPath") || "marmot";
  const server: ServerOptions = { command, args: ["lsp"] };
  const options: LanguageClientOptions = {
    documentSelector: [{ scheme: "file", language: "marmot" }],
  };
  client = new LanguageClient("marmot", "MarmotLang", server, options);
  context.subscriptions.push({ dispose: () => void client?.stop() });
  try {
    await client.start();
  } catch (e) {
    void vscode.window.showErrorMessage(
      `MarmotLang: cannot start \`${command} lsp\` (${String(e)}). Set marmot.serverPath to the marmot program.`,
    );
  }
}

export async function deactivate(): Promise<void> {
  await client?.stop();
}
