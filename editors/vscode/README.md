# Kei for Visual Studio Code

Syntax highlighting and a client for `kei lsp`, the language server built into the `kei` command.

- Opening or saving a `.kei` file verifies its package and shows every diagnostic: type errors, failed proofs with their counterexamples, and whether running a counterexample reproduced the failure. Results follow saves, not keystrokes, and proofs that did not change come from the cache.
- Hovering over a function shows its contract and whether it is proved; hovering over a type, struct or enum shows its declaration.
- Go to definition works for functions, types, structs, enums and variants (in imported packages too) and for local bindings.
- The fixes that `kei fix` would apply are offered as quick fixes.

## Install

1. Install `kei` and put it on your `PATH`, or set `kei.path` in the settings.
2. In this directory, run `npm install`, then `npx @vscode/vsce package` and install the generated `.vsix` (Extensions view, `...` menu, "Install from VSIX...").
