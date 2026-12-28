# Changelog

All notable changes to the Backseat extension for Visual Studio Code. The extension has its own version, independent of the version of the Backseat compiler. Releases are tagged `vscode-v<version>` in the [repository](https://github.com/mgerhold/backseat).

## 0.2.0 — preview

- **Backseat: Build and Run** builds and runs with `backseat run` and works for projects. It asks the language server for the project of the file (the request `backseat/project`); for a module of a project it saves every modified Backseat file below the project directory and runs `backseat run <project directory>` in the project directory, and for a file in no project it saves the file and runs `backseat run <file name>` in the file's folder. It no longer sends `backseat build <file> && ./<name>`. It needs a `backseat` with `backseat run` (Milestone 3c.3); an older one gets an error with an **Open Settings** action. If the language server is not running or does not answer within 5 seconds, it shows an error with a **Restart Language Server** action and runs nothing.
- The extension is bundled into a single JavaScript file with esbuild, so it loads faster and the `.vsix` is smaller (about 121 KB instead of 488 KB).
- Syntax highlighting of the initialization `init { … }`: `init` as a keyword and `on_class_complete` as a built-in function.

## 0.1.0 — preview

The first release, published to the Visual Studio Marketplace and Open VSX as a preview.

- The extension's icon, a tilde-arrow (`~>`), and its arrow as the file icon of `.bs` files.
- The language "Backseat" for files ending in `.bs`, with comments, brackets and auto-closing pairs, including the token-sequence delimiters `` `{ `` and `` }` ``.
- The Backseat language server (`backseat lsp`) is started for Backseat files. It provides syntax diagnostics, the outline (functions, extern declarations and classes with their fields and static functions) and **Format Document** with the rules of `backseat fmt`, which also sorts the imports of a file.
- Syntax highlighting with a TextMate grammar: keywords, integer literals, comments, built-in types and functions, reflection intrinsics, `Self`, declared function and class names, `import`, `export` and the `project` declaration, and the contents of token sequences and splices as Backseat code.
- The command **Backseat: Restart Language Server**.
- The command **Backseat: Build and Run**, which saves the active file, builds it with `backseat build` and runs the program in the terminal "Backseat".
- The setting `backseat.server.path` for the `backseat` executable (default: `backseat` on the `PATH`; a relative path is resolved against the workspace folder). A change restarts the language server.
- A clear error message when the `backseat` executable cannot be found or the language server cannot be started, with an **Open Settings** action.

The extension does not bundle the `backseat` executable; it has to be installed separately (see the README).
