// Starts `kei lsp` for .kei files. The server verifies a file's package when
// the file is opened or saved, so diagnostics follow saves, not keystrokes.
const vscode = require("vscode");
const { LanguageClient } = require("vscode-languageclient/node");

let client;

function activate(context) {
  const command = vscode.workspace.getConfiguration("kei").get("path") || "kei";
  const run = { command, args: ["lsp"] };
  client = new LanguageClient(
    "kei",
    "Kei",
    { run, debug: run },
    { documentSelector: [{ scheme: "file", language: "kei" }] }
  );
  context.subscriptions.push(client);
  return client.start();
}

function deactivate() {
  return client ? client.stop() : undefined;
}

module.exports = { activate, deactivate };
