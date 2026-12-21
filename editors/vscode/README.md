# Backseat for Visual Studio Code

Language support for [Backseat](https://github.com/mgerhold/backseat) source files (`*.bs`). The extension starts the Backseat language server (`backseat lsp`), which shows syntax diagnostics and lists functions and extern declarations in the outline.

The extension is distributed only as a local `.vsix` file for now; it is not published to the Visual Studio Marketplace. Its design is recorded in [decision 0018](https://github.com/mgerhold/backseat/blob/main/docs/decisions/0018-editor-integration.md).

## Features

- The language "Backseat" (ID `backseat`) for files ending in `.bs`, with line comments `//`, block comments `/* */`, the brackets `{}` and `()`, and auto-closing and surrounding pairs for them and for the token-sequence delimiters `` `{ `` and `` }` ``.
- Syntax diagnostics and document symbols (the outline) from the language server.
- Syntax highlighting with a TextMate grammar (`syntaxes/backseat.tmLanguage.json`):
  - the keywords `function`, `comptime`, `let`, `unsafe` and `extern`, the unit value `unit` and the return arrow `~>`;
  - integer literals such as `42`, `1_000` and `0xff`;
  - line comments `//` and nesting block comments `/* */`;
  - the built-in types `I32`, `Unit` and `TokenSequence` and the built-in functions `inject` and `read_env`;
  - function names in declarations, such as `answer` in `function answer()`, also in extern declarations;
  - token sequences: the delimiters `` `{ `` and `` }` ``, and their contents as Backseat code, so nested token sequences are highlighted too.

  The grammar does not resolve names: a function that the program itself declares with a built-in name, such as `inject`, is still colored as a built-in.
- The command **Backseat: Restart Language Server** (`backseat.restartServer`), for example after rebuilding the compiler.

## Requirements

The extension needs the `backseat` executable. Build and install it from the repository root inside the development environment (`nix develop` or direnv):

```sh
cargo install --path crates/backseat-cli
```

Alternatively, build it with `cargo build` and point the setting `backseat.server.path` at `target/debug/backseat`.

## Building and installing

Inside the development environment, from `editors/vscode/`:

```sh
npm ci
npm run package
code --install-extension backseat-0.1.0.vsix
```

`npm run package` compiles the extension and writes `backseat-<version>.vsix`. Instead of `code --install-extension`, the `.vsix` can also be installed with the command **Extensions: Install from VSIX…** in VS Code.

The other npm scripts are used during development:

| Script | Purpose |
| --- | --- |
| `npm run compile` | Compiles the TypeScript sources in `src/` to `out/` |
| `npm run lint` | Runs ESLint |
| `npm test` | Compiles the sources, runs the unit tests in `src/test/` with Node's test runner and the grammar tests in `src/test/grammar/` with `vscode-tmgrammar-test` |
| `npm run package` | Compiles the sources and packages the extension as a `.vsix` |

## Settings

| Setting | Default | Description |
| --- | --- | --- |
| `backseat.server.path` | `backseat` | The `backseat` executable. The extension starts the language server with `<path> lsp`; the default is looked up on the `PATH`. A change restarts the language server. |

If the language server cannot be started, for example because the path is wrong, the extension shows an error message with the configured path and an **Open Settings** action.

## BrightScript and `.bs` files

The BrightScript extension also uses the file extension `.bs`. If both extensions are installed, choose the language for `.bs` files with `files.associations` in the settings:

```json
"files.associations": {
    "*.bs": "backseat"
}
```

## License

MIT, see [LICENSE](LICENSE).
